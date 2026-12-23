//! Import of a file (CSV, JSON array, JSON Lines / mongoexport) into a table or collection —
//! the other half of `export.rs`.

use super::*;
use serde_json::Value;
use std::path::Path;

/// Files bigger than this are refused (they are read whole).
pub const IMPORT_MAX_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ImportFormat {
    Csv,
    Json,
    JsonLines,
}

impl ImportFormat {
    pub fn from_path(p: &Path) -> Option<ImportFormat> {
        match p.extension()?.to_string_lossy().to_lowercase().as_str() {
            "csv" | "tsv" | "txt" => Some(ImportFormat::Csv),
            "json" => Some(ImportFormat::Json),
            "jsonl" | "ndjson" => Some(ImportFormat::JsonLines),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ImportFormat::Csv => "CSV",
            ImportFormat::Json => tn!("JSON (array di oggetti)"),
            ImportFormat::JsonLines => tn!("JSON, un oggetto per riga (mongoexport)"),
        }
    }
}

/// What a file holds: column names and rows (text), and for JSON files each record as JSON
/// text too, so MongoDB gets the real documents (types, nested objects, extended JSON).
#[derive(Clone, Debug, Default)]
pub struct ImportData {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
    pub docs: Option<Vec<String>>,
}

fn cell(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Object(m) if m.len() == 1 && m.keys().all(|k| k.starts_with('$')) => {
            // extended JSON ({"$oid": …}, {"$date": …}): its plain value
            m.values().next().map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string()))
        }
        other => Some(other.to_string()),
    }
}

fn from_records(records: Vec<Value>) -> Result<ImportData, String> {
    let mut columns: Vec<String> = Vec::new();
    for r in &records {
        let Value::Object(m) = r else { return Err(t!("Il file JSON deve contenere oggetti { campo: valore }").into()) };
        for k in m.keys() {
            if !columns.contains(k) {
                columns.push(k.clone());
            }
        }
    }
    let rows = records.iter().map(|r| columns.iter().map(|c| r.get(c).and_then(cell)).collect()).collect();
    let docs = records.iter().map(|r| r.to_string()).collect();
    Ok(ImportData { columns, rows, docs: Some(docs) })
}

/// Reads a file to import. `empty_is_null`: empty CSV cells become NULL.
pub fn read_text(text: &str, fmt: ImportFormat, empty_is_null: bool) -> Result<ImportData, String> {
    let text = text.trim_start_matches('\u{feff}');
    match fmt {
        ImportFormat::Csv => {
            let delim = super::csv::guess_delimiter(text.lines().next().unwrap_or(""));
            let mut rows = super::csv::parse_csv(text, delim).into_iter();
            let header = rows.next().ok_or(t!("Il file è vuoto"))?;
            let columns: Vec<String> = header.iter().map(|h| h.trim().to_string()).collect();
            if columns.iter().all(|c| c.is_empty()) {
                return Err(t!("La prima riga deve contenere i nomi delle colonne").into());
            }
            let rows = rows
                .filter(|r| !(r.len() == 1 && r[0].trim().is_empty()))
                .map(|r| {
                    (0..columns.len())
                        .map(|i| match r.get(i) {
                            Some(s) if s.is_empty() && empty_is_null => None,
                            Some(s) => Some(s.clone()),
                            None => None,
                        })
                        .collect()
                })
                .collect();
            Ok(ImportData { columns, rows, docs: None })
        }
        ImportFormat::Json => {
            let v: Value = serde_json::from_str(text).map_err(|e| tf!("JSON non valido: {errore}", errore = e))?;
            match v {
                Value::Array(a) => from_records(a),
                Value::Object(_) => from_records(vec![v]),
                _ => Err(t!("Il file JSON deve contenere un array di oggetti").into()),
            }
        }
        ImportFormat::JsonLines => {
            let mut records = Vec::new();
            for (n, line) in text.lines().enumerate() {
                if line.trim().is_empty() {
                    continue;
                }
                records.push(serde_json::from_str(line).map_err(|e| tf!("Riga {n}: JSON non valido: {errore}", n = n + 1, errore = e))?);
            }
            from_records(records)
        }
    }
}

pub fn read_file(path: &Path, fmt: ImportFormat, empty_is_null: bool) -> Result<ImportData, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?.len();
    if size > IMPORT_MAX_BYTES {
        return Err(tf!("Il file è troppo grande ({n} MB, massimo {massimo} MB)", n = size / 1_048_576, massimo = IMPORT_MAX_BYTES / 1_048_576));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().iter().map(|&b| b as char).collect());
    read_text(&text, fmt, empty_is_null)
}

