//! Tests that read the sources: `assets/lang/en.json` has every text of `t!`, `tf!`, `tc!` and
//! `tn!`, with the same placeholders, and nothing else; and the list of the texts in Italian that
//! don't go through the translation yet:
//! `cargo test texts_left_to_translate -- --ignored --nocapture`.

use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

// ----------------------------------------------------------------------------- reading Rust

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    /// a name or keyword
    Word(String),
    /// a string literal, as the program sees it
    Str(String),
    Sign(char),
}

/// The words, texts and signs of a source, with their line. Comments are left out.
fn tokens(src: &str) -> Vec<(usize, Tok)> {
    let c: Vec<char> = src.replace("\r\n", "\n").chars().collect();
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    let (mut out, mut i, mut line) = (Vec::new(), 0, 1);
    while i < c.len() {
        let start = line;
        match at(i) {
            '\n' => {
                line += 1;
                i += 1;
            }
            x if x.is_whitespace() => i += 1,
            '/' if at(i + 1) == '/' => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            }
            '/' if at(i + 1) == '*' => {
                let mut depth = 0;
                while i < c.len() {
                    if at(i) == '/' && at(i + 1) == '*' {
                        depth += 1;
                        i += 2;
                    } else if at(i) == '*' && at(i + 1) == '/' {
                        depth -= 1;
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        line += usize::from(c[i] == '\n');
                        i += 1;
                    }
                }
            }
            // r"…", r#"…"#, br"…"
            'r' | 'b' if {
                let r = i + usize::from(at(i) == 'b');
                let mut k = r + 1;
                while at(k) == '#' {
                    k += 1;
                }
                at(r) == 'r' && at(k) == '"'
            } =>
            {
                i += usize::from(at(i) == 'b') + 1;
                let mut hashes = 0;
                while at(i) == '#' {
                    hashes += 1;
                    i += 1;
                }
                i += 1;
                let from = i;
                while i < c.len() && !(c[i] == '"' && (1..=hashes).all(|h| at(i + h) == '#')) {
                    line += usize::from(c[i] == '\n');
                    i += 1;
                }
                out.push((start, Tok::Str(c[from..i.min(c.len())].iter().collect())));
                i += 1 + hashes;
            }
            '"' => {
                i += 1;
                let mut s = String::new();
                while i < c.len() && c[i] != '"' {
                    line += usize::from(c[i] == '\n');
                    if c[i] != '\\' {
                        s.push(c[i]);
                        i += 1;
                        continue;
                    }
                    i += 2;
                    match at(i - 1) {
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        'r' => s.push('\r'),
                        '0' => s.push('\0'),
                        'x' => {
                            let v: String = c[i..i + 2].iter().collect();
                            s.push(u8::from_str_radix(&v, 16).map_or('?', char::from));
                            i += 2;
                        }
                        'u' => {
                            let end = (i..c.len()).find(|&k| c[k] == '}').unwrap_or(i);
                            let v: String = c[i + 1..end].iter().collect();
                            s.push(u32::from_str_radix(&v, 16).ok().and_then(char::from_u32).unwrap_or('?'));
                            i = end + 1;
                        }
                        // a line that goes on: the spaces of the next one don't count
                        '\n' => {
                            line += 1;
                            while at(i).is_whitespace() && i < c.len() {
                                line += usize::from(c[i] == '\n');
                                i += 1;
                            }
                        }
                        x => s.push(x),
                    }
                }
                i += 1;
                out.push((start, Tok::Str(s)));
            }
            // 'x', '\n' (not a lifetime)
            '\'' if at(i + 1) == '\\' || at(i + 2) == '\'' => {
                i += if at(i + 1) == '\\' { 3 } else { 2 };
                while i < c.len() && c[i] != '\'' {
                    i += 1;
                }
                i += 1;
            }
            x if x.is_alphanumeric() || x == '_' => {
                let from = i;
                while at(i).is_alphanumeric() || at(i) == '_' {
                    i += 1;
                }
                out.push((start, Tok::Word(c[from..i].iter().collect())));
            }
            x => {
                out.push((start, Tok::Sign(x)));
                i += 1;
            }
        }
    }
    out
}

