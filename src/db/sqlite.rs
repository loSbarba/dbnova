use super::*;
use rusqlite::{Connection, OpenFlags, types::ValueRef};

pub struct SqliteSession {
    conn: Connection,
}

impl SqliteSession {
    pub fn open(cfg: &ConnectionConfig) -> DbResult<Self> {
        if cfg.file_path.trim().is_empty() {
            return Err(t!("Indica il file del database SQLite.").into());
        }
        let flags = if cfg.read_only {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        } else {
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
        };
        let conn = Connection::open_with_flags(&cfg.file_path, flags).map_err(|e| e.to_string())?;
        conn.busy_timeout(std::time::Duration::from_millis(cfg.connect_timeout_ms)).ok();
        Ok(Self { conn })
    }

    pub fn from_conn(conn: Connection) -> Self {
        Self { conn }
    }

    fn query_strings(&self, sql: &str) -> DbResult<Vec<Vec<String>>> {
        let mut stmt = self.conn.prepare(sql).map_err(|e| e.to_string())?;
        let n = stmt.column_count();
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        while let Some(r) = rows.next().map_err(|e| e.to_string())? {
            let mut v = Vec::with_capacity(n);
            for i in 0..n {
                v.push(value_to_string(r.get_ref(i).map_err(|e| e.to_string())?).unwrap_or_default());
            }
            out.push(v);
        }
        Ok(out)
    }

    /// Text rows of a query with ?1, ?2… parameters.
    fn query_p(&self, sql: &str, params: &[&str]) -> DbResult<Vec<Vec<String>>> {
        let mut stmt = self.conn.prepare(sql).map_err(|e| e.to_string())?;
        let n = stmt.column_count();
        let mut rows = stmt.query(rusqlite::params_from_iter(params.iter())).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        while let Some(r) = rows.next().map_err(|e| e.to_string())? {
            let mut v = Vec::with_capacity(n);
            for i in 0..n {
                v.push(value_to_string(r.get_ref(i).map_err(|e| e.to_string())?).unwrap_or_default());
            }
            out.push(v);
        }
        Ok(out)
    }

