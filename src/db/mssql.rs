use super::sqlite::short_title;
use super::*;
use futures_util::TryStreamExt;
use tiberius::{AuthMethod, Client, ColumnData, Config, FromSql, QueryItem};
use tokio::net::TcpStream;
use tokio::runtime::Runtime;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};

pub struct MsSession {
    rt: Runtime,
    client: Client<Compat<TcpStream>>,
    /// the database of the connection settings (the SQL editor runs here)
    database: String,
    /// the database the connection is on now (switched with USE)
    cur: String,
    /// for "Annulla": the settings to open a second connection, and this session's id
    cfg: ConnectionConfig,
    spid: Option<i64>,
}

fn col_str(cd: &ColumnData<'static>) -> Option<String> {
    match cd {
        ColumnData::U8(v) => v.map(|x| x.to_string()),
        ColumnData::I16(v) => v.map(|x| x.to_string()),
        ColumnData::I32(v) => v.map(|x| x.to_string()),
        ColumnData::I64(v) => v.map(|x| x.to_string()),
        ColumnData::F32(v) => v.map(|x| x.to_string()),
        ColumnData::F64(v) => v.map(|x| x.to_string()),
        ColumnData::Bit(v) => v.map(|x| if x { "1".into() } else { "0".into() }),
        ColumnData::String(v) => v.as_ref().map(|s| s.to_string()),
        ColumnData::Guid(v) => v.map(|g| g.to_string()),
        ColumnData::Binary(v) => v.as_ref().map(|b| hex(b)),
        ColumnData::Numeric(v) => v.map(|n| n.to_string()),
        ColumnData::Xml(v) => v.as_ref().map(|x| x.to_string()),
        ColumnData::DateTime(_) | ColumnData::SmallDateTime(_) | ColumnData::DateTime2(_) => {
            chrono::NaiveDateTime::from_sql(cd).ok().flatten().map(|d| d.to_string())
        }
        ColumnData::Date(_) => chrono::NaiveDate::from_sql(cd).ok().flatten().map(|d| d.to_string()),
        ColumnData::Time(_) => chrono::NaiveTime::from_sql(cd).ok().flatten().map(|d| d.to_string()),
        ColumnData::DateTimeOffset(_) => chrono::DateTime::<chrono::Utc>::from_sql(cd).ok().flatten().map(|d| d.to_rfc3339()),
    }
}

impl MsSession {
    pub fn open(cfg: &ConnectionConfig) -> DbResult<Self> {
        let (rt, client) = Self::connect(cfg)?;
        let database = if cfg.database.is_empty() { "master".to_string() } else { cfg.database.clone() };
        let mut s = Self { rt, client, cur: database.clone(), database, cfg: cfg.clone(), spid: None };
        s.spid = s.strings("SELECT CAST(@@SPID AS bigint)").ok().and_then(|r| r.first().and_then(|x| x.first()).and_then(|v| v.parse().ok()));
        Ok(s)
    }

    fn connect(cfg: &ConnectionConfig) -> DbResult<(Runtime, Client<Compat<TcpStream>>)> {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
        let mut config = if cfg.use_url {
            Config::from_ado_string(cfg.url.trim()).map_err(|e| e.to_string())?
        } else {
            let mut c = Config::new();
            c.host(&cfg.host);
            c.port(if cfg.port == 0 { 1433 } else { cfg.port });
            c.authentication(AuthMethod::sql_server(&cfg.user, &cfg.password));
            if !cfg.database.is_empty() {
                c.database(&cfg.database);
            }
            c
        };
        if cfg.trust_server_cert {
            config.trust_cert();
        } else if !cfg.ca_file.trim().is_empty() {
            // a CA file chosen by the person (SQL Server can't be told to accept one certificate only)
            config.trust_cert_ca(cfg.ca_file.trim());
        }
        // require: everything encrypted · prefer: at least the login · disable: nothing
        config.encryption(match cfg.ssl_mode.as_str() {
            "require" => tiberius::EncryptionLevel::Required,
            "disable" => tiberius::EncryptionLevel::NotSupported,
            _ => tiberius::EncryptionLevel::Off,
        });
        config.application_name("dbnova");
        let timeout = std::time::Duration::from_millis(cfg.connect_timeout_ms);
        let client = rt.block_on(async {
            // "localhost": the address that answers (IPv4 or IPv6); the name stays for TLS
            let addr = config.get_addr();
            let target = match addr.rsplit_once(':') {
                // through the SSH tunnel: its local port (the name in `config` stays for TLS)
                _ if cfg.via.is_some() => cfg.via.map(|v| v.to_string()).unwrap_or_default(),
                Some((h, p)) if super::net::is_localhost(h) => match super::net::local_ip(h, p.parse().unwrap_or(1433))? {
                    Some(ip) => std::net::SocketAddr::new(ip, p.parse().unwrap_or(1433)).to_string(),
                    None => addr,
                },
                _ => addr,
            };
            let tcp = tokio::time::timeout(timeout, TcpStream::connect(target))
                .await
                .map_err(|_| crate::i18n::tr(super::own::CONNECT_TIMEOUT).to_string())?
                .map_err(|e| e.to_string())?;
            tcp.set_nodelay(true).ok();
            Client::connect(config, tcp.compat_write()).await.map_err(|e| e.to_string())
        })?;
        Ok((rt, client))
    }

