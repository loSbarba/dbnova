//! The app's languages. The code is written in Italian and the Italian text is the key: English
//! comes from `assets/lang/en.json`, built into the program. A text missing there shows in
//! Italian (`check.rs` has the tests that keep the file complete).
//!
//! - `t!("Salva")`: a fixed text (`&'static str`).
//! - `tf!("Eliminare {nome}?", nome = c.name)`: a text with values, only by name.
//! - `tc!("contesto", "Annulla")`: the same Italian with more than one translation; in en.json
//!   the key is `contesto|Annulla`. `tcf!("contesto", "{n} righe", n = n)`: the same with values.
//! - `tn!("Chiaro")`: marks a text without translating it, for `const` tables; where it's shown
//!   it goes through `tr`.
//!
//! Whole sentences, never pieces put together, and two whole texts for one and many: the order
//! of the words changes with the language. Not translated: SQL, what comes from servers and
//! drivers, what is saved or compared, and the log.
//!
//! Tests run in parallel: they never call `set`, they use the functions that take the language or
//! `with_lang`, which changes it for one test only.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

/// A fixed text, in the language on screen.
macro_rules! t {
    ($text:literal) => {
        $crate::i18n::lookup($crate::i18n::lang(), $text, $text)
    };
}

/// A text with values: `tf!("Eliminare {nome}?", nome = c.name)`.
macro_rules! tf {
    ($text:literal $(, $name:ident = $value:expr)+ $(,)?) => {
        tf_in!($crate::i18n::lang(), $text $(, $name = $value)+)
    };
}

/// The same in a given language (for the tests, which never change the one on screen).
macro_rules! tf_in {
    ($lang:expr, $text:literal $(, $name:ident = $value:expr)+ $(,)?) => {
        match ($(&$value,)+) {
            ($($name,)+) => {
                // never run: the compiler checks here that each value has its place in the text
                if false {
                    let _ = format_args!($text $(, $name = $name)+);
                }
                $crate::i18n::fill($crate::i18n::tr_in($lang, $text), &[$((stringify!($name), $name as &dyn std::fmt::Display)),+])
            }
        }
    };
}

/// A text whose Italian has more than one translation: `tc!("contesto", "Annulla")`.
macro_rules! tc {
    ($context:literal, $text:literal) => {
        $crate::i18n::lookup($crate::i18n::lang(), concat!($context, "|", $text), $text)
    };
}

/// The two together: `tcf!("contesto", "{n} righe", n = n)`.
#[allow(unused_macros)]
macro_rules! tcf {
    ($context:literal, $text:literal $(, $name:ident = $value:expr)+ $(,)?) => {
        match ($(&$value,)+) {
            ($($name,)+) => {
                // never run: see `tf_in!`
                if false {
                    let _ = format_args!($text $(, $name = $name)+);
                }
                $crate::i18n::fill(tc!($context, $text), &[$((stringify!($name), $name as &dyn std::fmt::Display)),+])
            }
        }
    };
}

