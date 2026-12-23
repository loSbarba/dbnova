//! Suggestions while typing: tables, columns and keywords for SQL; databases, collections,
//! methods, operators and fields for MongoDB.

use crate::db::Names;

/// What a suggestion is: its colour and the word on the right of the list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Table,
    Collection,
    Column,
    Field,
    Method,
    Operator,
    Database,
    Schema,
    Keyword,
    /// a word of the MongoDB shell (db, show, use)
    ShellWord,
    /// what follows "show"
    Command,
    Snippet,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Table => t!("tabella"),
            Kind::Collection => t!("raccolta"),
            Kind::Column => t!("colonna"),
            Kind::Field => t!("campo"),
            Kind::Method => t!("metodo"),
            Kind::Operator => t!("operatore"),
            Kind::Database => t!("database"),
            Kind::Schema => t!("schema"),
            Kind::Keyword => t!("parola chiave"),
            Kind::ShellWord => t!("parola"),
            Kind::Command => t!("comando"),
            Kind::Snippet => "snippet",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub text: String,
    pub kind: Kind,
    /// Text placed after the suggestion (e.g. "(" for methods).
    pub suffix: &'static str,
    /// A snippet (its id): choosing it writes the snippet; `detail` is its name.
    pub snippet: Option<u64>,
    pub detail: String,
}

impl Suggestion {
    pub fn new(text: String, kind: Kind, suffix: &'static str) -> Suggestion {
        Suggestion { text, kind, suffix, snippet: None, detail: String::new() }
    }
}

/// Adds the snippets whose abbreviation starts with the word before the cursor: the one typed
/// exactly comes first (Tab / Invio writes it), the others after the usual suggestions.
pub fn with_snippets(text: &str, cursor: usize, base: Option<(usize, Vec<Suggestion>)>, lib: &crate::snippets::Library, kind: Option<crate::model::DriverKind>, force: bool) -> Option<(usize, Vec<Suggestion>)> {
    let Some((start, word)) = crate::snippets::word_before(text, cursor).or_else(|| force.then_some((cursor.min(text.chars().count()), String::new()))) else { return base };
    if word.is_empty() && !force {
        return base;
    }
    // inside a string or a comment: nothing
    let chars: Vec<char> = text.chars().collect();
    let line_start = chars[..start].iter().rposition(|&c| c == '\n').map(|i| i + 1).unwrap_or(0);
    let line: String = chars[line_start..start].iter().collect();
    if line.chars().filter(|c| *c == '\'' || *c == '"').count() % 2 == 1 || line.contains("--") || line.contains("//") {
        return base;
    }
    let found = lib.matching(&word, kind);
    if found.is_empty() {
        return base;
    }
    let item = |s: &crate::snippets::Snippet| Suggestion { text: s.abbrev.clone(), kind: Kind::Snippet, suffix: "", snippet: Some(s.id), detail: s.name.clone() };
    let (mut exact, rest): (Vec<_>, Vec<_>) = found.into_iter().partition(|s| s.abbrev.eq_ignore_ascii_case(&word) && !word.is_empty());
    let mut out: Vec<Suggestion> = exact.drain(..).map(item).collect();
    match base {
        // the usual list starts at the same word (a word with "." or "$" never gets here)
        Some((b, items)) if b == start => out.extend(items),
        // the usual list is about another word: it stays as it is
        Some(other) => return Some(other),
        None => {}
    }
    out.extend(rest.into_iter().map(item));
    out.truncate(12);
    if out.is_empty() { None } else { Some((start, out)) }
}

const SQL_KEYWORDS: &[&str] = &[
    "SELECT", "FROM", "WHERE", "AND", "OR", "NOT", "INSERT INTO", "VALUES", "UPDATE", "SET", "DELETE FROM", "CREATE TABLE",
    "ALTER TABLE", "DROP TABLE", "JOIN", "LEFT JOIN", "RIGHT JOIN", "INNER JOIN", "ON", "AS", "GROUP BY", "ORDER BY",
    "HAVING", "LIMIT", "OFFSET", "DISTINCT", "UNION", "CASE", "WHEN", "THEN", "ELSE", "END", "NULL", "IS NULL",
    "IS NOT NULL", "IN", "LIKE", "BETWEEN", "EXISTS", "ASC", "DESC", "COUNT(*)", "SUM", "AVG", "MIN", "MAX", "COALESCE",
    "CAST", "WITH", "BEGIN", "COMMIT", "ROLLBACK", "PRIMARY KEY", "FOREIGN KEY", "REFERENCES", "DEFAULT", "INDEX",
    "VIEW", "TRUNCATE", "EXPLAIN", "TOP",
];