    fn run(&mut self, sql: &str, max_rows: usize) -> DbResult<Vec<ResultSet>> {
        let t = Instant::now();
        let client = &mut self.client;
        let title = short_title(sql);
        let sets = self.rt.block_on(async {
            let mut stream = client.simple_query(sql).await.map_err(|e| e.to_string())?;
            let mut sets: Vec<ResultSet> = Vec::new();
            while let Some(item) = stream.try_next().await.map_err(|e| e.to_string())? {
                match item {
                    QueryItem::Metadata(meta) => sets.push(ResultSet {
                        title: title.clone(),
                        columns: meta.columns().iter().map(|c| c.name().to_string()).collect(),
                        ..Default::default()
                    }),
                    QueryItem::Row(row) => {
                        if let Some(rs) = sets.last_mut() {
                            if rs.rows.len() >= max_rows {
                                rs.truncated = true;
                                continue;
                            }
                            rs.rows.push(row.into_iter().map(|c| col_str(&c)).collect());
                        }
                    }
                }
            }
            Ok::<_, String>(sets)
        })?;
        let mut sets = sets;
        if sets.is_empty() {
            sets.push(ResultSet::message(&title, tf!("{comando} eseguito", comando = first_keyword(sql))));
        }
        for s in &mut sets {
            s.elapsed_ms = t.elapsed().as_millis();
        }
        Ok(sets)
    }

    fn use_db(&mut self, db: &str) -> DbResult<()> {
        if !self.cur.eq_ignore_ascii_case(db) {
            self.run(&format!("USE {}", quote_ident(DriverKind::SqlServer, db)), 1)?;
            self.cur = db.to_string();
        }
        Ok(())
    }

    /// "Databases > <db> > …" switches to that database; other paths use the connection's own.
    fn route<'a>(&mut self, path: &'a [Seg]) -> DbResult<&'a [Seg]> {
        if let Some((db, rest)) = split_db(path) {
            self.use_db(db)?;
            return Ok(rest);
        }
        let d = self.database.clone();
        self.use_db(&d)?;
        Ok(path)
    }

    fn strings(&mut self, sql: &str) -> DbResult<Vec<Vec<String>>> {
        Ok(self
            .run(sql, usize::MAX)?
            .into_iter()
            .next()
            .map(|r| r.rows.into_iter().map(|row| row.into_iter().map(|c| c.unwrap_or_default()).collect()).collect())
            .unwrap_or_default())
    }

    /// Text rows of a query with @P1, @P2… parameters (catalog lookups).
    fn strings_p(&mut self, sql: &str, params: &[&str]) -> DbResult<Vec<Vec<String>>> {
        let client = &mut self.client;
        let refs: Vec<&dyn tiberius::ToSql> = params.iter().map(|v| v as &dyn tiberius::ToSql).collect();
        self.rt.block_on(async {
            let stream = client.query(sql, &refs).await.map_err(|e| e.to_string())?;
            let rows = stream.into_first_result().await.map_err(|e| e.to_string())?;
            Ok(rows.into_iter().map(|r| r.into_iter().map(|c| col_str(&c).unwrap_or_default()).collect()).collect())
        })
    }
}