/// Marks a text to translate and gives it back as it is, for `const` tables: `tr` where it's shown.
macro_rules! tn {
    ($text:literal) => {
        $text
    };
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Lang {
    It = 0,
    En = 1,
    /// test aid (`--lang pseudo`): every text that goes through here is between ⟦ ⟧, so what was
    /// left out shows at once
    Pseudo = 2,
}

static ACTIVE: AtomicU8 = AtomicU8::new(Lang::It as u8);

#[cfg(test)]
thread_local! {
    /// tests: the language on this thread only (the others, in parallel, keep theirs)
    static TEST_LANG: std::cell::Cell<Option<Lang>> = const { std::cell::Cell::new(None) };
}

/// Tests: runs `f` as with this language on screen, without changing it for the other tests.
#[cfg(test)]
pub fn with_lang<R>(l: Lang, f: impl FnOnce() -> R) -> R {
    TEST_LANG.with(|t| t.set(Some(l)));
    let r = f();
    TEST_LANG.with(|t| t.set(None));
    r
}

/// The language on screen now.
pub fn lang() -> Lang {
    #[cfg(test)]
    if let Some(l) = TEST_LANG.with(|t| t.get()) {
        return l;
    }
    match ACTIVE.load(Ordering::Relaxed) {
        1 => Lang::En,
        2 => Lang::Pseudo,
        _ => Lang::It,
    }
}

/// Changes it at once, without a restart.
pub fn set(l: Lang) {
    ACTIVE.store(l as u8, Ordering::Relaxed);
}

/// The values of `Store.language` and their names in Preferenze.
pub const SETTINGS: &[(&str, &str)] = &[("auto", tn!("Automatica (segui il sistema)")), ("it", "Italiano"), ("en", "English")];

/// The language of a setting; "auto" follows the system (`locale`, like "it-IT"): Italian on a
/// system in Italian, English on every other one.
pub fn of_setting(setting: &str, locale: Option<&str>) -> Lang {
    match setting {
        "en" => Lang::En,
        "auto" => {
            let first = locale.unwrap_or("").split(['-', '_', '.']).next().unwrap_or("");
            if first.eq_ignore_ascii_case("it") { Lang::It } else { Lang::En }
        }
        _ => Lang::It,
    }
}

/// The same, reading the system's language.
pub fn of_setting_here(setting: &str) -> Lang {
    of_setting(setting, sys_locale::get_locale().as_deref())
}

impl Lang {
    /// `--lang it|en|pseudo`.
    pub fn from_arg(v: &str) -> Option<Lang> {
        match v {
            "it" => Some(Lang::It),
            "en" => Some(Lang::En),
            "pseudo" => Some(Lang::Pseudo),
            _ => None,
        }
    }

    /// As the status bar shows it.
    pub fn code(self) -> &'static str {
        match self {
            Lang::It => "it",
            Lang::En => "en",
            Lang::Pseudo => "pseudo",
        }
    }
}

const EN: &str = include_str!("../assets/lang/en.json");

fn english() -> &'static HashMap<String, String> {
    static MAP: OnceLock<HashMap<String, String>> = OnceLock::new();
    MAP.get_or_init(|| serde_json::from_str(EN).unwrap_or_default())
}

/// A day as the language on screen writes it: 09/12/2026 in Italian, 2026-12-09 in English (so
/// day and month can't be confused).
pub fn day(d: chrono::NaiveDate) -> String {
    let format = if lang() == Lang::En { "%Y-%m-%d" } else { "%d/%m/%Y" };
    d.format(format).to_string()
}

