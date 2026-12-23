//! Snippet: frammenti di SQL (o comandi MongoDB) con nome, abbreviazione, descrizione, testo e
//! ambito. Scritti nell'editor con abbreviazione + Tab o scelti dai suggerimenti; i segnaposto
//! `${nome}` si percorrono con Tab, `${cursore}` (o `${cursor}`) è dove finisce il cursore.
//!
//! Stanno in `snippets.json`, accanto a connections.json (che non cambia): un file che manca
//! dà i predefiniti, uno illeggibile viene messo da parte e non sovrascritto in silenzio.

use crate::i18n::{Lang, tr_in};
use crate::model::DriverKind;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Snippet {
    pub id: u64,
    pub name: String,
    pub abbrev: String,
    pub description: String,
    pub text: String,
    /// "" = tutti i database, "sql" = tutti i database SQL, altrimenti uno (vedi SCOPES).
    /// Unknown values (from newer versions) are kept and simply never apply.
    pub scope: String,
}

/// (setting, label) of the scopes.
pub const SCOPES: &[(&str, &str)] = &[
    ("", tn!("Tutti i database")),
    ("sql", tn!("Tutti i database SQL")),
    ("postgres", "PostgreSQL"),
    ("mysql", "MySQL / MariaDB"),
    ("sqlserver", "SQL Server"),
    ("sqlite", "SQLite / CSV"),
    ("mongodb", "MongoDB"),
];

pub fn scope_label(scope: &str) -> &str {
    SCOPES.iter().find(|s| s.0 == scope).map(|s| crate::i18n::tr(s.1)).unwrap_or(scope)
}

/// The scope that names one kind of database.
pub fn scope_of(kind: DriverKind) -> &'static str {
    match kind {
        DriverKind::Postgres => "postgres",
        DriverKind::MySql => "mysql",
        DriverKind::SqlServer => "sqlserver",
        DriverKind::Sqlite | DriverKind::Csv => "sqlite",
        DriverKind::MongoDb => "mongodb",
    }
}

impl Snippet {
    /// Usable in an editor of this kind of connection (None: no connection, plain SQL).
    pub fn applies(&self, kind: Option<DriverKind>) -> bool {
        match self.scope.as_str() {
            "" => true,
            "sql" => !kind.is_some_and(|k| k.is_mongo()),
            s => kind.is_some_and(|k| scope_of(k) == s),
        }
    }
    /// One database beats all SQL databases, which beat all databases.
    fn specificity(&self) -> u8 {
        match self.scope.as_str() {
            "" => 0,
            "sql" => 1,
            _ => 2,
        }
    }
}

