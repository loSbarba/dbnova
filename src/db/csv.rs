//! A folder of CSV files (or one file), loaded into an in-memory SQLite database so every file is
//! a table you can query with SQL. Read-only: the files are never changed.

use super::sqlite::SqliteSession;
use super::*;
use rusqlite::Connection;
use std::path::Path;

pub struct CsvSession {
    inner: SqliteSession,
    files: usize,
}

/// Splits CSV text into records (quotes, doubled quotes and line breaks inside quotes).
pub fn parse_csv(text: &str, delim: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' && field.is_empty() {
            quoted = true;
        } else if c == delim {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            if !(row.len() == 1 && row[0].is_empty()) {
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
        } else {
            field.push(c);
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

pub fn guess_delimiter(first_line: &str) -> char {
    [',', ';', '\t', '|'].into_iter().max_by_key(|d| first_line.matches(*d).count()).unwrap_or(',')
}

fn table_name(path: &Path) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "dati".into()); // i18n:ok (a table name)
    let clean: String = stem.chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect();
    if clean.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true) { format!("t_{clean}") } else { clean }
}

fn load(conn: &Connection, path: &Path) -> DbResult<()> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    let delim = guess_delimiter(text.lines().next().unwrap_or(""));
    let rows = parse_csv(text, delim);
    let Some(header) = rows.first() else { return Ok(()) };
    let mut cols: Vec<String> = Vec::new();
    for (i, h) in header.iter().enumerate() {
        let mut name = if h.trim().is_empty() { format!("col{}", i + 1) } else { h.trim().to_string() };
        while cols.contains(&name) {
            name.push('_');
        }
        cols.push(name);
    }
    let t = quote_ident(DriverKind::Sqlite, &table_name(path));
    let col_sql = cols.iter().map(|c| quote_ident(DriverKind::Sqlite, c)).collect::<Vec<_>>().join(", ");
    conn.execute(&format!("CREATE TABLE {t} ({col_sql})"), []).map_err(|e| e.to_string())?;
    let marks = vec!["?"; cols.len()].join(", ");
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    {
        let mut stmt = tx.prepare(&format!("INSERT INTO {t} VALUES ({marks})")).map_err(|e| e.to_string())?;
        for r in rows.iter().skip(1) {
            let vals: Vec<rusqlite::types::Value> = (0..cols.len())
                .map(|i| {
                    let s = r.get(i).map(|s| s.as_str()).unwrap_or("");
                    if s.is_empty() {
                        rusqlite::types::Value::Null
                    } else if let Ok(n) = s.parse::<i64>() {
                        rusqlite::types::Value::Integer(n)
                    } else if let Ok(f) = s.parse::<f64>() {
                        rusqlite::types::Value::Real(f)
                    } else {
                        rusqlite::types::Value::Text(s.to_string())
                    }
                })
                .collect();
            stmt.execute(rusqlite::params_from_iter(vals)).map_err(|e| e.to_string())?;
        }
    }
    tx.commit().map_err(|e| e.to_string())
}

impl CsvSession {
    pub fn open(cfg: &ConnectionConfig) -> DbResult<Self> {
        let p = Path::new(cfg.file_path.trim());
        if cfg.file_path.trim().is_empty() || !p.exists() {
            return Err(t!("Indica una cartella con file CSV (o un file .csv).").into());
        }
        let files: Vec<std::path::PathBuf> = if p.is_dir() {
            let mut v: Vec<_> = std::fs::read_dir(p)
                .map_err(|e| e.to_string())?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|f| f.extension().map(|x| x.eq_ignore_ascii_case("csv") || x.eq_ignore_ascii_case("tsv")).unwrap_or(false))
                .collect();
            v.sort();
            v
        } else {
            vec![p.to_path_buf()]
        };
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        for f in &files {
            load(&conn, f)?;
        }
        Ok(Self { inner: SqliteSession::from_conn(conn), files: files.len() })
    }
}

impl Session for CsvSession {
    fn canceller(&mut self) -> Option<Canceller> {
        self.inner.canceller()
    }

    fn version(&mut self) -> String {
        if self.files == 1 {
            return tf!("1 file CSV (motore SQLite {versione})", versione = rusqlite::version());
        }
        tf!("{n} file CSV (motore SQLite {versione})", n = self.files, versione = rusqlite::version())
    }
    fn kind(&self) -> DriverKind {
        DriverKind::Csv
    }
    fn children(&mut self, path: &[Seg]) -> DbResult<Vec<NodeInfo>> {
        match path {
            [] => Ok(vec![NodeInfo::folder("tables", || tc!("più di uno", "File"))]),
            _ => self.inner.children(path),
        }
    }
    fn execute(&mut self, text: &str, max_rows: usize) -> DbResult<Vec<ResultSet>> {
        self.inner.execute(text, max_rows)
    }
    fn open_object(&mut self, path: &[Seg], filter: &str, max_rows: usize) -> DbResult<ResultSet> {
        self.inner.open_object(path, filter, max_rows)
    }
    fn describe(&mut self, path: &[Seg]) -> DbResult<Vec<(String, String)>> {
        self.inner.describe(path)
    }
    fn table_meta(&mut self, path: &[Seg]) -> DbResult<TableMeta> {
        let mut m = self.inner.table_meta(path)?;
        m.kind = "VIEW".into(); // read-only in the grid
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_quotes() {
        let r = parse_csv("a;b\n\"x;1\";\"he said \"\"hi\"\"\"\n3;\n", ';');
        assert_eq!(r, vec![vec!["a", "b"], vec!["x;1", "he said \"hi\""], vec!["3", ""]]);
    }
}
