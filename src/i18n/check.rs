//! Tests that read the sources: `assets/lang/en.json` has every text of `t!`, `tf!`, `tc!` and
//! `tn!`, with the same placeholders, and nothing else.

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

/// Without the test modules (`#[cfg(test)] mod … { … }`).
fn without_tests(t: Vec<(usize, Tok)>) -> Vec<(usize, Tok)> {
    let mut out = Vec::with_capacity(t.len());
    let mut i = 0;
    while i < t.len() {
        let cfg_test = is_sign(&t, i, '#') && is_word(&t, i + 2, "cfg") && is_word(&t, i + 4, "test") && is_sign(&t, i + 6, ']');
        if cfg_test && is_word(&t, i + 7, "mod") {
            i = if is_sign(&t, i + 9, '{') { closing(&t, i + 9) + 1 } else { i + 10 };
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
        if !["t", "tf", "tf_in", "tc", "tn"].contains(&name.as_str()) || !is_sign(t, i + 1, '!') || !is_sign(t, i + 2, '(') {
            continue;
        }
        let end = closing(t, i + 2);
        let mut texts = t[i + 3..end].iter().filter_map(|x| if let Tok::Str(s) = &x.1 { Some(s.as_str()) } else { None });
        let Some(first) = texts.next() else { continue };
        let key = if name == "tc" { format!("{first}|{}", texts.next().unwrap_or_default()) } else { first.to_string() };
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
            if (is_word(&t, from, "tf") || is_word(&t, from, "tf_in")) && value_names(&t, from + 2, to) != names(&key) {
                wrong.push(format!("{file}:{line}: i valori non corrispondono ai segnaposto: {key:?}"));
            }
            let text = key.split_once('|').filter(|_| !en.contains_key(&key)).map_or(key.as_str(), |x| x.1);
            let Some(e) = en.get(&key) else {
                wrong.push(format!("{file}:{line}: manca in en.json: {key:?}"));
                continue;
            };
            let mut bad = |why: &str| wrong.push(format!("{file}:{line}: {why}: {text:?} → {e:?}"));
            if e.trim().is_empty() {
                bad("inglese vuoto");
            }
            if names(text) != names(e) {
                bad("segnaposto diversi");
            }
            if names(text).iter().any(|n| n.is_empty() || !n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')) {
                bad("segnaposto senza un nome semplice");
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