const MONGO_DB_METHODS: &[&str] = &["getCollection", "getCollectionNames", "runCommand", "adminCommand", "stats", "version"];
const MONGO_COLL_METHODS: &[&str] = &[
    "find", "findOne", "countDocuments", "estimatedDocumentCount", "aggregate", "distinct", "insertOne", "insertMany",
    "updateOne", "updateMany", "replaceOne", "deleteOne", "deleteMany", "createIndex", "getIndexes", "drop", "stats",
];
const MONGO_CURSOR_METHODS: &[&str] = &["sort", "limit", "skip", "projection", "count", "pretty", "toArray"];
const MONGO_OPERATORS: &[&str] = &[
    "$eq", "$ne", "$gt", "$gte", "$lt", "$lte", "$in", "$nin", "$and", "$or", "$not", "$nor", "$exists", "$type", "$regex",
    "$elemMatch", "$size", "$all", "$set", "$unset", "$inc", "$push", "$pull", "$addToSet", "$rename", "$match", "$group",
    "$sort", "$limit", "$skip", "$project", "$lookup", "$unwind", "$count", "$sum", "$avg", "$min", "$max", "$first",
    "$last", "$addFields", "$facet",
];

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

fn matches(cands: impl IntoIterator<Item = (String, Kind, &'static str)>, prefix: &str, out: &mut Vec<Suggestion>) {
    let p = prefix.to_lowercase();
    let mut starts = Vec::new();
    let mut contains = Vec::new();
    for (t, kind, suffix) in cands {
        let l = t.to_lowercase();
        if l == p || out.iter().any(|s| s.text == t) || starts.iter().chain(contains.iter()).any(|s: &Suggestion| s.text == t) {
            continue;
        }
        if l.starts_with(&p) {
            starts.push(Suggestion::new(t, kind, suffix));
        } else if !p.is_empty() && p.len() >= 2 && l.contains(&p) {
            contains.push(Suggestion::new(t, kind, suffix));
        }
    }
    out.extend(starts);
    out.extend(contains);
}

/// The suggestions for the text at `cursor` (a character index): where the replaced word starts,
/// and the list (best first). `force` shows suggestions even without a typed prefix (Ctrl+Space).
pub fn suggest(text: &str, cursor: usize, mongo: bool, names: &Names, default_db: &str, force: bool) -> Option<(usize, Vec<Suggestion>)> {
    let chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    let mut start = cursor;
    while start > 0 && is_ident(chars[start - 1]) {
        start -= 1;
    }
    let prefix: String = chars[start..cursor].iter().collect();
    let prev = if start > 0 { Some(chars[start - 1]) } else { None };
    let line_start = chars[..start].iter().rposition(|&c| c == '\n').map(|i| i + 1).unwrap_or(0);
    let line_before: String = chars[line_start..start].iter().collect();
    let before_all: String = chars[..start].iter().collect();
    if prefix.is_empty() && prev != Some('.') && !force {
        return None;
    }
    // inside a string or comment: no suggestions
    let quotes = line_before.chars().filter(|c| *c == '\'' || *c == '"').count();
    if quotes % 2 == 1 || line_before.contains("--") || line_before.contains("//") {
        return None;
    }
    let mut out = Vec::new();
    if mongo {
        suggest_mongo(&prefix, prev, &line_before, &before_all, names, default_db, &mut out);
    } else {
        suggest_sql(&prefix, prev, &chars, start, text, names, &mut out);
    }
    out.truncate(12);
    if out.is_empty() { None } else { Some((start, out)) }
}

fn current_db(before: &str, default_db: &str) -> String {
    before
        .lines()
        .rev()
        .find_map(|l| l.trim().strip_prefix("use ").map(|d| d.trim().trim_end_matches(';').to_string()))
        .unwrap_or_else(|| default_db.to_string())
}

fn suggest_mongo(prefix: &str, prev: Option<char>, line: &str, before: &str, names: &Names, default_db: &str, out: &mut Vec<Suggestion>) {
    let db = current_db(before, default_db);
    let colls: Vec<String> = names.mongo_dbs.get(&db).cloned().unwrap_or_default();
    let trimmed = line.trim_start();
    if prev == Some('.') {
        let head = &line[..line.len().saturating_sub(1)];
        let head_t = head.trim_end();
        if head_t.ends_with("db") && !head_t[..head_t.len() - 2].ends_with(|c: char| is_ident(c)) {
            matches(colls.iter().map(|c| (c.clone(), Kind::Collection, "")), prefix, out);
            matches(MONGO_DB_METHODS.iter().map(|m| (m.to_string(), Kind::Method, "(")), prefix, out);
        } else if head_t.ends_with(')') {
            matches(MONGO_CURSOR_METHODS.iter().map(|m| (m.to_string(), Kind::Method, "(")), prefix, out);
        } else {
            matches(MONGO_COLL_METHODS.iter().map(|m| (m.to_string(), Kind::Method, "(")), prefix, out);
        }
        return;
    }
    if trimmed.starts_with("use ") || trimmed == "use" {
        matches(names.mongo_dbs.keys().map(|d| (d.clone(), Kind::Database, "")), prefix, out);
        return;
    }
    if trimmed.starts_with("show ") {
        matches(["dbs", "collections"].iter().map(|s| (s.to_string(), Kind::Command, "")), prefix, out);
        return;
    }
    if prefix.starts_with('$') {
        matches(MONGO_OPERATORS.iter().map(|m| (m.to_string(), Kind::Operator, ": ")), prefix, out);
        return;
    }
    // inside { … }: field names of the collection in this statement
    if line.contains('{') || line.contains('(') {
        let coll = line.split("db.").nth(1).and_then(|r| r.split('.').next()).map(|s| s.to_string());
        let coll = match coll {
            Some(c) if c.starts_with("getCollection(") => c.trim_start_matches("getCollection(").trim_matches(['"', '\'', ')']).to_string(),
            Some(c) => c,
            None => String::new(),
        };
        if let Some(fields) = names.mongo_fields.get(&coll) {
            matches(fields.iter().map(|f| (f.clone(), Kind::Field, ": ")), prefix, out);
        }
        matches(MONGO_OPERATORS.iter().map(|m| (m.to_string(), Kind::Operator, ": ")), prefix, out);
        return;
    }
    matches(["db", "show", "use"].iter().map(|s| (s.to_string(), Kind::ShellWord, "")), prefix, out);
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !(is_ident(c) || c == '.')).filter(|w| !w.is_empty()).map(|w| w.to_string()).collect()
}

