//! Export of a whole table / collection, or of every table of a database, to files.

use super::*;
use serde_json::Value;
use std::path::Path;

/// Upper bound of rows read for one export.
const EXPORT_MAX: usize = 5_000_000;

pub fn json_value(v: &Option<String>) -> Value {
    match v {
        None => Value::Null,
        Some(s) => {
            let leading_zero = s.len() > 1 && s.starts_with('0') && !s.starts_with("0.");
            if !leading_zero {
                if let Ok(i) = s.parse::<i64>() {
                    return Value::from(i);
                }
                if let Ok(f) = s.parse::<f64>() {
                    if f.is_finite() && !s.contains(['e', 'E']) {
                        return Value::from(f);
                    }
                }
            }
            Value::String(s.clone())
        }
    }
}

pub fn rows_as_json(rs: &ResultSet) -> Vec<Value> {
    if let Some(docs) = &rs.documents {
        return docs.iter().map(|d| serde_json::from_str(d).unwrap_or(Value::String(d.clone()))).collect();
    }
    rs.rows
        .iter()
        .map(|r| {
            let mut m = serde_json::Map::new();
            for (c, v) in rs.columns.iter().zip(r) {
                m.insert(c.clone(), json_value(v));
            }
            Value::Object(m)
        })
        .collect()
}

pub fn sql_inserts(kind: DriverKind, table: &str, rs: &ResultSet) -> String {
    let k = if kind == DriverKind::MongoDb || kind == DriverKind::Csv { DriverKind::Sqlite } else { kind };
    let cols = rs.columns.iter().map(|c| quote_ident(k, c)).collect::<Vec<_>>().join(", ");
    let mut out = String::new();
    for r in &rs.rows {
        let vals = r
            .iter()
            .map(|v| match v {
                Some(s) if s.parse::<f64>().is_ok() && !(s.len() > 1 && s.starts_with('0') && !s.starts_with("0.")) => s.clone(),
                other => sql_literal(k, other),
            })
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("INSERT INTO {} ({cols}) VALUES ({vals});\n", quote_ident(k, table)));
    }
    out
}

fn write_object(s: &mut dyn Session, kind: DriverKind, path: &[Seg], fmt: ExportFormat, dest: &Path) -> DbResult<usize> {
    let rs = s.open_object(path, "", EXPORT_MAX)?;
    let name = path.last().map(|x| x.name.clone()).unwrap_or_default();
    let text = match fmt {
        ExportFormat::Csv => crate::grid::to_csv(&rs),
        ExportFormat::Json => serde_json::to_string_pretty(&Value::Array(rows_as_json(&rs))).map_err(|e| e.to_string())?,
        ExportFormat::JsonLines => {
            let mut t = rows_as_json(&rs).iter().map(|v| v.to_string()).collect::<Vec<_>>().join("\n");
            t.push('\n');
            t
        }
        ExportFormat::SqlInserts => sql_inserts(kind, &name, &rs),
    };
    std::fs::write(dest, text).map_err(|e| format!("{}: {e}", dest.display()))?;
    Ok(rs.rows.len())
}

pub fn export_one(s: &mut dyn Session, kind: DriverKind, path: &[Seg], fmt: ExportFormat, dest: &Path) -> DbResult<String> {
    let n = write_object(s, kind, path, fmt, dest)?;
    Ok(if n == 1 { tf!("Esportata 1 riga in {file}", file = dest.display()) } else { tf!("Esportate {n} righe in {file}", n = n, file = dest.display()) })
}

/// The tables (or collections) under a database / schema / connection node.
pub fn object_paths(s: &mut dyn Session, kind: DriverKind, path: &[Seg]) -> DbResult<Vec<Vec<Seg>>> {
    let mut out = Vec::new();
    match kind {
        DriverKind::MongoDb => {
            for c in s.children(path)? {
                if c.seg.kind == NodeKind::Collection {
                    let mut p = path.to_vec();
                    p.push(c.seg);
                    out.push(p);
                }
            }
        }
        DriverKind::Sqlite | DriverKind::Csv => {
            let f = Seg::new(NodeKind::Folder, "tables");
            for t in s.children(std::slice::from_ref(&f))? {
                out.push(vec![f.clone(), t.seg]);
            }
        }
        _ => {
            let mut base = path.to_vec();
            if base.last().map(|x| x.kind == NodeKind::Folder && x.name == "tables").unwrap_or(false) {
                base.pop();
            }
            // a database with schemas inside (PostgreSQL, SQL Server): every schema's tables
            let kids = s.children(&base)?;
            let mut containers: Vec<Vec<Seg>> = kids
                .iter()
                .filter(|k| k.seg.kind == NodeKind::Schema)
                .map(|k| {
                    let mut p = base.clone();
                    p.push(k.seg.clone());
                    p
                })
                .collect();
            if containers.is_empty() {
                containers.push(base.clone());
            }
            for c in containers {
                let mut fp = c.clone();
                fp.push(Seg::new(NodeKind::Folder, "tables"));
                for t in s.children(&fp).unwrap_or_default() {
                    let mut p = fp.clone();
                    p.push(t.seg);
                    out.push(p);
                }
            }
        }
    }
    Ok(out)
}

/// A name from the server (database, schema, table) as a file or folder name: letters, digits,
/// `-`, `_` and `.` stay, anything else becomes `_`. A name of only dots ("." or "..": this
/// folder or the one above) becomes "_", and so do Windows' device names (CON, NUL, COM1…).
pub fn safe_file_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect();
    if s.chars().all(|c| c == '.') {
        return "_".into();
    }
    let base = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let device = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL") // i18n:ok, Windows' names
        || (base.len() == 4 && (base.starts_with("COM") || base.starts_with("LPT")) && base.as_bytes()[3].is_ascii_digit());
    if device { format!("_{s}") } else { s }
}