fn lit(s: &str) -> String {
    format!("N'{}'", s.replace('\'', "''"))
}

impl Session for MsSession {
    fn kind(&self) -> DriverKind {
        DriverKind::SqlServer
    }

    /// SQL Server has no "stop this statement" from outside: KILL ends the whole session
    /// (it needs the ALTER ANY CONNECTION permission), then the session is opened again.
    fn canceller(&mut self) -> Option<Canceller> {
        let spid = self.spid?;
        let cfg = self.cfg.clone();
        Some(std::sync::Arc::new(move || {
            let (rt, mut client) = Self::connect(&cfg)?;
            rt.block_on(async {
                client.simple_query(format!("KILL {spid}")).await.map_err(|e| e.to_string())?.into_results().await.map_err(|e| e.to_string())?;
                Ok::<_, String>(())
            })
        }))
    }

    fn needs_reopen(&self) -> bool {
        true
    }

    fn dialect(&mut self) -> ddl::Dialect {
        let v = self.strings("SELECT CAST(SERVERPROPERTY('ProductVersion') AS nvarchar(64))").ok().and_then(|r| r.first().map(|x| x[0].clone())).unwrap_or_default();
        ddl::Dialect { kind: DriverKind::SqlServer, version: parse_version(&v), mariadb: false }
    }

    fn enter(&mut self, path: &[Seg]) -> DbResult<()> {
        self.route(path).map(|_| ())
    }