/// alias → table, from "FROM table alias" / "JOIN table AS alias".
fn alias_table(text: &str, alias: &str, names: &Names) -> Option<String> {
    let w = words(text);
    for i in 1..w.len() {
        if w[i].eq_ignore_ascii_case(alias) {
            let mut t = &w[i - 1];
            if t.eq_ignore_ascii_case("AS") && i >= 2 {
                t = &w[i - 2];
            }
            let bare = t.rsplit('.').next().unwrap_or(t);
            if names.columns.contains_key(&bare.to_lowercase()) {
                return Some(bare.to_lowercase());
            }
        }
    }
    None
}

fn suggest_sql(prefix: &str, prev: Option<char>, chars: &[char], start: usize, text: &str, names: &Names, out: &mut Vec<Suggestion>) {
    if prev == Some('.') {
        let mut s = start - 1;
        while s > 0 && is_ident(chars[s - 1]) {
            s -= 1;
        }
        let owner: String = chars[s..start - 1].iter().collect();
        let table = if names.columns.contains_key(&owner.to_lowercase()) { Some(owner.to_lowercase()) } else { alias_table(text, &owner, names) };
        if let Some(t) = table {
            matches(names.columns[&t].iter().map(|c| (c.clone(), Kind::Column, "")), prefix, out);
        } else if names.schemas.iter().any(|x| x.eq_ignore_ascii_case(&owner)) {
            matches(names.tables.iter().map(|t| (t.clone(), Kind::Table, "")), prefix, out);
        }
        return;
    }
    let before: String = chars[..start].iter().collect();
    let last_kw = words(&before).last().map(|w| w.to_uppercase()).unwrap_or_default();
    let upper = prefix.chars().all(|c| !c.is_lowercase());
    let kw = |k: &str| if upper { k.to_string() } else { k.to_lowercase() };
    if ["FROM", "JOIN", "INTO", "UPDATE", "TABLE", "DESCRIBE"].contains(&last_kw.as_str()) {
        matches(names.tables.iter().map(|t| (t.clone(), Kind::Table, "")), prefix, out);
        matches(names.schemas.iter().map(|t| (t.clone(), Kind::Schema, ".")), prefix, out);
        return;
    }
    // columns of the tables named in this script come first
    let mentioned: Vec<String> = words(text).into_iter().map(|w| w.rsplit('.').next().unwrap_or("").to_lowercase()).filter(|w| names.columns.contains_key(w)).collect();
    for t in &mentioned {
        matches(names.columns[t].iter().map(|c| (c.clone(), Kind::Column, "")), prefix, out);
    }
    matches(SQL_KEYWORDS.iter().map(|k| (kw(k), Kind::Keyword, " ")), prefix, out);
    matches(names.tables.iter().map(|t| (t.clone(), Kind::Table, "")), prefix, out);
}