    fn run_one(&self, sql: &str, max_rows: usize) -> DbResult<ResultSet> {
        let t = Instant::now();
        let mut stmt = self.conn.prepare(sql).map_err(|e| e.to_string())?;
        let n = stmt.column_count();
        let title = short_title(sql);
        if n == 0 {
            let affected = stmt.execute([]).map_err(|e| e.to_string())? as u64;
            return Ok(ResultSet {
                title,
                affected: Some(affected),
                message: Some(tf!("Righe modificate: {n}", n = affected)),
                elapsed_ms: t.elapsed().as_millis(),
                ..Default::default()
            });
        }
        let columns: Vec<String> = stmt.column_names().map(|s| s.to_string()).collect();
        let mut rows_out = Vec::new();
        let mut truncated = false;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        while let Some(r) = rows.next().map_err(|e| e.to_string())? {
            if rows_out.len() >= max_rows {
                truncated = true;
                break;
            }
            let mut v = Vec::with_capacity(n);
            for i in 0..n {
                v.push(value_to_string(r.get_ref(i).map_err(|e| e.to_string())?));
            }
            rows_out.push(v);
        }
        Ok(ResultSet { title, columns, rows: rows_out, truncated, elapsed_ms: t.elapsed().as_millis(), ..Default::default() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(name: &str) -> SqliteSession {
        let path = std::env::temp_dir().join(format!("dbnova-test-{}-{name}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let cfg = ConnectionConfig { file_path: path.to_string_lossy().to_string(), ..Default::default() };
        let mut s = SqliteSession::open(&cfg).unwrap();
        s.execute("CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT NOT NULL, n REAL); INSERT INTO t VALUES (1,'a',1.5),(2,'b',NULL),(3,'c',3)", 10).unwrap();
        s
    }

    fn rows(s: &mut SqliteSession) -> Vec<Vec<Option<String>>> {
        s.execute("SELECT * FROM t ORDER BY id", 100).unwrap().remove(0).rows
    }

    #[test]
    fn saves_grid_edits() {
        let mut s = session("ok");
        let path = vec![Seg::new(NodeKind::Folder, "tables"), Seg::new(NodeKind::Table, "t")];
        let meta = s.table_meta(&path).unwrap();
        assert!(meta.columns[0].pk && meta.columns[0].auto_inc);
        let ch = Changes {
            updates: vec![(vec![("id".into(), Some("1".into()))], vec![("name".into(), Some("A'x".into())), ("n".into(), None)])],
            inserts: vec![vec![("name".into(), Some("new".into()))]],
            deletes: vec![vec![("id".into(), Some("2".into()))]],
            ..Default::default()
        };
        s.apply(&path, &ch).unwrap();
        let r = rows(&mut s);
        assert_eq!(r.len(), 3);
        assert_eq!(r[0][1].as_deref(), Some("A'x"));
        assert_eq!(r[0][2], None);
        assert_eq!(r[2][1].as_deref(), Some("new"));
    }

    #[test]
    fn failed_save_changes_nothing() {
        let mut s = session("fail");
        let path = vec![Seg::new(NodeKind::Folder, "tables"), Seg::new(NodeKind::Table, "t")];
        let ch = Changes {
            updates: vec![(vec![("id".into(), Some("1".into()))], vec![("name".into(), Some("changed".into()))])],
            // NOT NULL violation: the whole save must be rolled back
            inserts: vec![vec![("n".into(), Some("5".into()))]],
            deletes: vec![],
            ..Default::default()
        };
        assert!(s.apply(&path, &ch).is_err());
        assert_eq!(rows(&mut s)[0][1].as_deref(), Some("a"));
    }

    fn all(s: &mut SqliteSession, sql: &str) -> Vec<Vec<Option<String>>> {
        s.execute(sql, 1000).unwrap().remove(0).rows
    }

    /// A table rebuilt by SQLite (type change, dropped column, column made NOT NULL with a
    /// default, new column, columns moved): every row, the child table's foreign keys, the
    /// indexes, the triggers and the views that use it stay as they were.
    #[test]
    fn sqlite_rebuild_keeps_the_data() {
        let path_f = std::env::temp_dir().join(format!("dbnova-test-{}-rebuild.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path_f);
        let cfg = ConnectionConfig { file_path: path_f.to_string_lossy().to_string(), ..Default::default() };
        let mut s = SqliteSession::open(&cfg).unwrap();
        let t = "clienti \"vip\" 'x' [1] `y`";
        let qt = quote_ident(DriverKind::Sqlite, t);
        s.execute(
            &format!(
                "PRAGMA foreign_keys = ON;
                 CREATE TABLE {qt} (id INTEGER PRIMARY KEY AUTOINCREMENT, nome TEXT NOT NULL, citta TEXT, punti TEXT, vecchia TEXT);
                 CREATE INDEX idx_nome ON {qt} (nome);
                 CREATE TABLE ordini (n INTEGER PRIMARY KEY, cliente INTEGER REFERENCES {qt}(id) ON DELETE CASCADE);
                 CREATE TABLE registro (cosa TEXT);
                 CREATE VIEW elenco AS SELECT nome FROM {qt};
                 INSERT INTO {qt} (nome, citta, punti, vecchia) VALUES ('Anna', 'Roma', '10', 'a'), ('Bruno', NULL, '7', 'b'), ('Carla ''C''', 'Milano', NULL, 'c');
                 INSERT INTO ordini VALUES (1, 1), (2, 1), (3, 3);
                 DELETE FROM registro"
            ),
            10,
        )
        .unwrap();
        // a trigger has ";" inside: one statement on its own
        s.exec_affected(&format!("CREATE TRIGGER nuovo_cliente AFTER INSERT ON {qt} BEGIN INSERT INTO registro VALUES (NEW.nome); END")).unwrap();
        let path = vec![Seg::new(NodeKind::Folder, "tables"), Seg::new(NodeKind::Table, t)];
        let old = s.table_def(&path).unwrap();
        assert!(old.columns[0].pk && old.columns[0].auto_inc);
        assert_eq!(old.indexes.len(), 1);
        assert_eq!(old.triggers.len(), 1);
        let mut new = old.clone();
        // punti TEXT → INTEGER, "vecchia" dropped, città NOT NULL with a default, a new column, città moved first after id
        new.columns.retain(|c| c.name != "vecchia");
        new.columns.iter_mut().find(|c| c.name == "punti").unwrap().data_type = "INTEGER".into();
        let citta = new.columns.iter_mut().find(|c| c.name == "citta").unwrap();
        citta.not_null = true;
        citta.default = "'n/d'".into();
        let citta = new.columns.remove(2);
        new.columns.insert(1, citta);
        new.columns.push(ddl::ColumnDef { name: "attivo".into(), data_type: "INTEGER".into(), not_null: true, default: "1".into(), ..Default::default() });
        let d = s.dialect();
        let plan = ddl::alter_table(&d, &old, &new);
        assert!(plan.errors.is_empty(), "{:?}", plan.errors);
        assert!(plan.rebuild && plan.transactional);
        assert!(plan.warnings.iter().any(|w| w.contains("vecchia")));
        s.run_ddl(&path, &plan).unwrap();

        // the rows, in the new order of columns
        let r = all(&mut s, &format!("SELECT id, citta, nome, punti, attivo, typeof(punti) FROM {qt} ORDER BY id"));
        let r: Vec<Vec<String>> = r.into_iter().map(|row| row.into_iter().map(|c| c.unwrap_or_else(|| "NULL".into())).collect()).collect();
        assert_eq!(
            r,
            vec![
                vec!["1", "Roma", "Anna", "10", "1", "integer"],
                vec!["2", "n/d", "Bruno", "7", "1", "integer"],
                vec!["3", "Milano", "Carla 'C'", "NULL", "1", "null"],
            ]
        );
        let cols: Vec<String> = all(&mut s, &format!("SELECT name FROM pragma_table_info({})", ddl::text_lit(DriverKind::Sqlite, t))).into_iter().map(|r| r[0].clone().unwrap()).collect();
        assert_eq!(cols, vec!["id", "citta", "nome", "punti", "attivo"]);
        // the child table still points to it, and the cascade still works
        assert!(all(&mut s, "SELECT * FROM pragma_foreign_key_check").is_empty());
        assert_eq!(all(&mut s, "SELECT COUNT(*) FROM ordini")[0][0].as_deref(), Some("3"));
        assert_eq!(all(&mut s, "SELECT \"table\" FROM pragma_foreign_key_list('ordini')")[0][0].as_deref(), Some(t));
        s.execute(&format!("DELETE FROM {qt} WHERE id = 1"), 10).unwrap();
        assert_eq!(all(&mut s, "SELECT COUNT(*) FROM ordini")[0][0].as_deref(), Some("1"));
        // index, trigger, view and AUTOINCREMENT are back
        let after = s.table_def(&path).unwrap();
        assert_eq!(after.indexes.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["idx_nome"]);
        assert!(after.columns[0].auto_inc);
        s.execute(&format!("INSERT INTO {qt} (nome) VALUES ('Dario')"), 10).unwrap();
        assert_eq!(all(&mut s, "SELECT cosa FROM registro")[0][0].as_deref(), Some("Dario"));
        assert_eq!(all(&mut s, &format!("SELECT id, citta FROM {qt} WHERE nome = 'Dario'"))[0], vec![Some("4".into()), Some("n/d".into())]);
        assert_eq!(all(&mut s, "SELECT COUNT(*) FROM elenco")[0][0].as_deref(), Some("3"));
        // foreign keys are enforced as before the change
        assert_eq!(all(&mut s, "PRAGMA foreign_keys")[0][0].as_deref(), Some("1"));
        assert!(all(&mut s, &format!("SELECT name FROM sqlite_master WHERE name LIKE '_dbnova%'")).is_empty());
    }

    /// A rebuild that would leave rows pointing nowhere is undone completely.
    #[test]
    fn sqlite_rebuild_undone_when_keys_break() {
        let path_f = std::env::temp_dir().join(format!("dbnova-test-{}-rebuild-fk.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path_f);
        let cfg = ConnectionConfig { file_path: path_f.to_string_lossy().to_string(), ..Default::default() };
        let mut s = SqliteSession::open(&cfg).unwrap();
        s.execute(
            "CREATE TABLE p (id INTEGER PRIMARY KEY, nome TEXT);
             CREATE TABLE f (n INTEGER PRIMARY KEY, p_id INTEGER REFERENCES p(id));
             INSERT INTO p VALUES (1,'a'),(2,'b'); INSERT INTO f VALUES (1,1),(2,2)",
            10,
        )
        .unwrap();
        let path = vec![Seg::new(NodeKind::Folder, "tables"), Seg::new(NodeKind::Table, "p")];
        let old = s.table_def(&path).unwrap();
        let mut new = old.clone();
        // the referenced column is renamed away: the child rows would point to nothing
        new.columns[0].name = "codice".into();
        new.columns[1].data_type = "VARCHAR(10)".into();
        let plan = ddl::alter_table(&s.dialect(), &old, &new);
        assert!(plan.rebuild);
        let err = s.run_ddl(&path, &plan).unwrap_err();
        assert!(err.rolled_back, "{err:?}");
        assert_eq!(all(&mut s, "SELECT name FROM pragma_table_info('p')")[0][0].as_deref(), Some("id"));
        assert_eq!(all(&mut s, "SELECT COUNT(*) FROM p")[0][0].as_deref(), Some("2"));
    }
}

pub fn short_title(sql: &str) -> String {
    let one: String = sql.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 40 { one.chars().take(40).collect::<String>() + "…" } else { one }
}

fn value_to_string(v: ValueRef<'_>) -> Option<String> {
    match v {
        ValueRef::Null => None,
        ValueRef::Integer(i) => Some(i.to_string()),
        ValueRef::Real(f) => Some(f.to_string()),
        ValueRef::Text(t) => Some(String::from_utf8_lossy(t).to_string()),
        ValueRef::Blob(b) => Some(hex(b)),
    }
}

fn esc(s: &str) -> String {
    s.replace('\'', "''")
}

impl Session for SqliteSession {
    fn canceller(&mut self) -> Option<Canceller> {
        let h = std::sync::Arc::new(self.conn.get_interrupt_handle());
        Some(std::sync::Arc::new(move || {
            h.interrupt();
            Ok(())
        }))
    }

    fn version(&mut self) -> String {
        format!("SQLite {}", rusqlite::version())
    }

    fn kind(&self) -> DriverKind {
        DriverKind::Sqlite
    }

    fn qualified(&self, path: &[Seg]) -> Option<String> {
        path.last().filter(|s| s.kind == NodeKind::Table).map(|t| quote_ident(DriverKind::Sqlite, &t.name))
    }

    fn exec_affected(&mut self, sql: &str) -> DbResult<u64> {
        self.conn.execute(sql, []).map(|n| n as u64).map_err(|e| e.to_string())
    }

    fn exec_params(&mut self, sql: &str, params: &[Option<String>]) -> DbResult<u64> {
        self.conn.execute(sql, rusqlite::params_from_iter(params.iter())).map(|n| n as u64).map_err(|e| e.to_string())
    }

    fn dialect(&mut self) -> ddl::Dialect {
        let v = rusqlite::version_number() as u32;
        ddl::Dialect { kind: DriverKind::Sqlite, version: (v / 1_000_000, v / 1000 % 1000, v % 1000), mariadb: false }
    }

    fn table_def(&mut self, path: &[Seg]) -> DbResult<ddl::TableDef> {
        let t = path.last().ok_or(t!("nessun oggetto"))?;
        let name = t.name.clone();
        let p = [name.as_str()];
        let table_sql = self.query_p("SELECT COALESCE(sql,'') FROM sqlite_master WHERE type='table' AND name=?1", &p)?.first().map(|r| r[0].clone()).unwrap_or_default();
        let autoinc = table_sql.to_uppercase().contains("AUTOINCREMENT");
        let rows = self.query_p("SELECT name, type, \"notnull\", COALESCE(dflt_value,''), pk FROM pragma_table_info(?1) ORDER BY cid", &p)?;
        let pk_count = rows.iter().filter(|r| r[4] != "0").count();
        let mut columns = Vec::new();
        for r in &rows {
            let pk = r[4] != "0";
            columns.push(ddl::ColumnDef {
                name: r[0].clone(),
                orig: Some(r[0].clone()),
                data_type: r[1].clone(),
                not_null: r[2] == "1",
                default: r[3].clone(),
                pk,
                auto_inc: pk && pk_count == 1 && autoinc && r[1].eq_ignore_ascii_case("INTEGER"),
                comment: String::new(),
            });
        }
        let mut indexes = Vec::new();
        let mut unique_n = 0;
        for ix in self.query_p("SELECT name, \"unique\", origin FROM pragma_index_list(?1) ORDER BY seq", &p)? {
            if ix[2] == "pk" {
                continue;
            }
            let cols: Vec<String> = self.query_p("SELECT COALESCE(name,'') FROM pragma_index_info(?1) ORDER BY seqno", &[ix[0].as_str()])?.into_iter().map(|r| r[0].clone()).collect();
            let constraint = ix[2] == "u";
            // the automatic index of a UNIQUE constraint has a reserved name: it gets a usable one
            let iname = if constraint {
                unique_n += 1;
                format!("{name}_unique_{unique_n}")
            } else {
                ix[0].clone()
            };
            indexes.push(ddl::IndexDef { name: iname, columns: cols, unique: ix[1] == "1", constraint });
        }
        let mut fks: Vec<ddl::FkDef> = Vec::new();
        for r in self.query_p("SELECT id, \"table\", \"from\", COALESCE(\"to\",''), on_update, on_delete FROM pragma_foreign_key_list(?1) ORDER BY id, seq", &p)? {
            let fname = format!("fk_{name}_{}", r[0]);
            let rule = |s: &str| if s.eq_ignore_ascii_case("NO ACTION") { String::new() } else { s.to_uppercase() };
            match fks.iter_mut().find(|f| f.name == fname) {
                Some(f) => {
                    f.columns.push(r[2].clone());
                    f.ref_columns.push(r[3].clone());
                }
                None => fks.push(ddl::FkDef {
                    name: fname,
                    columns: vec![r[2].clone()],
                    ref_schema: String::new(),
                    ref_table: r[1].clone(),
                    ref_columns: vec![r[3].clone()],
                    on_delete: rule(&r[5]),
                    on_update: rule(&r[4]),
                }),
            }
        }
        let triggers = self.query_p("SELECT sql FROM sqlite_master WHERE type='trigger' AND tbl_name=?1 AND sql IS NOT NULL", &p)?.into_iter().map(|r| r[0].clone()).collect();
        Ok(ddl::TableDef { name, columns, indexes, fks, triggers, ..Default::default() })
    }

    fn view_sql(&mut self, path: &[Seg]) -> DbResult<String> {
        let t = path.last().ok_or(t!("nessun oggetto"))?;
        self.query_p("SELECT sql FROM sqlite_master WHERE type='view' AND name=?1", &[t.name.as_str()])?.first().map(|r| r[0].clone()).ok_or_else(|| t!("Vista non trovata").into())
    }

    /// A rebuild turns foreign key enforcement off around it: afterwards it goes back to what
    /// this connection had (SQLite starts with it off), not always on.
    fn run_ddl(&mut self, path: &[Seg], plan: &ddl::DdlPlan) -> Result<usize, super::DdlFail> {
        let was_on = self.query_strings("PRAGMA foreign_keys").ok().and_then(|r| r.first().map(|x| x[0] == "1")).unwrap_or(false);
        if was_on || !plan.post.iter().any(|s| s == "PRAGMA foreign_keys = ON") {
            return super::run_ddl_sql(self, path, plan);
        }
        let mut plan = plan.clone();
        for s in plan.post.iter_mut().filter(|s| s.as_str() == "PRAGMA foreign_keys = ON") {
            *s = "PRAGMA foreign_keys = OFF".into();
        }
        super::run_ddl_sql(self, path, &plan)
    }

    /// After a rebuild: every foreign key must still point to an existing row.
    fn ddl_check(&mut self) -> DbResult<()> {
        let bad = self.query_strings("SELECT \"table\", parent FROM pragma_foreign_key_check")?;
        match bad.first() {
            None => Ok(()),
            Some(r) if bad.len() == 1 => Err(tf!("Dopo la modifica 1 riga di «{tabella}» punta a una riga mancante di «{altra}»: niente è stato cambiato.", tabella = r[0], altra = r[1])),
            Some(r) => Err(tf!("Dopo la modifica {n} righe di «{tabella}» puntano a righe mancanti di «{altra}»: niente è stato cambiato.", n = bad.len(), tabella = r[0], altra = r[1])),
        }
    }

    fn table_meta(&mut self, path: &[Seg]) -> DbResult<TableMeta> {
        let t = path.last().ok_or(t!("nessun oggetto"))?;
        let name = t.name.clone();
        let rows = self.query_strings(&format!(
            "SELECT name, type, \"notnull\", COALESCE(dflt_value,''), pk FROM pragma_table_info('{}')",
            esc(&name)
        ))?;
        let pk_count = rows.iter().filter(|r| r[4] != "0").count();
        let columns = rows
            .into_iter()
            .map(|r| ColMeta {
                auto_inc: r[4] != "0" && pk_count == 1 && r[1].eq_ignore_ascii_case("INTEGER"),
                name: r[0].clone(),
                data_type: r[1].clone(),
                not_null: r[2] == "1" || r[4] != "0",
                pk: r[4] != "0",
                default: r[3].clone(),
            })
            .collect();
        let fks = self
            .query_strings(&format!("SELECT \"from\", \"table\", COALESCE(\"to\",'') FROM pragma_foreign_key_list('{}')", esc(&name)))?
            .into_iter()
            .map(|r| FkMeta { table: name.clone(), column: r[0].clone(), ref_table: r[1].clone(), ref_column: r[2].clone() })
            .collect();
        let refs = self
            .query_strings(&format!(
                "SELECT m.name, f.\"from\", COALESCE(f.\"to\",'') FROM sqlite_master m JOIN pragma_foreign_key_list(m.name) f WHERE m.type='table' AND f.\"table\"='{}'",
                esc(&name)
            ))?
            .into_iter()
            .map(|r| FkMeta { table: r[0].clone(), column: r[1].clone(), ref_table: name.clone(), ref_column: r[2].clone() })
            .collect();
        let indexes = self
            .query_strings(&format!("SELECT name, COALESCE(sql,'') FROM sqlite_master WHERE type='index' AND tbl_name='{}'", esc(&name)))?
            .into_iter()
            .map(|r| (r[0].clone(), r[1].clone()))
            .collect();
        let ddl = self
            .query_strings(&format!("SELECT COALESCE(sql,'') FROM sqlite_master WHERE name='{}'", esc(&name)))?
            .first()
            .map(|r| r[0].clone())
            .unwrap_or_default();
        Ok(TableMeta {
            name,
            kind: if t.kind == NodeKind::View { "VIEW".into() } else { "TABLE".into() },
            columns,
            fks,
            refs,
            indexes,
            ddl,
        })
    }

    fn children(&mut self, path: &[Seg]) -> DbResult<Vec<NodeInfo>> {
        match path {
            [] => Ok(vec![
                NodeInfo::folder("tables", || t!("Tabelle")),
                NodeInfo::folder("views", || t!("Viste")),
                NodeInfo::folder("indexes", || t!("Indici")),
                NodeInfo::folder("triggers", || t!("Trigger")),
            ]),
            [f] if f.kind == NodeKind::Folder => {
                let (ty, kind, leaf) = match f.name.as_str() {
                    "tables" => ("table", NodeKind::Table, false),
                    "views" => ("view", NodeKind::View, false),
                    "indexes" => ("index", NodeKind::Index, true),
                    _ => ("trigger", NodeKind::Trigger, true),
                };
                let rows = self.query_strings(&format!(
                    "SELECT name, COALESCE(tbl_name,'') FROM sqlite_master WHERE type='{ty}' AND name NOT LIKE 'sqlite_%' ORDER BY name"
                ))?;
                Ok(rows
                    .into_iter()
                    .map(|r| {
                        let detail = if leaf { r[1].clone() } else { String::new() };
                        NodeInfo::node(kind, r[0].clone(), detail, leaf)
                    })
                    .collect())
            }
            [_, t] if matches!(t.kind, NodeKind::Table | NodeKind::View) => {
                let rows = self.query_strings(&format!(
                    "SELECT name, type, \"notnull\", pk FROM pragma_table_info('{}')",
                    esc(&t.name)
                ))?;
                Ok(rows
                    .into_iter()
                    .map(|r| {
                        let mut d = r[1].to_lowercase();
                        if r[3] != "0" {
                            d.push_str(" · PK");
                        }
                        if r[2] == "1" {
                            d.push_str(" · not null");
                        }
                        NodeInfo::node(NodeKind::Column, r[0].clone(), d, true)
                    })
                    .collect())
            }
            _ => Ok(vec![]),
        }
    }

    fn execute(&mut self, text: &str, max_rows: usize) -> DbResult<Vec<ResultSet>> {
        let mut out = Vec::new();
        for stmt in split_sql(text) {
            out.push(self.run_one(&stmt, max_rows)?);
        }
        Ok(out)
    }

    fn open_object(&mut self, path: &[Seg], filter: &str, max_rows: usize) -> DbResult<ResultSet> {
        let t = path.last().ok_or(t!("nessun oggetto"))?;
        let sql = select_sql(DriverKind::Sqlite, &quote_ident(DriverKind::Sqlite, &t.name), filter, max_rows + 1);
        let mut r = self.run_one(&sql, max_rows)?;
        r.title = t.name.clone();
        Ok(r)
    }

    fn describe(&mut self, path: &[Seg]) -> DbResult<Vec<(String, String)>> {
        let Some(t) = path.last() else {
            return Ok(vec![(t!("Motore").into(), self.version())]);
        };
        if matches!(t.kind, NodeKind::Table | NodeKind::View) {
            let count = self
                .query_strings(&format!("SELECT COUNT(*) FROM {}", quote_ident(DriverKind::Sqlite, &t.name)))
                .ok()
                .and_then(|r| r.first().map(|x| x[0].clone()))
                .unwrap_or_default();
            let ddl = self
                .query_strings(&format!("SELECT sql FROM sqlite_master WHERE name='{}'", esc(&t.name)))
                .ok()
                .and_then(|r| r.first().map(|x| x[0].clone()))
                .unwrap_or_default();
            return Ok(vec![(t!("Nome").into(), t.name.clone()), (t!("Righe").into(), count), ("DDL".into(), ddl)]);
        }
        Ok(vec![(t!("Nome").into(), t.name.clone())])
    }
}