    fn table_def(&mut self, path: &[Seg]) -> DbResult<ddl::TableDef> {
        let rest = self.route(path)?.to_vec();
        let [s, _, t] = rest.as_slice() else { return Err(t!("oggetto non valido").into()) };
        let full = format!("{}.{}", quote_ident(DriverKind::SqlServer, &s.name), quote_ident(DriverKind::SqlServer, &t.name));
        let o = [full.as_str()];
        let pk = self.strings_p(
            "SELECT kc.name, col.name FROM sys.key_constraints kc JOIN sys.index_columns ic ON ic.object_id = kc.parent_object_id AND ic.index_id = kc.unique_index_id \
             JOIN sys.columns col ON col.object_id = ic.object_id AND col.column_id = ic.column_id WHERE kc.parent_object_id = OBJECT_ID(@P1) AND kc.type = 'PK' ORDER BY ic.key_ordinal",
            &o,
        )?;
        let pk_cols: Vec<String> = pk.iter().map(|r| r[1].clone()).collect();
        let cols = self.strings_p(
            "SELECT c.name, ty.name, CAST(ty.is_user_defined AS int), COALESCE(SCHEMA_NAME(ty.schema_id), N''), CAST(c.max_length AS int), CAST(c.precision AS int), CAST(c.scale AS int), \
             CAST(c.is_nullable AS int), CAST(c.is_identity AS int), COALESCE(OBJECT_DEFINITION(c.default_object_id), N''), CAST(COALESCE(ep.value, N'') AS nvarchar(4000)) \
             FROM sys.columns c JOIN sys.types ty ON ty.user_type_id = c.user_type_id \
             LEFT JOIN sys.extended_properties ep ON ep.class = 1 AND ep.major_id = c.object_id AND ep.minor_id = c.column_id AND ep.name = N'MS_Description' \
             WHERE c.object_id = OBJECT_ID(@P1) ORDER BY c.column_id",
            &o,
        )?;
        let columns = cols
            .into_iter()
            .map(|r| {
                let ty = column_type(&r[1], r[2] == "1", &r[3], r[4].parse().unwrap_or(0), &r[5], &r[6]);
                // "((0))" → "(0)": the outer brackets SQL Server adds to every default
                let d = r[9].trim();
                let default = if d.starts_with('(') && d.ends_with(')') { d[1..d.len() - 1].to_string() } else { d.to_string() };
                ddl::ColumnDef {
                    pk: pk_cols.contains(&r[0]),
                    orig: Some(r[0].clone()),
                    data_type: ty,
                    not_null: r[7] == "0",
                    default,
                    auto_inc: r[8] == "1",
                    comment: r[10].clone(),
                    name: r[0].clone(),
                }
            })
            .collect();
        let mut indexes: Vec<ddl::IndexDef> = Vec::new();
        for r in self.strings_p(
            "SELECT i.name, CAST(i.is_unique AS int), CAST(i.is_unique_constraint AS int), col.name FROM sys.indexes i JOIN sys.index_columns ic ON ic.object_id = i.object_id AND ic.index_id = i.index_id \
             JOIN sys.columns col ON col.object_id = ic.object_id AND col.column_id = ic.column_id WHERE i.object_id = OBJECT_ID(@P1) AND i.is_primary_key = 0 AND i.type > 0 AND ic.is_included_column = 0 \
             ORDER BY i.name, ic.key_ordinal",
            &o,
        )? {
            match indexes.iter_mut().find(|i| i.name == r[0]) {
                Some(i) => i.columns.push(r[3].clone()),
                None => indexes.push(ddl::IndexDef { name: r[0].clone(), unique: r[1] == "1", constraint: r[2] == "1", columns: vec![r[3].clone()] }),
            }
        }
        let mut fks: Vec<ddl::FkDef> = Vec::new();
        for r in self.strings_p(
            "SELECT fk.name, pc.name, SCHEMA_NAME(rt.schema_id), rt.name, rc.name, fk.delete_referential_action_desc, fk.update_referential_action_desc FROM sys.foreign_keys fk \
             JOIN sys.foreign_key_columns fkc ON fkc.constraint_object_id = fk.object_id JOIN sys.columns pc ON pc.object_id = fkc.parent_object_id AND pc.column_id = fkc.parent_column_id \
             JOIN sys.tables rt ON rt.object_id = fkc.referenced_object_id JOIN sys.columns rc ON rc.object_id = fkc.referenced_object_id AND rc.column_id = fkc.referenced_column_id \
             WHERE fk.parent_object_id = OBJECT_ID(@P1) ORDER BY fk.name, fkc.constraint_column_id",
            &o,
        )? {
            let rule = |x: &str| if x == "NO_ACTION" { String::new() } else { x.replace('_', " ") };
            match fks.iter_mut().find(|f| f.name == r[0]) {
                Some(f) => {
                    f.columns.push(r[1].clone());
                    f.ref_columns.push(r[4].clone());
                }
                None => fks.push(ddl::FkDef {
                    name: r[0].clone(),
                    columns: vec![r[1].clone()],
                    ref_schema: if r[2] == s.name { String::new() } else { r[2].clone() },
                    ref_table: r[3].clone(),
                    ref_columns: vec![r[4].clone()],
                    on_delete: rule(&r[5]),
                    on_update: rule(&r[6]),
                }),
            }
        }
        let comment = self
            .strings_p("SELECT CAST(COALESCE((SELECT value FROM sys.extended_properties WHERE class = 1 AND major_id = OBJECT_ID(@P1) AND minor_id = 0 AND name = N'MS_Description'), N'') AS nvarchar(4000))", &o)?
            .first()
            .map(|r| r[0].clone())
            .unwrap_or_default();
        Ok(ddl::TableDef { schema: s.name.clone(), name: t.name.clone(), columns, indexes, fks, comment, pk_name: pk.first().map(|r| r[0].clone()).unwrap_or_default(), ..Default::default() })
    }

    fn view_sql(&mut self, path: &[Seg]) -> DbResult<String> {
        let rest = self.route(path)?.to_vec();
        let [s, _, v] = rest.as_slice() else { return Err(t!("oggetto non valido").into()) };
        let full = format!("{}.{}", quote_ident(DriverKind::SqlServer, &s.name), quote_ident(DriverKind::SqlServer, &v.name));
        self.strings_p("SELECT OBJECT_DEFINITION(OBJECT_ID(@P1))", &[full.as_str()])?.first().map(|r| r[0].clone()).filter(|t| !t.is_empty()).ok_or_else(|| t!("Vista non trovata").into())
    }

    fn qualified(&self, path: &[Seg]) -> Option<String> {
        match split_db(path).map(|x| x.1).unwrap_or(path) {
            [s, _, t] if t.kind == NodeKind::Table => Some(format!("{}.{}", quote_ident(DriverKind::SqlServer, &s.name), quote_ident(DriverKind::SqlServer, &t.name))),
            _ => None,
        }
    }

    fn tx_words(&self) -> (&'static str, &'static str, &'static str) {
        ("BEGIN TRANSACTION", "COMMIT TRANSACTION", "ROLLBACK TRANSACTION")
    }