/// SQL tables: the file's columns matched to the table's (case doesn't matter), inserted in
/// one transaction — all rows or none. Columns the table doesn't have are left out and named.
pub fn import_sql<S: Session + ?Sized>(s: &mut S, path: &[Seg], data: &ImportData) -> DbResult<String> {
    let meta = s.table_meta(path)?;
    if !meta.editable() {
        return Err(t!("Le viste non si possono riempire: scegli una tabella").into());
    }
    let mut map: Vec<(usize, String)> = Vec::new();
    let mut ignored = Vec::new();
    for (i, c) in data.columns.iter().enumerate() {
        match meta.columns.iter().find(|m| m.name.eq_ignore_ascii_case(c.trim())) {
            Some(m) => map.push((i, m.name.clone())),
            None => ignored.push(c.clone()),
        }
    }
    if map.is_empty() {
        return Err(tf!(
            "Nessuna colonna del file corrisponde alla tabella {tabella}.\nColonne del file: {colonne}\nColonne della tabella: {altre}",
            tabella = meta.name,
            colonne = data.columns.join(", "),
            altre = meta.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", "),
        ));
    }
    let inserts: Vec<Values> = data.rows.iter().map(|r| map.iter().map(|(i, name)| (name.clone(), r.get(*i).cloned().flatten())).collect()).collect();
    let n = inserts.len();
    let ch = Changes { inserts, ..Default::default() };
    s.apply(path, &ch)?;
    let (table, left_out) = (&meta.name, ignored.join(", "));
    Ok(match (n, ignored.is_empty()) {
        (1, true) => tf!("Importata 1 riga in {tabella}", tabella = table),
        (_, true) => tf!("Importate {n} righe in {tabella}", n = n, tabella = table),
        (1, false) => tf!("Importata 1 riga in {tabella} (colonne ignorate: {colonne})", tabella = table, colonne = left_out),
        (_, false) => tf!("Importate {n} righe in {tabella} (colonne ignorate: {colonne})", n = n, tabella = table, colonne = left_out),
    })
}

/// The type each column gets in a new table: whole numbers, decimal numbers or text, read from
/// every value of the file (values like "00123" stay text).
pub fn guess_types(kind: DriverKind, data: &ImportData) -> Vec<&'static str> {
    (0..data.columns.len())
        .map(|c| {
            let vals: Vec<&str> = data.rows.iter().filter_map(|r| r.get(c).and_then(|v| v.as_deref())).map(str::trim).filter(|s| !s.is_empty()).collect();
            let lead_zero = |s: &str| s.len() > 1 && s.starts_with('0') && !s.starts_with("0.");
            let int = !vals.is_empty() && vals.iter().all(|s| !lead_zero(s) && s.parse::<i64>().is_ok());
            let real = !vals.is_empty() && vals.iter().all(|s| !lead_zero(s) && s.parse::<f64>().map(|f| f.is_finite()).unwrap_or(false));
            match (kind, int, real) {
                (DriverKind::Sqlite, true, _) => "INTEGER",
                (DriverKind::Sqlite, _, true) => "REAL",
                (DriverKind::Sqlite, _, _) => "TEXT",
                (DriverKind::SqlServer, true, _) => "BIGINT",
                (DriverKind::SqlServer, _, true) => "FLOAT",
                (DriverKind::SqlServer, _, _) => "NVARCHAR(MAX)",
                (DriverKind::Postgres, _, true) if !int => "DOUBLE PRECISION",
                (DriverKind::MySql, _, true) if !int => "DOUBLE",
                (_, true, _) => "BIGINT",
                _ => "TEXT",
            }
        })
        .collect()
}