/// Where the bracket opened at `open` closes.
fn closing(t: &[(usize, Tok)], open: usize) -> usize {
    let mut depth = 0;
    for (i, (_, tok)) in t.iter().enumerate().skip(open) {
        match tok {
            Tok::Sign('(' | '[' | '{') => depth += 1,
            Tok::Sign(')' | ']' | '}') => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    t.len()
}

fn is_word(t: &[(usize, Tok)], i: usize, w: &str) -> bool {
    matches!(t.get(i), Some((_, Tok::Word(x))) if x == w)
}

fn is_sign(t: &[(usize, Tok)], i: usize, c: char) -> bool {
    matches!(t.get(i), Some((_, Tok::Sign(x))) if *x == c)
}

/// Without the test modules (`#[cfg(test)] mod … { … }`, also `pub(crate) mod`).
fn without_tests(t: Vec<(usize, Tok)>) -> Vec<(usize, Tok)> {
    let mut out = Vec::with_capacity(t.len());
    let mut i = 0;
    while i < t.len() {
        let cfg_test = is_sign(&t, i, '#') && is_word(&t, i + 2, "cfg") && is_word(&t, i + 4, "test") && is_sign(&t, i + 6, ']');
        let m = if is_word(&t, i + 7, "pub") && is_sign(&t, i + 8, '(') { i + 11 } else { i + 7 };
        if cfg_test && is_word(&t, m, "mod") {
            i = if is_sign(&t, m + 2, '{') { closing(&t, m + 2) + 1 } else { m + 3 };
            continue;
        }
        out.push(t[i].clone());
        i += 1;
    }
    out
}

fn sources() -> Vec<(String, Vec<(usize, Tok)>)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    walk(&root.join("src"), &mut files);
    files.sort();
    files
        .iter()
        .map(|p| (p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"), p))
        // these tests, and the ones against real servers (a test module in its own file)
        .filter(|(n, _)| n != "src/i18n/check.rs" && n != "src/db/it.rs")
        .map(|(n, p)| (n, without_tests(tokens(&std::fs::read_to_string(p).unwrap()))))
        .collect()
}

/// The translation macros in a source: (line, key in en.json, first and last token).
fn marked(t: &[(usize, Tok)]) -> Vec<(usize, String, usize, usize)> {
    let mut out = Vec::new();
    for i in 0..t.len() {
        let Tok::Word(name) = &t[i].1 else { continue };
        if !["t", "tf", "tf_in", "tc", "tcf", "tn"].contains(&name.as_str()) || !is_sign(t, i + 1, '!') || !is_sign(t, i + 2, '(') {
            continue;
        }
        let end = closing(t, i + 2);
        let mut texts = t[i + 3..end].iter().filter_map(|x| if let Tok::Str(s) = &x.1 { Some(s.as_str()) } else { None });
        let Some(first) = texts.next() else { continue };
        let key = if name.starts_with("tc") { format!("{first}|{}", texts.next().unwrap_or_default()) } else { first.to_string() };
        out.push((t[i].0, key, i, end));
    }
    out
}

/// en.json as written, repeated keys included.
fn entries() -> Vec<(String, String)> {
    struct Pairs(Vec<(String, String)>);
    impl<'de> serde::Deserialize<'de> for Pairs {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            struct V;
            impl<'de> serde::de::Visitor<'de> for V {
                type Value = Pairs;
                fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                    f.write_str("testi")
                }
                fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<Pairs, A::Error> {
                    let mut v = Vec::new();
                    while let Some(e) = m.next_entry()? {
                        v.push(e);
                    }
                    Ok(Pairs(v))
                }
            }
            d.deserialize_map(V)
        }
    }
    serde_json::from_str::<Pairs>(EN).expect("assets/lang/en.json non è valido").0
}

/// The names of the values given to a `tf!` (`, name = …` at its first level).
fn value_names(t: &[(usize, Tok)], open: usize, end: usize) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut i = open + 1;
    while i < end {
        match &t[i].1 {
            Tok::Sign('(' | '[' | '{') => i = closing(t, i),
            Tok::Sign(',') if is_sign(t, i + 2, '=') && !is_sign(t, i + 3, '=') => {
                if let Some((_, Tok::Word(w))) = t.get(i + 1) {
                    out.insert(w.clone());
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

fn names(text: &str) -> BTreeSet<String> {
    pieces(text).iter().filter_map(|p| if let Piece::Name(n) = p { Some(n.to_string()) } else { None }).collect()
}

#[test]
fn every_text_has_its_english() {
    let en: BTreeMap<String, String> = entries().into_iter().collect();
    let mut wrong = Vec::new();
    let mut used = BTreeSet::new();
    for (file, t) in sources() {
        for (line, key, from, to) in marked(&t) {
            used.insert(key.clone());
            if ["tf", "tf_in", "tcf"].iter().any(|m| is_word(&t, from, m)) && value_names(&t, from + 2, to) != names(&key) {
                wrong.push(format!("{file}:{line}: i valori non corrispondono ai segnaposto: {key:?}"));
            }
            // without the context of `tc!`
            let with_context = is_word(&t, from, "tc") || is_word(&t, from, "tcf");
            let text = key.split_once('|').filter(|_| with_context).map_or(key.as_str(), |x| x.1);
            let Some(e) = en.get(&key) else {
                wrong.push(format!("{file}:{line}: manca in en.json: {key:?}"));
                continue;
            };
            let mut bad = |why: &str| wrong.push(format!("{file}:{line}: {why}: {text:?} → {e:?}"));
            if e.trim().is_empty() {
                bad("inglese vuoto");
            }
            let simple = |n: &String| !n.is_empty() && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
            // `t!` and `tc!` give the text as it is: their braces are only braces (`{ campo: 1 }`,
            // a snippet's `${tabella}`, which may be in a `tn!` too)
            if is_word(&t, from, "t") || is_word(&t, from, "tc") || text.contains("${") {
                if names(&text.replace("${", "$")).iter().any(simple) {
                    bad("un segnaposto senza valore: serve tf!");
                }
            } else if names(text) != names(e) {
                bad("segnaposto diversi");
            } else if !names(text).iter().all(simple) {
                bad("segnaposto senza un nome semplice");
            }
            // Maiusc, Invio… stay as they are: `theme::kbd` translates them, in one place
            let has = |t: &str, key: &str| t.split(|c: char| !c.is_alphanumeric()).filter(|w| *w == key).count();
            if crate::theme::KEYS.iter().any(|(it, en)| has(text, it) != has(e, it) || (has(text, it) > 0 && has(e, en) > 0)) {
                bad("i nomi dei tasti restano in italiano");
            }
            if e.contains(['«', '»']) {
                bad("in inglese le virgolette sono “ ”");
            }
            if text.ends_with('…') != e.ends_with('…') || text.starts_with(' ') != e.starts_with(' ') || text.ends_with(' ') != e.ends_with(' ') {
                bad("inizio o fine diversi");
            }
        }
    }
    for k in en.keys().filter(|k| !used.contains(*k)) {
        wrong.push(format!("en.json: voce non usata: {k:?}"));
    }
    assert!(wrong.is_empty(), "{} problemi:\n{}", wrong.len(), wrong.join("\n"));
}

// ------------------------------------------------------------------------ what's left to do

/// Words found in the texts of Dbnova and not in English, SQL or the names used by the code.
const ITALIAN: &str = "il lo gli del della dei delle dello degli dell dal dalla dai dalle nel nella nei nelle nell sul sulla sui sulle \
    al alla alle allo agli ai un una uno di da si se su non che chi con senza questo questa questi queste sono viene vengono ogni \
    tutti tutte tutto tutta solo anche quando dove ora poi prima dopo nessun nessuna nessuno troppo nuovo nuova nuovi nuove nome nomi \
    riga righe colonna colonne tabella tabelle vista viste raccolta raccolte collezione collezioni campo campi scheda schede \
    connessione connessioni connetti disconnetti errore errori salva apri chiudi annulla elimina modifica modifiche modificata esegui copia \
    crea aggiungi togli cerca filtra filtro mostra nascondi valore valori istruzione istruzioni dati utente utenti cartella cartelle vuoto \
    vuota svuota riprova continua conferma avanti indietro pagina ordina crescente decrescente cronologia preferenze aiuto finestra \
    struttura chiave chiavi indice indici secondi giorni minuti ore ieri oggi rinomina duplica importa esporta aggiorna incolla taglia \
    seleziona scegli usa metodo operatore comando predefinita predefinito schemi azioni recenti progetto lettura scrittura generale \
    protezioni formattazione impostazioni informazioni lingua tema esempio esempi principale";

/// Whether a text looks like Italian for who uses the app. A help to find what was left out, not
/// a rule: names with `_`, `-`, `:`… and no spaces (ids, settings, files) aren't texts.
fn looks_italian(s: &str) -> bool {
    // "…" alone, or a query
    let letters = pieces(s).iter().any(|p| matches!(p, Piece::Text(t) if t.contains(char::is_alphabetic)));
    if !letters || s.starts_with("SELECT ") || s.starts_with("CREATE TABLE ") {
        return false;
    }
    let name = !s.contains(' ') && s.contains(['_', '-', ':', '/', '\\', '.', '#']);
    if !name && s.contains(['à', 'è', 'é', 'ì', 'ò', 'ù', 'È', '«', '…']) {
        return true;
    }
    // values of the program between { } aren't words
    let text: String = pieces(s).iter().map(|p| if let Piece::Text(t) = p { *t } else { " " }).collect();
    !name && text.split(|c: char| !c.is_alphabetic()).any(|w| w.len() > 1 && ITALIAN.split_whitespace().any(|i| i == w.to_lowercase()))
}

/// Texts that stay in Italian: the log (`applog::write(…)`) and the lines marked `i18n:ok`.
fn left_in_italian(t: &[(usize, Tok)]) -> Vec<(usize, usize)> {
    (0..t.len()).filter(|&i| is_word(t, i, "applog") && is_word(t, i + 3, "write") && is_sign(t, i + 4, '(')).map(|i| (i, closing(t, i + 4))).collect()
}

#[test]
#[ignore = "elenco per chi traduce"]
fn texts_left_to_translate() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut totals = Vec::new();
    for (file, t) in sources() {
        let skip: Vec<(usize, usize)> = marked(&t).into_iter().map(|m| (m.2, m.3)).chain(left_in_italian(&t)).collect();
        let lines: Vec<String> = std::fs::read_to_string(root.join(&file)).unwrap().lines().map(String::from).collect();
        // a text of several lines is marked in the comment above it
        let above = |l: &str| l.trim_start().starts_with("//") && l.contains("i18n:ok");
        let mut n = 0;
        for (i, (line, tok)) in t.iter().enumerate() {
            let Tok::Str(s) = tok else { continue };
            if skip.iter().any(|(from, to)| (*from..=*to).contains(&i)) || !looks_italian(s) || lines[line - 1].contains("i18n:ok") || (*line > 1 && above(&lines[line - 2])) {
                continue;
            }
            n += 1;
            println!("{file}:{line}: {}", s.chars().take(110).collect::<String>().replace('\n', "⏎"));
        }
        if n > 0 {
            totals.push((n, file));
        }
    }
    totals.sort_by(|a, b| b.cmp(a));
    println!("\n{} testi in {} file", totals.iter().map(|x| x.0).sum::<usize>(), totals.len());
    for (n, file) in totals {
        println!("{n:5}  {file}");
    }
}

#[test]
fn italian_is_told_from_the_rest() {
    for s in ["Salva", "Nessuna scheda aperta", "Città", "Eliminare «{n}»?", "{n} righe · {ms} ms", "tabella", "Preferenze > Generale"] {
        assert!(looks_italian(s), "{s}");
    }
    for s in ["SELECT * FROM {} WHERE 1 = 1", "connections.json", "cmd:NewTable", "value_panel", "tabella-dati", "Database", "Script", "%Y-%m-%d", "{nome}", "", "…", "{nome} …", "SELECT a FROM t con JOIN u"] {
        assert!(!looks_italian(s), "{s}");
    }
    let t = tokens("crate::applog::write(&format!(\"Tema: {x} salva\")); ui.label(\"Salva\");");
    let skip = left_in_italian(&t);
    assert_eq!(skip.len(), 1);
    assert!(t.iter().enumerate().filter(|(_, x)| matches!(x.1, Tok::Str(_))).map(|(i, _)| (skip[0].0..=skip[0].1).contains(&i)).eq([true, false]));
}

/// The code that opens a connection reads the errors of drivers and servers (connection lost,
/// certificate, encryption not available, wrong password…), and Dbnova's own messages pass
/// there too: in English each one must be taken for the same thing as in Italian.
#[test]
fn errors_mean_the_same_in_both_languages() {
    use crate::db::{self, ErrWhen};
    let cfg = crate::model::ConnectionConfig { name: "acme".into(), host: "db.example.com".into(), port: 5432, ..Default::default() };
    let read = |e: &str| {
        // what the message for the person says, always in the same language
        let plain = with_lang(Lang::It, || db::humanize(&cfg, e, ErrWhen::Connect));
        (
            db::is_conn_lost(e),
            db::tls::is_cert_error(e),
            db::postgres::tls_failed(e),
            db::mysql::tls_failed(e),
            if plain == e { None } else { plain.split('\n').next().map(str::to_string) },
        )
    };
    // they say "certificato", which means a certificate error in a server's text (Italian Windows),
    // but nobody reads them again: they're shown in the certificate window
    let only_shown = [
        "Il certificato del server non è verificato: nella finestra del certificato puoi controllarlo e scegliere cosa fare.",
        "il server non ha mandato un certificato",
        "per SQL Server i dettagli del certificato non si possono leggere prima dell'accesso",
    ];
    let en: BTreeMap<String, String> = entries().into_iter().collect();
    let mut wrong = BTreeSet::new();
    for (file, t) in sources().iter().filter(|(f, _)| f.starts_with("src/db/") && !["src/db/ddl.rs", "src/db/export.rs", "src/db/import.rs", "src/db/shell.rs"].contains(&f.as_str())) {
        for (_, key, ..) in marked(t) {
            let Some(english) = en.get(&key) else { continue };
            let italian = key.split_once('|').map_or(key.as_str(), |x| x.1);
            let (a, b) = (read(italian), read(english));
            if a != b && !only_shown.contains(&italian) {
                wrong.insert(format!("{file}: {italian:?}\n    it {a:?}\n    en {b:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{} messaggi letti in modo diverso:\n{}", wrong.len(), wrong.into_iter().collect::<Vec<_>>().join("\n"));
}

/// An error goes to the log in the language on screen, and the log goes in the diagnostics: no
/// message of the program lets a server, a user, a path or a name through, in either language.
#[test]
fn errors_in_the_diagnostics_name_nobody() {
    use crate::model::{ConnectionConfig, SshTunnel, Store};
    let mut store = Store::default();
    store.connections = vec![ConnectionConfig {
        name: "Clienti ACME".into(),
        host: "db1.acme.example.com".into(),
        user: "mrossi".into(),
        database: "vendite".into(),
        ssh: SshTunnel { enabled: true, host: "bastion.acme.example.com".into(), user: "deploy_acme".into(), key_path: "D:\\chiavi\\acme_ed25519".into(), ..Default::default() },
        ..Default::default()
    }];
    let secrets = ["acme", "mrossi", "vendite", "buste_paga", "192.0.2."];
    let value = |name: &str| match name {
        "host" => "db1.acme.example.com",
        "server" | "primo" => "deploy_acme@bastion.acme.example.com:22",
        "indirizzo" => "bastion.acme.example.com:22",
        "nodi" => "192.0.2.7:27017",
        "utente" => "deploy_acme",
        "file" => "D:\\chiavi\\acme_ed25519",
        "tabella" | "altra" | "colonna" | "nome" => "buste_paga",
        _ => "1",
    };
    let en: BTreeMap<String, String> = entries().into_iter().collect();
    let mut wrong = BTreeSet::new();
    let mut tried = 0;
    for (file, t) in sources().iter().filter(|(f, _)| f.starts_with("src/db/") || ["src/secrets.rs", "src/crypt.rs", "src/transfer.rs", "src/dbeaver.rs", "src/update.rs"].contains(&f.as_str())) {
        for (_, key, ..) in marked(t) {
            let Some(english) = en.get(&key) else { continue };
            for (template, open) in [(key.as_str(), '«'), (english.as_str(), '“')] {
                let used = names(template);
                // a table's or an object's name is hidden between “”; without them, and between «»
                // in Italian, only the "Struttura:" lines name one
                let objects = ["tabella", "altra", "colonna", "nome"];
                if used.is_empty() || used.iter().any(|n| objects.contains(&n.as_str()) && (open == '«' || !template.contains(&format!("“{{{n}}}”")))) {
                    continue;
                }
                let values: Vec<(&str, &str)> = used.iter().map(|n| (n.as_str(), value(n))).collect();
                let values: Vec<(&str, &dyn std::fmt::Display)> = values.iter().map(|(n, v)| (*n, v as &dyn std::fmt::Display)).collect();
                let error = fill(template, &values);
                for before in ["Errore «Clienti ACME»: ", "Connessione a «Clienti ACME» non riuscita: ", "Test di connessione non riuscito: "] {
                    let line = format!("2026-11-20 10:00:00 {before}{error}");
                    let clean = crate::diagnostics::Anon::new(&store).apply(&crate::applog::redact(&line));
                    tried += 1;
                    if secrets.iter().any(|s| clean.to_lowercase().contains(s)) {
                        wrong.insert(format!("{file}: {clean}"));
                    }
                }
            }
        }
    }
    assert!(tried > 300, "only {tried} lines tried");
    assert!(wrong.is_empty(), "\n{} righe con un nome:\n{}", wrong.len(), wrong.into_iter().collect::<Vec<_>>().join("\n"));
}

#[test]
fn no_text_twice_in_the_file() {
    let mut seen = BTreeSet::new();
    let twice: Vec<String> = entries().into_iter().map(|e| e.0).filter(|k| !seen.insert(k.clone())).collect();
    assert!(twice.is_empty(), "en.json: voci ripetute: {twice:?}");
}

#[test]
fn sources_are_read_as_rust_does() {
    let src = "// t!(\"no\")\nlet a = t!(\"uno \\\"due\\\" \\u{2063}\"); /* t!(\"no\") */\nlet c = '\"'; let l: &'static str = tc!(\"menu\", \"Apri\");\n\
               tf!(\"a \\\n   b {n}\", n = f(\"x\"));\nr#\"t!(\"no\")\"#;\n#[cfg(test)]\nmod tests { fn f() { t!(\"no\"); } }\ntn!(\"dopo\");";
    let t = without_tests(tokens(src));
    let found: Vec<(usize, String)> = marked(&t).into_iter().map(|m| (m.0, m.1)).collect();
    let want = [(2, "uno \"due\" \u{2063}"), (3, "menu|Apri"), (4, "a b {n}"), (9, "dopo")];
    assert_eq!(found, want.map(|(l, k)| (l, k.to_string())));
}