    fn exec_affected(&mut self, sql: &str) -> DbResult<u64> {
        let client = &mut self.client;
        let tx = ["BEGIN", "COMMIT", "ROLLBACK"].iter().any(|w| sql.to_ascii_uppercase().starts_with(w));
        self.rt.block_on(async {
            if tx {
                // transaction words must run as a plain batch, not inside a prepared call
                client.simple_query(sql).await.map_err(|e| e.to_string())?.into_results().await.map_err(|e| e.to_string())?;
                Ok(0)
            } else {
                let r = client.execute(sql, &[]).await.map_err(|e| e.to_string())?;
                Ok(r.rows_affected().iter().sum())
            }
        })
    }

    fn exec_params(&mut self, sql: &str, params: &[Option<String>]) -> DbResult<u64> {
        let client = &mut self.client;
        let vals: Vec<Option<&str>> = params.iter().map(|v| v.as_deref()).collect();
        let refs: Vec<&dyn tiberius::ToSql> = vals.iter().map(|v| v as &dyn tiberius::ToSql).collect();
        self.rt.block_on(async {
            let r = client.execute(sql, &refs).await.map_err(|e| e.to_string())?;
            Ok(r.rows_affected().iter().sum())
        })
    }

    fn table_meta(&mut self, path: &[Seg]) -> DbResult<TableMeta> {
        let path = self.route(path)?.to_vec();
        let [s, _, t] = path.as_slice() else { return Err(t!("oggetto non valido").into()) };
        let (sc, tn) = (lit(&s.name), lit(&t.name));
        let pks: Vec<String> = self
            .strings(&format!(
                "SELECT k.COLUMN_NAME FROM INFORMATION_SCHEMA.TABLE_CONSTRAINTS c JOIN INFORMATION_SCHEMA.KEY_COLUMN_USAGE k ON k.CONSTRAINT_NAME=c.CONSTRAINT_NAME AND k.TABLE_SCHEMA=c.TABLE_SCHEMA WHERE c.CONSTRAINT_TYPE='PRIMARY KEY' AND c.TABLE_SCHEMA={sc} AND c.TABLE_NAME={tn}"
            ))?
            .into_iter()
            .map(|r| r[0].clone())
            .collect();
        let full = lit(&format!("{}.{}", s.name, t.name));
        let columns = self
            .strings(&format!(
                "SELECT COLUMN_NAME, DATA_TYPE, IS_NULLABLE, COALESCE(COLUMN_DEFAULT,''), CAST(COALESCE(COLUMNPROPERTY(OBJECT_ID({full}), COLUMN_NAME, 'IsIdentity'),0) AS nvarchar(4)) FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_SCHEMA={sc} AND TABLE_NAME={tn} ORDER BY ORDINAL_POSITION"
            ))?
            .into_iter()
            .map(|r| ColMeta {
                pk: pks.contains(&r[0]),
                auto_inc: r[4] == "1",
                name: r[0].clone(),
                data_type: r[1].clone(),
                not_null: r[2] == "NO",
                default: r[3].clone(),
            })
            .collect();
        let base = "SELECT t.name, pc.name, rt.name, rc.name FROM sys.foreign_key_columns f JOIN sys.tables t ON t.object_id=f.parent_object_id JOIN sys.schemas s ON s.schema_id=t.schema_id JOIN sys.columns pc ON pc.object_id=f.parent_object_id AND pc.column_id=f.parent_column_id JOIN sys.tables rt ON rt.object_id=f.referenced_object_id JOIN sys.columns rc ON rc.object_id=f.referenced_object_id AND rc.column_id=f.referenced_column_id";
        let to_fk = |r: Vec<String>| FkMeta { table: r[0].clone(), column: r[1].clone(), ref_table: r[2].clone(), ref_column: r[3].clone() };
        let fks = self.strings(&format!("{base} WHERE s.name={sc} AND t.name={tn}"))?.into_iter().map(to_fk).collect();
        let refs = self.strings(&format!("{base} WHERE s.name={sc} AND rt.name={tn}"))?.into_iter().map(to_fk).collect();
        Ok(TableMeta {
            name: t.name.clone(),
            kind: if t.kind == NodeKind::View { "VIEW".into() } else { "TABLE".into() },
            columns,
            fks,
            refs,
            indexes: vec![],
            ddl: String::new(),
        })
    }