/// `dir/name`, checked to stay right inside `dir` (never above it, never deeper).
pub fn file_in(dir: &Path, name: &str) -> DbResult<std::path::PathBuf> {
    let p = dir.join(name);
    if p.parent() != Some(dir) || p.file_name().and_then(|f| f.to_str()) != Some(name) {
        return Err(tf!("Nome di file non valido: {nome}", nome = name));
    }
    Ok(p)
}

pub fn export_all(s: &mut dyn Session, kind: DriverKind, path: &[Seg], fmt: ExportFormat, dir: &Path) -> DbResult<String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let objects = object_paths(s, kind, path)?;
    let mut rows = 0;
    let mut errors = Vec::new();
    for p in &objects {
        let name = p.last().map(|x| x.name.clone()).unwrap_or_default();
        let file = match file_in(dir, &format!("{}.{}", safe_file_name(&name), fmt.ext())) {
            Ok(f) => f,
            Err(e) => {
                errors.push(format!("{name}: {e}"));
                continue;
            }
        };
        match write_object(s, kind, p, fmt, &file) {
            Ok(n) => rows += n,
            Err(e) => errors.push(format!("{name}: {e}")),
        }
    }
    let mut msg = tf!("Oggetti esportati: {n} (righe: {righe}) in {cartella}", n = objects.len() - errors.len(), righe = rows, cartella = dir.display());
    if !errors.is_empty() {
        msg.push('\n');
        msg.push_str(&tf!("Non esportati: {elenco}", elenco = errors.join("; ")));
    }
    Ok(msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_every_table_to_files() {
        let dir = std::env::temp_dir().join(format!("dbnova-export-{}", std::process::id()));
        let db = dir.with_extension("sqlite");
        let _ = std::fs::remove_file(&db);
        let cfg = ConnectionConfig { file_path: db.to_string_lossy().to_string(), ..Default::default() };
        let mut s = super::super::sqlite::SqliteSession::open(&cfg).unwrap();
        s.execute("CREATE TABLE a (id INTEGER PRIMARY KEY, v TEXT); INSERT INTO a VALUES (1,'x'),(2,'y'); CREATE TABLE b (n REAL); INSERT INTO b VALUES (1.5)", 10).unwrap();
        let msg = export_all(&mut s, DriverKind::Sqlite, &[], ExportFormat::Json, &dir).unwrap();
        assert!(msg.contains("esportati: 2 (righe: 3)"), "{msg}");
        let a: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("a.json")).unwrap()).unwrap();
        assert_eq!(a[1]["v"], "y");
        let one = dir.join("only.csv");
        export_one(&mut s, DriverKind::Sqlite, &[Seg::new(NodeKind::Folder, "tables"), Seg::new(NodeKind::Table, "a")], ExportFormat::Csv, &one).unwrap();
        assert_eq!(std::fs::read_to_string(&one).unwrap(), "id,v\n1,x\n2,y\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// Names from the server never lead outside the chosen folder: "." and ".." (and names of
    /// only dots) become "_", separators become "_", Windows device names get a "_" in front.
    #[test]
    fn server_names_stay_inside_the_folder() {
        for (name, want) in [(".", "_"), ("..", "_"), ("....", "_"), ("", "_"), ("a/../b", "a_.._b"), ("..\\x", ".._x"), ("con", "_con"), ("Com1.txt", "_Com1.txt"), ("vendite.2024", "vendite.2024"), ("prova", "prova")] {
            assert_eq!(safe_file_name(name), want, "{name:?}");
        }
        let dir = std::env::temp_dir().join(format!("dbnova-export-names-{}", std::process::id()));
        assert!(file_in(&dir, "..").is_err());
        assert!(file_in(&dir, "a/b").is_err());
        assert_eq!(file_in(&dir, "_.csv").unwrap(), dir.join("_.csv"));
        // a table named ".." is written as "_.csv" inside the folder, nothing next to it
        let db = dir.with_extension("sqlite");
        let _ = std::fs::remove_file(&db);
        let _ = std::fs::remove_dir_all(&dir);
        let cfg = ConnectionConfig { file_path: db.to_string_lossy().to_string(), ..Default::default() };
        let mut s = super::super::sqlite::SqliteSession::open(&cfg).unwrap();
        s.execute("CREATE TABLE \"..\" (v TEXT); INSERT INTO \"..\" VALUES ('x'); CREATE TABLE \"con\" (v TEXT)", 10).unwrap();
        let inner = dir.join("scelta");
        export_all(&mut s, DriverKind::Sqlite, &[], ExportFormat::Csv, &inner).unwrap();
        let mut files: Vec<String> = std::fs::read_dir(&inner).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        files.sort();
        assert_eq!(files, vec!["_.csv", "_con.csv"]);
        assert!(std::fs::read_dir(&dir).unwrap().all(|e| e.unwrap().file_name() == "scelta"), "nothing outside the chosen folder");
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_file(&db);
    }

    #[test]
    fn json_and_inserts() {
        let rs = ResultSet {
            columns: vec!["id".into(), "name".into(), "zip".into()],
            rows: vec![vec![Some("1".into()), Some("O'Neil".into()), Some("00123".into())], vec![Some("2".into()), None, None]],
            ..Default::default()
        };
        let j = rows_as_json(&rs);
        assert_eq!(j[0]["id"], 1);
        assert_eq!(j[0]["zip"], "00123");
        assert!(j[1]["name"].is_null());
        let s = sql_inserts(DriverKind::Postgres, "t", &rs);
        assert!(s.contains("VALUES (1, 'O''Neil', '00123');"));
        assert!(s.contains("VALUES (2, NULL, NULL);"));
    }
}