/// `text` between ⟦ ⟧. Kept forever, once each: only for `--lang pseudo`.
fn pseudo(text: &'static str) -> &'static str {
    static MADE: OnceLock<Mutex<HashMap<&'static str, &'static str>>> = OnceLock::new();
    let mut made = MADE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    made.entry(text).or_insert_with(|| Box::leak(format!("⟦{text}⟧").into_boxed_str()))
}

/// A text marked with `tn!`, in the language on screen.
pub fn tr(text: &'static str) -> &'static str {
    tr_in(lang(), text)
}

pub fn tr_in(l: Lang, text: &'static str) -> &'static str {
    lookup(l, text, text)
}

/// `key` in the language's file, or `text` (the Italian).
pub fn lookup(l: Lang, key: &str, text: &'static str) -> &'static str {
    match l {
        Lang::It => text,
        Lang::En => english().get(key).map_or(text, String::as_str),
        Lang::Pseudo => pseudo(text),
    }
}

/// A piece of a text with values.
#[derive(Debug, PartialEq)]
pub enum Piece<'a> {
    Text(&'a str),
    Name(&'a str),
}

/// The pieces of a text with values: `{name}` is a value, `{{` and `}}` are the braces themselves
/// (as in `format!`).
pub fn pieces(template: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut rest = template;
    while let Some(at) = rest.find(['{', '}']) {
        let brace = &rest[at..at + 1];
        if rest[at + 1..].starts_with(brace) {
            out.push(Piece::Text(&rest[..at + 1]));
            rest = &rest[at + 2..];
            continue;
        }
        match rest[at..].find('}').filter(|_| brace == "{") {
            Some(len) => {
                out.push(Piece::Text(&rest[..at]));
                out.push(Piece::Name(&rest[at + 1..at + len]));
                rest = &rest[at + len + 1..];
            }
            // a brace on its own: text like the rest
            None => {
                out.push(Piece::Text(&rest[..at + 1]));
                rest = &rest[at + 1..];
            }
        }
    }
    out.push(Piece::Text(rest));
    out.retain(|p| *p != Piece::Text(""));
    out
}

/// The text with its values, in one pass: a value that contains `{something}` (the name of a
/// table, an error of the server) stays as it is.
pub fn fill(template: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(template.len() + 32);
    for p in pieces(template) {
        match p {
            Piece::Text(t) => out.push_str(t),
            Piece::Name(n) => match values.iter().find(|v| v.0 == n) {
                Some((_, v)) => out.push_str(&v.to_string()),
                None => out.push_str(&format!("{{{n}}}")),
            },
        }
    }
    out
}

/// `text` contains this message in any language, whatever its values are. For the few messages
/// of Dbnova that have to be recognised later in a longer text (see `db::own`), also when the
/// language changed in the meantime.
pub fn says(text: &str, message: &'static str) -> bool {
    let text = text.to_lowercase();
    [Lang::It, Lang::En].into_iter().any(|l| {
        let template = tr_in(l, message).to_lowercase();
        let mut at = 0;
        pieces(&template).iter().all(|p| match p {
            Piece::Name(_) => true,
            Piece::Text(t) => match text[at..].find(t) {
                Some(n) => {
                    at += n + t.len();
                    true
                }
                None => false,
            },
        })
    })
}

#[cfg(test)]
mod check;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_follows_the_system() {
        for l in ["it", "it-IT", "it_CH", "IT-it", "it_IT.UTF-8"] {
            assert_eq!(of_setting("auto", Some(l)), Lang::It, "{l}");
        }
        for l in ["en-US", "de-DE", "fr", "ita", ""] {
            assert_eq!(of_setting("auto", Some(l)), Lang::En, "{l}");
        }
        assert_eq!(of_setting("auto", None), Lang::En);
        // the choice wins over the system
        assert_eq!(of_setting("it", Some("en-US")), Lang::It);
        assert_eq!(of_setting("en", Some("it-IT")), Lang::En);
        // --lang
        assert_eq!(["it", "en", "pseudo", "xx"].map(Lang::from_arg), [Some(Lang::It), Some(Lang::En), Some(Lang::Pseudo), None]);
    }

    #[test]
    fn days_are_written_as_each_language_does() {
        let d = chrono::NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
        assert_eq!([Lang::It, Lang::En].map(|l| with_lang(l, || day(d))), ["09/12/2026", "2026-12-09"]);
    }

    #[test]
    fn values_are_put_in_once() {
        let f = |t: &str| fill(t, &[("nome", &"{altro}"), ("altro", &7)]);
        assert_eq!(f("Eliminare {nome}?"), "Eliminare {altro}?");
        assert_eq!(f("{altro} di {altro}: {nome}"), "7 di 7: {altro}");
        assert_eq!(f("db.x.find({{ a: {altro} }})"), "db.x.find({ a: 7 })");
        // never lost, never a panic
        assert_eq!(f("{manca} } {"), "{manca} } {");
        assert_eq!(f("perché {altro}…"), "perché 7…");
    }

    #[test]
    fn the_macros_give_the_text_of_each_language() {
        let nome = "a{b}";
        assert_eq!(tf_in!(Lang::It, "Rinominare «{da}» in «{a}»?", da = nome, a = 2), "Rinominare «a{b}» in «2»?");
        assert_eq!(tf_in!(Lang::En, "Rinominare «{da}» in «{a}»?", da = nome, a = 2), "Rename “a{b}” to “2”?");
        assert_eq!(tf_in!(Lang::Pseudo, "Rinominare «{da}» in «{a}»?", da = nome, a = 2), "⟦Rinominare «a{b}» in «2»?⟧");
        // missing in en.json: Italian
        assert_eq!(lookup(Lang::En, "testo che non c'è", "testo che non c'è"), "testo che non c'è");
        // the tests never change the language: the active one is Italian
        assert_eq!((t!("Preferenze"), tc!("prova", "Annulla"), tr(tn!("Preferenze"))), ("Preferenze", "Annulla", "Preferenze"));
        // but one can look at the others, for itself
        assert_eq!(with_lang(Lang::En, || (t!("Preferenze"), tc!("più di uno", "Database"))), ("Preferences", "Databases"));
        assert_eq!(tcf!("prova", "{n} righe", n = 2), "2 righe");
        assert_eq!(lang(), Lang::It);
    }

    #[test]
    fn messages_are_recognised_in_every_language() {
        let m = tn!("Rinominare «{da}» in «{a}»?");
        assert!(says("errore: Rinominare «x» in «y»?", m));
        assert!(says("DriverError { rename “x” to “y”? }", m));
        // only with all its parts, in order
        assert!(!says("Rename “x”", m) && !says("to “y”? Rename “x", m));
    }
}