/// A new table made from the file: one column per file column (type guessed from the values),
/// created and filled in one transaction (on MySQL the CREATE TABLE itself can't be undone).
pub fn import_new_table<S: Session + ?Sized>(s: &mut S, path: &[Seg], data: &ImportData) -> DbResult<String> {
    let kind = s.kind();
    let q = s.qualified(path).ok_or(t!("Scegli dove creare la tabella (un database o uno schema)"))?;
    let name = path.last().map(|x| x.name.clone()).unwrap_or_default();
    let mut cols: Vec<String> = Vec::new();
    for (i, c) in data.columns.iter().enumerate() {
        let mut c = c.trim().to_string();
        if c.is_empty() {
            c = tf!("colonna_{n}", n = i + 1);
        }
        while cols.iter().any(|x| x.eq_ignore_ascii_case(&c)) {
            c.push('_');
        }
        cols.push(c);
    }
    let types = guess_types(kind, data);
    let defs = cols.iter().zip(&types).map(|(c, t)| format!("{} {t}", quote_ident(kind, c))).collect::<Vec<_>>().join(", ");
    let create = format!("CREATE TABLE {q} ({defs})");
    let inserts: Vec<Values> = data.rows.iter().map(|r| cols.iter().enumerate().map(|(i, c)| (c.clone(), r.get(i).cloned().flatten())).collect()).collect();
    let n = inserts.len();
    let ch = Changes { inserts, pre: vec![create], ..Default::default() };
    s.apply(path, &ch)?;
    Ok(tf!("Creata la tabella {nome} (colonne: {colonne}, righe: {righe})", nome = name, colonne = cols.len(), righe = n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_csv_json_and_json_lines() {
        let d = read_text("\u{feff}id;name;zip\n1;Ann;00123\n2;;\n", ImportFormat::Csv, true).unwrap();
        assert_eq!(d.columns, vec!["id", "name", "zip"]);
        assert_eq!(d.rows[0], vec![Some("1".into()), Some("Ann".into()), Some("00123".into())]);
        assert_eq!(d.rows[1], vec![Some("2".into()), None, None]);
        let d = read_text("id,name\n2,\n", ImportFormat::Csv, false).unwrap();
        assert_eq!(d.rows[0][1], Some(String::new()));
        let d = read_text(r#"[{"a":1,"b":{"c":2}},{"a":null,"d":"x","_id":{"$oid":"5f1d7f3e2b8c9a0012345678"}}]"#, ImportFormat::Json, true).unwrap();
        assert_eq!(d.columns, vec!["a", "b", "d", "_id"]);
        assert_eq!(d.rows[0], vec![Some("1".into()), Some("{\"c\":2}".into()), None, None]);
        assert_eq!(d.rows[1][3].as_deref(), Some("5f1d7f3e2b8c9a0012345678"));
        assert_eq!(d.docs.as_ref().unwrap().len(), 2);
        let d = read_text("{\"a\":1}\n\n{\"a\":2}\n", ImportFormat::JsonLines, true).unwrap();
        assert_eq!(d.rows.len(), 2);
        assert!(read_text("{\"a\":1}\nnope\n", ImportFormat::JsonLines, true).unwrap_err().contains("Riga 2"));
    }

    #[test]
    fn imports_into_a_table_all_or_nothing() {
        let db = std::env::temp_dir().join(format!("dbnova-import-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&db);
        let cfg = ConnectionConfig { file_path: db.to_string_lossy().to_string(), ..Default::default() };
        let mut s = super::super::sqlite::SqliteSession::open(&cfg).unwrap();
        s.execute("CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT NOT NULL)", 10).unwrap();
        let path = [Seg::new(NodeKind::Folder, "tables"), Seg::new(NodeKind::Table, "t")];
        let d = read_text("ID,Name,extra\n1,a,x\n2,b,y\n", ImportFormat::Csv, true).unwrap();
        let msg = import_sql(&mut s, &path, &d).unwrap();
        assert!(msg.contains("2 righe") && msg.contains("extra"), "{msg}");
        let one = read_text("id,name\n9,z\n", ImportFormat::Csv, true).unwrap();
        assert_eq!(import_sql(&mut s, &path, &one).unwrap(), "Importata 1 riga in t");
        s.execute("DELETE FROM t WHERE id = 9", 10).unwrap();
        // a bad row (NULL name) stops the whole import: nothing more is written
        let d = read_text("id,name\n3,c\n4,\n", ImportFormat::Csv, true).unwrap();
        assert!(import_sql(&mut s, &path, &d).is_err());
        assert_eq!(s.open_object(&path, "", 10).unwrap().rows.len(), 2);
        // a new table from a file: types guessed, created and filled together
        let d = read_text("code,price,name,\n007,1.5,a,\n12,2,b,x\n", ImportFormat::Csv, true).unwrap();
        assert_eq!(guess_types(DriverKind::Postgres, &d), vec!["TEXT", "DOUBLE PRECISION", "TEXT", "TEXT"]);
        let np = [Seg::new(NodeKind::Folder, "tables"), Seg::new(NodeKind::Table, "nuova")];
        let msg = import_new_table(&mut s, &np, &d).unwrap();
        assert!(msg.contains("(colonne: 4, righe: 2)"), "{msg}");
        let rs = s.open_object(&np, "", 10).unwrap();
        assert_eq!(rs.columns, vec!["code", "price", "name", "colonna_4"]);
        assert_eq!(rs.rows[0][0].as_deref(), Some("007"));
        // a table that already exists is refused (nothing is overwritten)
        let bad = read_text("a\n1\n", ImportFormat::Csv, true).unwrap();
        assert!(import_new_table(&mut s, &np, &bad).is_err());
        drop(s);
        let _ = std::fs::remove_file(&db);
    }
}