/// An abbreviation: letters, digits and "_".
pub fn valid_abbrev(a: &str) -> bool {
    !a.is_empty() && a.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn snip(name: &str, abbrev: &str, description: &str, scope: &str, text: &str) -> Snippet {
    Snippet { id: 0, name: name.into(), abbrev: abbrev.into(), description: description.into(), text: text.into(), scope: scope.into() }
}

/// The snippets of a new installation (they can be changed or deleted like the others), in the
/// language on screen: once in `snippets.json` they are the user's and keep their language.
/// The English ones end with `${cursor}`, the Italian ones with `${cursore}` (see `CURSOR`).
pub fn defaults() -> Vec<Snippet> {
    defaults_in(crate::i18n::lang())
}

fn defaults_in(l: Lang) -> Vec<Snippet> {
    let snip = |name, abbrev, description, scope, text| snip(tr_in(l, name), abbrev, tr_in(l, description), scope, tr_in(l, text));
    let mut v = vec![
        snip(tn!("Seleziona righe"), "sel", tn!("SELECT * da una tabella"), "sql", tn!("SELECT *\nFROM ${tabella}${cursore};")),
        snip(tn!("Conta righe"), "selc", tn!("SELECT COUNT(*) con condizione"), "sql", tn!("SELECT COUNT(*)\nFROM ${tabella}\nWHERE ${condizione}${cursore};")),
        snip(tn!("Inserisci riga"), "ins", tn!("INSERT INTO … VALUES"), "sql", tn!("INSERT INTO ${tabella} (${colonne})\nVALUES (${valori})${cursore};")),
        snip(tn!("Aggiorna righe"), "upd", tn!("UPDATE con WHERE"), "sql", tn!("UPDATE ${tabella}\nSET ${colonna} = ${valore}\nWHERE ${condizione}${cursore};")),
        snip(tn!("Elimina righe"), "del", tn!("DELETE con WHERE"), "sql", tn!("DELETE FROM ${tabella}\nWHERE ${condizione}${cursore};")), // i18n:ok, an abbreviation to type
        snip(tn!("Prime righe"), "top", tn!("Le prime 100 righe (LIMIT)"), "sql", tn!("SELECT *\nFROM ${tabella}\nLIMIT 100${cursore};")),
        snip(tn!("Prime righe"), "top", tn!("Le prime 100 righe (TOP)"), "sqlserver", tn!("SELECT TOP 100 *\nFROM ${tabella}${cursore};")),
        snip(tn!("Prime righe"), "limit", tn!("Le prime 100 righe (LIMIT)"), "sql", tn!("SELECT *\nFROM ${tabella}\nLIMIT 100${cursore};")),
        snip(tn!("Prime righe"), "limit", tn!("Le prime 100 righe (TOP)"), "sqlserver", tn!("SELECT TOP 100 *\nFROM ${tabella}${cursore};")),
        snip(tn!("Cerca documenti"), "find", tn!("find con filtro"), "mongodb", tn!("db.${raccolta}.find({ ${filtro} })${cursore}")),
        snip(
            tn!("Aggregazione"),
            "aggregate",
            tn!("aggregate con $match e $group"),
            "mongodb",
            tn!("db.${raccolta}.aggregate([\n  { $match: { ${filtro} } },\n  { $group: { _id: \"$${campo}\", totale: { $sum: 1 } } }\n])${cursore}"),
        ),
        snip(tn!("Aggiorna documenti"), "updateMany", tn!("updateMany con filtro e $set"), "mongodb", tn!("db.${raccolta}.updateMany(\n  { ${filtro} },\n  { $set: { ${campo}: ${valore} } }\n)${cursore}")),
    ];
    for (i, s) in v.iter_mut().enumerate() {
        s.id = i as u64 + 1;
    }
    v
}

/// The same snippet as one of the predefined ones, in any language (not exported unless changed).
pub fn is_default(s: &Snippet) -> bool {
    [Lang::It, Lang::En].into_iter().flat_map(defaults_in).any(|d| d.abbrev == s.abbrev && d.scope == s.scope && same_text(&d.text, &s.text) && d.name == s.name)
}

/// The placeholder for where the cursor ends, in Italian and in English: both always work.
const CURSOR: [&str; 2] = ["cursore", "cursor"];

/// The same text, however the cursor is written.
fn same_text(a: &str, b: &str) -> bool {
    let one = |t: &str| t.replace("${cursor}", "${cursore}");
    a == b || one(a) == one(b)
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct File {
    version: u32,
    snippets: Vec<Snippet>,
}

pub struct Library {
    pub snippets: Vec<Snippet>,
    pub next_id: u64,
    /// screenshot / test runs never write the file
    pub no_save: bool,
}

impl Default for Library {
    fn default() -> Self {
        Library::with(defaults())
    }
}

impl Library {
    pub fn with(snippets: Vec<Snippet>) -> Library {
        let next_id = snippets.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        Library { snippets, next_id, no_save: false }
    }

    fn path() -> PathBuf {
        crate::model::app_dir().join("snippets.json")
    }

    pub fn load() -> Library {
        let p = Self::path();
        let Ok(text) = std::fs::read_to_string(&p) else { return Library::default() };
        match serde_json::from_str::<File>(text.trim_start_matches('\u{feff}')) {
            Ok(f) => {
                let mut lib = Library::with(f.snippets);
                // ids must be unique (a file edited by hand)
                let mut seen = std::collections::HashSet::new();
                for s in lib.snippets.iter_mut() {
                    if s.id == 0 || !seen.insert(s.id) {
                        s.id = lib.next_id;
                        lib.next_id += 1;
                        seen.insert(s.id);
                    }
                }
                lib
            }
            Err(e) => {
                let bak = p.with_file_name("snippets-illeggibile.json");
                let _ = std::fs::copy(&p, &bak);
                crate::applog::write(&format!("Snippet: snippets.json non leggibile ({e}), copiato in {}; uso i predefiniti", bak.display()));
                Library::default()
            }
        }
    }

    pub fn save(&self) {
        if self.no_save {
            return;
        }
        let f = File { version: 1, snippets: self.snippets.clone() };
        if let Ok(text) = serde_json::to_string_pretty(&f) {
            // readable only by the user (0600 on macOS/Linux), replaced in one step
            if let Err(e) = crate::secrets::write_private(&Self::path(), text.as_bytes()) {
                crate::applog::write(&format!("Snippet: salvataggio non riuscito: {e}"));
            }
        }
    }

    /// First start: the predefined snippets are written as they are now, so changing the
    /// language later doesn't change them.
    pub fn save_if_new(&self) {
        if !Self::path().exists() {
            self.save();
        }
    }

    /// Adds the predefined snippets that are missing, in the language on screen (one that is
    /// there in the other language isn't missing). Returns how many.
    pub fn restore_defaults(&mut self) -> usize {
        let known = [Lang::It, Lang::En].map(defaults_in);
        let missing: Vec<Snippet> = defaults().into_iter().enumerate().filter(|(i, _)| !known.iter().any(|v| self.has(&v[*i]))).map(|(_, d)| d).collect();
        self.merge(&missing).0
    }

    /// A snippet that does the same is already there.
    fn has(&self, s: &Snippet) -> bool {
        self.snippets.iter().any(|x| x.abbrev.eq_ignore_ascii_case(&s.abbrev) && x.scope == s.scope && same_text(&x.text, &s.text))
    }

    pub fn get(&self, id: u64) -> Option<&Snippet> {
        self.snippets.iter().find(|s| s.id == id)
    }

    /// Adds (id 0) or replaces (same id) a snippet; returns its id.
    pub fn put(&mut self, mut s: Snippet) -> u64 {
        if let Some(x) = self.snippets.iter_mut().find(|x| x.id == s.id && s.id != 0) {
            *x = s.clone();
            return s.id;
        }
        s.id = self.next_id.max(1);
        self.next_id = s.id + 1;
        let id = s.id;
        self.snippets.push(s);
        id
    }

    pub fn remove(&mut self, id: u64) {
        self.snippets.retain(|s| s.id != id);
    }

    /// The snippet with this abbreviation for an editor of this kind (the most specific scope).
    pub fn find_abbrev(&self, abbrev: &str, kind: Option<DriverKind>) -> Option<&Snippet> {
        self.snippets.iter().filter(|s| s.applies(kind) && s.abbrev.eq_ignore_ascii_case(abbrev)).max_by_key(|s| s.specificity())
    }

    /// Snippets for the suggestions: abbreviations starting with `prefix`, one per abbreviation
    /// (the most specific), exact match first.
    pub fn matching(&self, prefix: &str, kind: Option<DriverKind>) -> Vec<&Snippet> {
        let p = prefix.to_lowercase();
        let mut out: Vec<&Snippet> = Vec::new();
        for s in self.snippets.iter().filter(|s| s.applies(kind) && s.abbrev.to_lowercase().starts_with(&p)) {
            match out.iter_mut().find(|x| x.abbrev.eq_ignore_ascii_case(&s.abbrev)) {
                Some(x) if s.specificity() > x.specificity() => *x = s,
                Some(_) => {}
                None => out.push(s),
            }
        }
        out.sort_by_key(|s| (s.abbrev.to_lowercase() != p, s.abbrev.to_lowercase()));
        out
    }

    /// The panel's search: name, abbreviation, description and text.
    pub fn search(&self, q: &str) -> Vec<&Snippet> {
        let q = q.trim().to_lowercase();
        let mut v: Vec<&Snippet> = self
            .snippets
            .iter()
            .filter(|s| q.is_empty() || [&s.name, &s.abbrev, &s.description, &s.text].iter().any(|f| f.to_lowercase().contains(&q)))
            .collect();
        v.sort_by_key(|s| (s.abbrev.to_lowercase(), s.scope.clone()));
        v
    }

    /// Another snippet with the same abbreviation and scope (abbreviations must be unique there).
    pub fn clash(&self, s: &Snippet) -> Option<&Snippet> {
        self.snippets.iter().find(|x| x.id != s.id && x.scope == s.scope && x.abbrev.eq_ignore_ascii_case(&s.abbrev))
    }

    /// Import from a .dbnova file: identical snippets are skipped; one whose abbreviation is
    /// taken (in the same scope) gets a free one ("sel2"…). Returns (added, skipped).
    pub fn merge(&mut self, incoming: &[Snippet]) -> (usize, usize) {
        let (mut added, mut skipped) = (0, 0);
        for s in incoming {
            if !valid_abbrev(&s.abbrev) || s.text.is_empty() {
                skipped += 1;
                continue;
            }
            if self.has(s) {
                skipped += 1;
                continue;
            }
            let mut n = Snippet { id: 0, ..s.clone() };
            let mut k = 2;
            while self.clash(&n).is_some() {
                n.abbrev = format!("{}{k}", s.abbrev);
                k += 1;
            }
            if n.name.trim().is_empty() {
                n.name = n.abbrev.clone();
            }
            self.put(n);
            added += 1;
        }
        (added, skipped)
    }
}

// --------------------------------------------------------------------------------- placeholders

/// A snippet's text ready to insert: `${nome}` becomes "nome" (a stop, selected when reached),
/// `${cursore}` or `${cursor}` is where the cursor ends. Positions are characters from the start of `text`.
#[derive(Debug, PartialEq)]
pub struct Expansion {
    pub text: String,
    pub stops: Vec<(usize, usize)>,
    pub end: Option<usize>,
}

/// Expands a snippet's text; `indent` goes at the start of each of its lines after the first
/// (the indentation of the line it is written on).
pub fn expand(template: &str, indent: &str) -> Expansion {
    let t = template.replace("\r\n", "\n").replace('\n', &format!("\n{indent}"));
    let c: Vec<char> = t.chars().collect();
    let (mut text, mut stops, mut end, mut seen) = (String::new(), Vec::new(), None, Vec::<String>::new());
    let mut n = 0usize;
    let mut i = 0;
    while i < c.len() {
        if c[i] == '$' && c.get(i + 1) == Some(&'{') {
            if let Some(close) = c[i + 2..].iter().take(41).position(|&x| x == '}') {
                let name: String = c[i + 2..i + 2 + close].iter().collect();
                if !name.is_empty() && name.chars().all(|x| x.is_alphanumeric() || x == '_') {
                    if CURSOR.contains(&name.as_str()) {
                        end.get_or_insert(n);
                    } else {
                        let len = name.chars().count();
                        if !seen.contains(&name) {
                            stops.push((n, n + len));
                            seen.push(name.clone());
                        }
                        text.push_str(&name);
                        n += len;
                    }
                    i += close + 3;
                    continue;
                }
            }
        }
        text.push(c[i]);
        n += 1;
        i += 1;
    }
    Expansion { text, stops, end }
}

/// Tab / Maiusc+Tab move between the stops of a snippet just inserted, Esc ends.
/// Positions are characters in the editor's text.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub stops: Vec<(usize, usize)>,
    pub cur: usize,
    /// where the cursor goes after the last stop
    pub end: usize,
    /// the text's length when last seen (each change is taken as typed in the current stop)
    pub len: usize,
}

impl Session {
    /// The session for an expansion inserted at `at` (None when it has no stops).
    pub fn new(at: usize, e: &Expansion, text_len: usize) -> Option<Session> {
        if e.stops.is_empty() {
            return None;
        }
        let stops = e.stops.iter().map(|(a, b)| (a + at, b + at)).collect();
        Some(Session { stops, cur: 0, end: at + e.end.unwrap_or(e.text.chars().count()), len: text_len })
    }

    pub fn current(&self) -> (usize, usize) {
        self.stops[self.cur]
    }

    /// The text is now `len` characters, the cursor at `cursor`. Returns false when the cursor
    /// has left the current stop (the session is over).
    pub fn track(&mut self, len: usize, cursor: usize) -> bool {
        if len != self.len {
            let delta = len as isize - self.len as isize;
            let (s, e) = self.stops[self.cur];
            let shift = |x: usize| (x as isize + delta).max(s as isize) as usize;
            for (k, st) in self.stops.iter_mut().enumerate() {
                if k == self.cur {
                    st.1 = shift(st.1);
                } else if st.0 >= e && k > self.cur {
                    *st = (shift(st.0), shift(st.1));
                }
            }
            if self.end >= e {
                self.end = shift(self.end);
            }
            self.len = len;
        }
        let (s, e) = self.stops[self.cur];
        cursor >= s && cursor <= e
    }

    /// Tab: the next stop to select, or None after the last one (the cursor goes to `end`).
    pub fn next(&mut self) -> Option<(usize, usize)> {
        if self.cur + 1 < self.stops.len() {
            self.cur += 1;
            Some(self.stops[self.cur])
        } else {
            None
        }
    }

    /// Maiusc+Tab: the previous stop.
    pub fn prev(&mut self) -> (usize, usize) {
        self.cur = self.cur.saturating_sub(1);
        self.stops[self.cur]
    }
}

/// The abbreviation right before `cursor` (letters, digits, "_", not after "." or "$"):
/// (where it starts, the word).
pub fn word_before(text: &str, cursor: usize) -> Option<(usize, String)> {
    let c: Vec<char> = text.chars().collect();
    let cursor = cursor.min(c.len());
    let mut s = cursor;
    while s > 0 && (c[s - 1].is_alphanumeric() || c[s - 1] == '_') {
        s -= 1;
    }
    if s == cursor || (s > 0 && matches!(c[s - 1], '.' | '$' | '@' | '#' | '`' | '"' | '\'' | '[' | ':')) {
        return None;
    }
    Some((s, c[s..cursor].iter().collect()))
}

/// The white space at the start of the line holding `pos` (snippet lines get the same).
pub fn line_indent(text: &str, pos: usize) -> String {
    let c: Vec<char> = text.chars().collect();
    let start = c[..pos.min(c.len())].iter().rposition(|&x| x == '\n').map(|i| i + 1).unwrap_or(0);
    c[start..].iter().take_while(|x| **x == ' ' || **x == '\t').collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_cover_the_asked_ones() {
        let lib = Library::default();
        let sql = Some(DriverKind::Postgres);
        for a in ["sel", "selc", "ins", "upd", "del", "top", "limit"] {
            assert!(lib.find_abbrev(a, sql).is_some(), "{a}");
        }
        assert!(lib.find_abbrev("upd", sql).unwrap().text.contains("WHERE"));
        assert!(lib.find_abbrev("del", sql).unwrap().text.contains("WHERE"));
        assert!(lib.find_abbrev("selc", sql).unwrap().text.contains("COUNT(*)"));
        // top / limit follow the database
        assert!(lib.find_abbrev("top", Some(DriverKind::SqlServer)).unwrap().text.contains("TOP 100"));
        assert!(lib.find_abbrev("top", Some(DriverKind::MySql)).unwrap().text.contains("LIMIT 100"));
        assert!(lib.find_abbrev("limit", Some(DriverKind::SqlServer)).unwrap().text.contains("TOP 100"));
        assert!(lib.find_abbrev("limit", Some(DriverKind::Sqlite)).unwrap().text.contains("LIMIT 100"));
        // MongoDB: its own, and no SQL ones
        let m = Some(DriverKind::MongoDb);
        for a in ["find", "aggregate", "updateMany"] {
            assert!(lib.find_abbrev(a, m).is_some(), "{a}");
        }
        assert!(lib.find_abbrev("sel", m).is_none());
        assert!(lib.find_abbrev("find", sql).is_none());
        assert!(lib.snippets.iter().all(|s| valid_abbrev(&s.abbrev) && is_default(s)));
    }

    #[test]
    fn defaults_are_known_in_both_languages() {
        let (it, en) = (defaults_in(Lang::It), defaults_in(Lang::En));
        assert_eq!((it[0].name.as_str(), it[0].text.as_str()), ("Seleziona righe", "SELECT *\nFROM ${tabella}${cursore};"));
        assert_eq!((en[0].name.as_str(), en[0].text.as_str()), ("Select rows", "SELECT *\nFROM ${table}${cursor};"));
        assert!(it.iter().all(|s| s.text.contains("${cursore}")) && en.iter().all(|s| s.text.contains("${cursor}")));
        assert!(it.iter().chain(&en).all(is_default));
        // the other way to write the cursor doesn't make it another snippet
        let other = Snippet { text: en[0].text.replace("${cursor}", "${cursore}"), ..en[0].clone() };
        assert!(is_default(&other) && Library::with(vec![other]).has(&en[0]));
        assert!(!is_default(&Snippet { text: "SELECT 1".into(), ..en[0].clone() }));
        for (a, b) in it.iter().zip(&en) {
            assert_eq!((&a.abbrev, &a.scope), (&b.abbrev, &b.scope));
            let (x, y) = (expand(&a.text, ""), expand(&b.text, ""));
            assert_eq!((x.stops.len(), x.end.is_some()), (y.stops.len(), y.end.is_some()), "{}", a.abbrev);
        }
        // Italian snippets, interface in English: only the deleted one comes back, in English
        let mut lib = Library::with(it);
        assert_eq!(crate::i18n::with_lang(Lang::En, || lib.restore_defaults()), 0);
        lib.remove(1);
        assert_eq!(crate::i18n::with_lang(Lang::En, || lib.restore_defaults()), 1);
        assert_eq!(lib.find_abbrev("sel", None).unwrap().name, "Select rows");
    }

    #[test]
    fn suggestions_one_per_abbreviation_exact_first() {
        let lib = Library::default();
        let v: Vec<&str> = lib.matching("sel", Some(DriverKind::MySql)).iter().map(|s| s.abbrev.as_str()).collect();
        assert_eq!(v, ["sel", "selc"]);
        let v = lib.matching("to", Some(DriverKind::SqlServer));
        assert_eq!(v.len(), 1);
        assert!(v[0].text.contains("TOP"));
    }

    #[test]
    fn placeholders_and_cursor() {
        let e = expand("UPDATE ${tabella}\nSET ${colonna} = ${valore}\nWHERE ${condizione}${cursore};", "  ");
        assert_eq!(e.text, "UPDATE tabella\n  SET colonna = valore\n  WHERE condizione;");
        assert_eq!(e.stops, vec![(7, 14), (21, 28), (31, 37), (46, 56)]);
        assert_eq!(e.end, Some(56));
        // the cursor in English; both: the first one
        assert_eq!(expand("SELECT ${column}${cursor};", ""), Expansion { text: "SELECT column;".into(), stops: vec![(7, 13)], end: Some(13) });
        assert_eq!(expand("a${cursor}b${cursore}", ""), Expansion { text: "ab".into(), stops: vec![], end: Some(1) });
        // the same name twice: one stop; "$" before a placeholder stays; no cursore: the end
        let e = expand("\"$${campo}\" ${campo} ${x", "");
        assert_eq!(e.text, "\"$campo\" campo ${x");
        assert_eq!(e.stops, vec![(2, 7)]);
        assert_eq!(e.end, None);
    }

    #[test]
    fn typing_in_a_stop_moves_the_others() {
        let e = expand("DELETE FROM ${tabella}\nWHERE ${condizione}${cursore};", "");
        let mut s = Session::new(0, &e, e.text.chars().count()).unwrap();
        assert_eq!(s.current(), (12, 19));
        // "tabella" (7) replaced by "ordini_2024" (11): +4, cursor at the end of it
        assert!(s.track(e.text.chars().count() + 4, 23));
        assert_eq!(s.current(), (12, 23));
        assert_eq!(s.next(), Some((30, 40)));
        // the condition emptied: -10
        assert!(s.track(e.text.chars().count() - 6, 30));
        assert_eq!(s.current(), (30, 30));
        assert_eq!(s.end, 30);
        assert_eq!(s.next(), None);
        assert_eq!(s.prev(), (12, 23));
        // the cursor going elsewhere ends it
        assert!(!s.track(s.len, 0));
        let mut s2 = Session::new(0, &e, e.text.chars().count()).unwrap();
        assert!(!s2.track(e.text.chars().count(), 2));
        assert!(Session::new(0, &expand("SELECT 1${cursore}", ""), 8).is_none());
    }

    #[test]
    fn abbreviation_before_the_cursor() {
        assert_eq!(word_before("  sel", 5), Some((2, "sel".into())));
        assert_eq!(word_before("db.users.find", 13), None);
        assert_eq!(word_before("x $sel", 6), None);
        assert_eq!(word_before("sel ", 4), None);
        assert_eq!(line_indent("a\n    sel", 9), "    ");
    }

    #[test]
    fn import_skips_the_same_and_renames_clashes() {
        let mut lib = Library::default();
        let n = lib.snippets.len();
        let mine = Snippet { id: 77, name: "Ordini aperti".into(), abbrev: "ord".into(), text: "SELECT * FROM ordini WHERE stato = 'A'".into(), scope: "sql".into(), ..Default::default() };
        let other_sel = Snippet { id: 3, name: "Il mio sel".into(), abbrev: "sel".into(), text: "SELECT 1".into(), scope: "sql".into(), ..Default::default() };
        let (a, s) = lib.merge(&[defaults()[0].clone(), mine.clone(), other_sel, Snippet { abbrev: "no spazi".into(), text: "x".into(), ..Default::default() }]);
        assert_eq!((a, s), (2, 2));
        assert_eq!(lib.snippets.len(), n + 2);
        assert!(lib.find_abbrev("ord", None).is_some());
        assert_eq!(lib.find_abbrev("sel2", None).unwrap().text, "SELECT 1");
        // ids stay unique
        let mut ids: Vec<u64> = lib.snippets.iter().map(|s| s.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), lib.snippets.len());
        // importing again adds nothing
        assert_eq!(lib.merge(&[mine]), (0, 1));
    }

    #[test]
    fn files_from_other_versions_still_read() {
        let f: File = serde_json::from_str(r#"{"version": 2, "snippets": [{"id": 4, "abbrev": "x", "text": "SELECT", "scope": "oracle", "nuovo": 1}]}"#).unwrap();
        let lib = Library::with(f.snippets);
        assert_eq!(lib.snippets[0].abbrev, "x");
        // an unknown scope never applies, but the snippet stays
        assert!(lib.find_abbrev("x", Some(DriverKind::Postgres)).is_none());
        assert_eq!(scope_label("oracle"), "oracle");
        assert_eq!(lib.next_id, 5);
    }
}