/// Inserts a suggestion, returning the new text and the cursor position after it.
pub fn apply(text: &str, start: usize, cursor: usize, s: &Suggestion) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    let mut out: String = chars[..start.min(cursor)].iter().collect();
    out.push_str(&s.text);
    // don't double a suffix that is already there
    let rest: String = chars[cursor..].iter().collect();
    let suffix = if !s.suffix.is_empty() && rest.starts_with(s.suffix.trim()) && !s.suffix.trim().is_empty() { "" } else { s.suffix };
    out.push_str(suffix);
    let pos = out.chars().count();
    out.push_str(&rest);
    (out, pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn names() -> Names {
        let mut n = Names::default();
        n.tables = vec!["albums".into(), "artists".into()];
        n.columns.insert("albums".into(), vec!["album_id".into(), "title".into(), "artist_id".into()]);
        n.columns.insert("artists".into(), vec!["artist_id".into(), "name".into()]);
        n.mongo_dbs.insert("shop".into(), vec!["orders".into(), "users".into()]);
        n.mongo_fields.insert("users".into(), vec!["name".into(), "email".into()]);
        n
    }
    #[test]
    fn sql() {
        let n = names();
        let t = "SELECT * FROM al";
        let (s, v) = suggest(t, t.len(), false, &n, "", false).unwrap();
        assert_eq!(s, 14);
        assert_eq!(v[0].text, "albums");
        let t = "SELECT a. FROM albums a";
        let (_, v) = suggest(t, 9, false, &n, "", false).unwrap();
        assert!(v.iter().any(|x| x.text == "title"));
        let t = "sel";
        let (_, v) = suggest(t, 3, false, &n, "", false).unwrap();
        assert_eq!(v[0].text, "select");
    }
    #[test]
    fn mongo() {
        let n = names();
        let t = "use shop\ndb.";
        let (_, v) = suggest(t, t.len(), true, &n, "test", false).unwrap();
        assert!(v.iter().any(|x| x.text == "orders"));
        let t = "use shop\ndb.users.fi";
        let (_, v) = suggest(t, t.len(), true, &n, "test", false).unwrap();
        assert_eq!(v[0].text, "find");
        let t = "use shop\ndb.users.find({ em";
        let (_, v) = suggest(t, t.len(), true, &n, "test", false).unwrap();
        assert_eq!(v[0].text, "email");
        let t = "db.users.find({ age: { $g";
        let (_, v) = suggest(t, t.len(), true, &n, "shop", false).unwrap();
        assert!(v.iter().any(|x| x.text == "$gt"));
        let (txt, pos) = apply("db.users.fi", 9, 11, &Suggestion::new("find".into(), Kind::Method, "("));
        assert_eq!(txt, "db.users.find(");
        assert_eq!(pos, 14);
    }
}
