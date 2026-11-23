use crate::theme::Palette;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId};

const SQL_KEYWORDS: &[&str] = &[
    "SELECT", "FROM", "WHERE", "AND", "OR", "NOT", "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE", "CREATE",
    "TABLE", "VIEW", "INDEX", "DROP", "ALTER", "ADD", "COLUMN", "PRIMARY", "KEY", "FOREIGN", "REFERENCES", "JOIN",
    "LEFT", "RIGHT", "INNER", "OUTER", "FULL", "CROSS", "ON", "AS", "GROUP", "BY", "ORDER", "HAVING", "LIMIT", "OFFSET",
    "TOP", "DISTINCT", "UNION", "ALL", "CASE", "WHEN", "THEN", "ELSE", "END", "NULL", "IS", "IN", "LIKE", "BETWEEN",
    "EXISTS", "ASC", "DESC", "WITH", "BEGIN", "COMMIT", "ROLLBACK", "TRANSACTION", "DEFAULT", "UNIQUE", "CHECK",
    "CONSTRAINT", "TRIGGER", "PROCEDURE", "FUNCTION", "RETURNS", "RETURN", "DECLARE", "IF", "SHOW", "USE", "DATABASE",
    "SCHEMA", "GRANT", "REVOKE", "TRUNCATE", "EXPLAIN", "ANALYZE", "INTEGER", "INT", "TEXT", "VARCHAR", "CHAR",
    "BOOLEAN", "REAL", "FLOAT", "DOUBLE", "DATE", "TIMESTAMP", "NUMERIC", "DECIMAL", "BIGINT", "SERIAL", "TRUE", "FALSE",
    "COUNT", "SUM", "AVG", "MIN", "MAX", "COALESCE", "CAST", "PRAGMA",
];

const MONGO_WORDS: &[&str] = &[
    "db", "show", "use", "dbs", "collections", "find", "findOne", "sort", "limit", "skip", "count", "countDocuments",
    "aggregate", "insertOne", "insertMany", "updateOne", "updateMany", "replaceOne", "deleteOne", "deleteMany", "distinct",
    "getCollection", "runCommand", "adminCommand", "createIndex", "getIndexes", "drop", "stats", "version", "true", "false",
    "null", "ObjectId", "ISODate", "NumberLong", "NumberInt", "NumberDecimal", "estimatedDocumentCount", "projection",
];

pub fn highlight(text: &str, mongo: bool, p: &Palette, font: FontId) -> LayoutJob {
    let kw = if p.dark { Color32::from_rgb(167, 139, 250) } else { Color32::from_rgb(109, 40, 217) };
    let string = if p.dark { Color32::from_rgb(134, 239, 172) } else { Color32::from_rgb(21, 128, 61) };
    let number = if p.dark { Color32::from_rgb(147, 197, 253) } else { Color32::from_rgb(29, 78, 216) };
    let comment = p.weak;
    let op = if p.dark { Color32::from_rgb(251, 191, 36) } else { Color32::from_rgb(180, 83, 9) };
    let mut job = LayoutJob::default();
    let fmt = |c: Color32| TextFormat { font_id: font.clone(), color: c, ..Default::default() };
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let n = chars.len();
    let push = |job: &mut LayoutJob, s: &[char], c: Color32| {
        let st: String = s.iter().collect();
        job.append(&st, 0.0, fmt(c));
    };
    while i < n {
        let c = chars[i];
        let start = i;
        if (!mongo && c == '-' && i + 1 < n && chars[i + 1] == '-') || (mongo && c == '/' && i + 1 < n && chars[i + 1] == '/') {
            while i < n && chars[i] != '\n' {
                i += 1;
            }
            push(&mut job, &chars[start..i], comment);
        } else if c == '/' && i + 1 < n && chars[i + 1] == '*' {
            i += 2;
            while i < n && !(chars[i] == '*' && i + 1 < n && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(n);
            push(&mut job, &chars[start..i], comment);
        } else if c == '\'' || c == '"' || c == '`' {
            i += 1;
            while i < n && chars[i] != c {
                if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(n);
            push(&mut job, &chars[start..i], if c == '`' { p.text } else { string });
        } else if c.is_ascii_digit() {
            while i < n && (chars[i].is_ascii_alphanumeric() || chars[i] == '.') {
                i += 1;
            }
            push(&mut job, &chars[start..i], number);
        } else if c.is_alphabetic() || c == '_' || c == '$' {
            while i < n && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let color = if mongo {
                if word.starts_with('$') {
                    op
                } else if MONGO_WORDS.contains(&word.as_str()) {
                    kw
                } else {
                    p.text
                }
            } else if SQL_KEYWORDS.contains(&word.to_ascii_uppercase().as_str()) {
                kw
            } else {
                p.text
            };
            push(&mut job, &chars[start..i], color);
        } else {
            i += 1;
            push(&mut job, &chars[start..i], p.text);
        }
    }
    job
}
