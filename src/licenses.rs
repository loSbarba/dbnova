//! "Licenze di terze parti": the texts the licences of what is built into Dbnova ask to ship with
//! it, embedded in the program (the sections of THIRD-PARTY.md, then every Rust library; the
//! latter file is made by tools/third-party-licenses.ps1).

use std::sync::OnceLock;

const THIRD_PARTY: &str = include_str!("../THIRD-PARTY.md");
const RUST: &str = include_str!("../assets/licenses/rust-crates.txt");

pub struct Section {
    pub title: String,
    pub text: &'static str,
    /// title and text in lower case, for the search
    lower: String,
}

/// Every section: first the "## " sections of THIRD-PARTY.md (database logos, DBeaver Community),
/// then one per licence text of the Rust libraries.
pub fn sections() -> &'static [Section] {
    static S: OnceLock<Vec<Section>> = OnceLock::new();
    S.get_or_init(|| {
        let mut v = parse_markdown(THIRD_PARTY);
        v.extend(parse(RUST));
        v
    })
}

/// "## title" lines start the sections of THIRD-PARTY.md; what comes before the first is skipped.
fn parse_markdown(all: &'static str) -> Vec<Section> {
    let mut out = Vec::new();
    let mut title: Option<String> = None;
    let mut start = 0usize;
    let mut pos = 0usize;
    fn close(title: Option<String>, text: &'static str, out: &mut Vec<Section>) {
        if let Some(t) = title {
            let text = text.trim();
            out.push(Section { lower: format!("{t}\n{text}").to_lowercase(), title: t, text });
        }
    }
    for line in all.split_inclusive('\n') {
        if let Some(name) = line.trim_end().strip_prefix("## ") {
            close(title.take(), &all[start..pos], &mut out);
            title = Some(name.trim().to_string());
            start = pos + line.len();
        }
        pos += line.len();
    }
    close(title, &all[start..], &mut out);
    out
}

/// "=== names ===" lines start the sections of the generated file.
fn parse(all: &'static str) -> Vec<Section> {
    let mut out = Vec::new();
    let mut title: Option<String> = None;
    let mut start = 0usize;
    let mut pos = 0usize;
    for line in all.split_inclusive('\n') {
        let t = line.trim_end();
        if let Some(name) = t.strip_prefix("=== ").and_then(|x| x.strip_suffix(" ===")) {
            if let Some(prev) = title.take() {
                let text = all[start..pos].trim();
                out.push(Section { lower: format!("{prev}\n{text}").to_lowercase(), title: prev, text });
            }
            title = Some(format!("Librerie Rust: {name}"));
            start = pos + line.len();
        }
        pos += line.len();
    }
    if let Some(prev) = title {
        let text = all[start..].trim();
        out.push(Section { lower: format!("{prev}\n{text}").to_lowercase(), title: prev, text });
    }
    out
}

/// The sections whose title or text contains `query` (all of them when it is empty).
pub fn find(query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    sections().iter().enumerate().filter(|(_, s)| q.is_empty() || s.lower.contains(&q)).map(|(i, _)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_licences_are_built_in() {
        let s = sections();
        assert!(s.len() > 50, "the Rust libraries are listed");
        assert!(s[0].title.starts_with("Loghi dei database"), "{}", s[0].title);
        assert!(s[0].text.contains("Permission is hereby granted"), "Devicon's MIT text ships with the program");
        // DBeaver Community: a section of its own, with its licence
        let d = s.iter().find(|x| x.title == "DBeaver Community").expect("DBeaver Community");
        assert!(d.text.contains("https://github.com/dbeaver/dbeaver") && d.text.contains("Apache-2.0"), "{}", d.text);
        assert!(!s[0].text.contains("DBeaver"), "the logos section ends before it");
        assert!(!find("dbeaver").is_empty());
        // the libraries the program is made of, each findable by name
        for name in ["egui", "rusqlite", "postgres", "mongodb", "ring", "rustls", "serde"] {
            assert!(!find(name).is_empty(), "{name}");
        }
        assert!(find("nessuna-licenza-così").is_empty());
        assert!(s.iter().all(|x| !x.text.trim().is_empty()));
    }
}