    fn version(&mut self) -> String {
        self.strings("SELECT CAST(SERVERPROPERTY('ProductVersion') AS nvarchar(64))")
            .ok()
            .and_then(|r| r.first().map(|x| format!("SQL Server {}", x[0])))
            .unwrap_or_else(|| "SQL Server".into())
    }

    fn children(&mut self, path: &[Seg]) -> DbResult<Vec<NodeInfo>> {
        if path.is_empty() {
            return Ok(server_folders());
        }
        if let [f] = path {
            if f.kind == NodeKind::Folder {
                return match f.name.as_str() {
                    "databases" => Ok(self
                        .strings("SELECT name, state_desc FROM sys.databases ORDER BY name")?
                        .into_iter()
                        .map(|r| NodeInfo::node(NodeKind::Database, r[0].clone(), if r[1] == "ONLINE" { String::new() } else { r[1].to_lowercase() }, false))
                        .collect()),
                    "users" => Ok(self
                        .strings("SELECT name, type_desc FROM sys.server_principals WHERE type IN ('S','U','G') AND name NOT LIKE '##%' ORDER BY name")?
                        .into_iter()
                        .map(|r| NodeInfo::node(NodeKind::Info, r[0].clone(), r[1].to_lowercase(), true))
                        .collect()),
                    "admin" => Ok(vec![info_node("sessions", || t!("Sessioni"))]),
                    "sysinfo" => Ok(vec![
                        info_node("settings", || t!("Configurazione del server")),
                        info_node("db_files", || t!("File dei database")),
                        info_node("privileges", || t!("Privilegi degli utenti")),
                    ]),
                    _ => Ok(vec![]),
                };
            }
        }
        let path = self.route(path)?.to_vec();
        self.children_in(&path)
    }

    fn admin(&mut self, sql: &str) -> DbResult<String> {
        // CREATE / DROP DATABASE from master, so the database being dropped isn't in use by us
        self.use_db("master")?;
        for s in split_sql(sql) {
            self.run(&s, 10)?;
        }
        Ok(t!("Fatto").into())
    }

    fn apply(&mut self, path: &[Seg], ch: &Changes) -> DbResult<String> {
        let rest = self.route(path)?.to_vec();
        apply_sql(self, &rest, ch)
    }

    fn execute(&mut self, text: &str, max_rows: usize) -> DbResult<Vec<ResultSet>> {
        let d = self.database.clone();
        self.use_db(&d)?;
        let mut out = Vec::new();
        for s in split_sql(text) {
            out.extend(self.run(&s, max_rows)?);
        }
        // a USE inside the script moves the connection: remember where it is
        if let Ok(r) = self.strings("SELECT DB_NAME()") {
            if let Some(n) = r.first().and_then(|x| x.first()) {
                self.cur = n.clone();
            }
        }
        Ok(out)
    }

    fn open_object(&mut self, path: &[Seg], filter: &str, max_rows: usize) -> DbResult<ResultSet> {
        let path = self.route(path)?.to_vec();
        let [s, _, t] = path.as_slice() else { return Err(t!("oggetto non valido").into()) };
        let q = format!("{}.{}", quote_ident(DriverKind::SqlServer, &s.name), quote_ident(DriverKind::SqlServer, &t.name));
        let mut r = self.run(&select_sql(DriverKind::SqlServer, &q, filter, max_rows + 1), max_rows)?.remove(0);
        r.title = t.name.clone();
        Ok(r)
    }
}

impl MsSession {
    fn children_in(&mut self, path: &[Seg]) -> DbResult<Vec<NodeInfo>> {
        match path {
            [] => Ok(self
                .strings("SELECT s.name FROM sys.schemas s WHERE s.schema_id < 16384 AND s.name NOT IN ('guest','INFORMATION_SCHEMA','sys') ORDER BY s.name")?
                .into_iter()
                .map(|r| NodeInfo::node(NodeKind::Schema, r[0].clone(), "", false))
                .collect()),
            [s] if s.kind == NodeKind::Schema => Ok(vec![NodeInfo::folder("tables", || t!("Tabelle")), NodeInfo::folder("views", || t!("Viste")), NodeInfo::folder("procedures", || t!("Procedure"))]),
            [s, f] if f.kind == NodeKind::Folder => {
                let sc = lit(&s.name);
                let (sql, kind, leaf) = match f.name.as_str() {
                    "tables" => (format!("SELECT t.name FROM sys.tables t JOIN sys.schemas s ON s.schema_id=t.schema_id WHERE s.name={sc} ORDER BY 1"), NodeKind::Table, false),
                    "views" => (format!("SELECT v.name FROM sys.views v JOIN sys.schemas s ON s.schema_id=v.schema_id WHERE s.name={sc} ORDER BY 1"), NodeKind::View, false),
                    _ => (format!("SELECT p.name FROM sys.procedures p JOIN sys.schemas s ON s.schema_id=p.schema_id WHERE s.name={sc} ORDER BY 1"), NodeKind::Info, true),
                };
                Ok(self.strings(&sql)?.into_iter().map(|r| NodeInfo::node(kind, r[0].clone(), "", leaf)).collect())
            }
            [s, _, t] => {
                let rows = self.strings(&format!(
                    "SELECT COLUMN_NAME, DATA_TYPE, IS_NULLABLE FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_SCHEMA={} AND TABLE_NAME={} ORDER BY ORDINAL_POSITION",
                    lit(&s.name),
                    lit(&t.name)
                ))?;
                Ok(rows
                    .into_iter()
                    .map(|r| {
                        let d = if r[2] == "NO" { format!("{} · not null", r[1]) } else { r[1].clone() };
                        NodeInfo::node(NodeKind::Column, r[0].clone(), d, true)
                    })
                    .collect())
            }
            _ => Ok(vec![]),
        }
    }
}

/// A column's type as it goes back into CREATE / ALTER TABLE, from `sys.types`: a system type by
/// its name with the length or precision; a user-defined (alias) type, whose name anyone who can
/// create types chooses, as [schema].[name] (it carries its own length).
fn column_type(name: &str, user_defined: bool, schema: &str, len: i64, precision: &str, scale: &str) -> String {
    if user_defined {
        let k = DriverKind::SqlServer;
        return if schema.is_empty() { quote_ident(k, name) } else { format!("{}.{}", quote_ident(k, schema), quote_ident(k, name)) };
    }
    let base = name.to_lowercase();
    match base.as_str() {
        "varchar" | "char" | "varbinary" | "binary" => format!("{base}({})", if len < 0 { "max".to_string() } else { len.to_string() }),
        "nvarchar" | "nchar" => format!("{base}({})", if len < 0 { "max".to_string() } else { (len / 2).to_string() }),
        "decimal" | "numeric" => format!("{base}({},{})", precision.trim(), scale.trim()),
        _ => base,
    }
}

#[cfg(test)]
mod type_tests {
    use super::*;

    /// User-defined type names come back quoted, so a name with ; or ] can't add statements.
    #[test]
    fn user_defined_types_are_quoted() {
        assert_eq!(column_type("codice; DROP TABLE x; --", true, "vendite", 20, "0", "0"), "[vendite].[codice; DROP TABLE x; --]");
        assert_eq!(column_type("a]b", true, "dbo", 4, "10", "0"), "[dbo].[a]]b]");
        assert_eq!(column_type("Importo", true, "", 9, "18", "2"), "[Importo]");
        assert_eq!(column_type("nvarchar", false, "sys", 40, "0", "0"), "nvarchar(20)");
        assert_eq!(column_type("varbinary", false, "sys", -1, "0", "0"), "varbinary(max)");
        assert_eq!(column_type("decimal", false, "sys", 9, "18", "2"), "decimal(18,2)");
        assert_eq!(column_type("INT", false, "sys", 4, "10", "0"), "int");
        let ddl_kind = DriverKind::SqlServer;
        let t = ddl::TableDef {
            name: "t".into(),
            columns: vec![ddl::ColumnDef { name: "c".into(), data_type: column_type("x;DROP TABLE y", true, "dbo", 4, "0", "0"), ..Default::default() }],
            ..Default::default()
        };
        let plan = ddl::create_table_plan(&ddl::Dialect::new(ddl_kind), &t);
        assert!(plan.errors.is_empty(), "{:?}", plan.errors);
        assert!(plan.stmts.iter().any(|s| s.contains("[dbo].[x;DROP TABLE y]")));
    }
}
