use super::sqlite::short_title;
use super::*;
use ::mysql::prelude::Queryable;
use ::mysql::{Conn, Opts, OptsBuilder, Value};
use std::time::Duration;

pub struct MySession {
    conn: Conn,
    database: String,
    show_all: bool,
    /// how to open a second connection, for KILL QUERY
    opts: Opts,
    /// "prefer" ended up without encryption
    plain: bool,
}

fn value_str(v: Value) -> Option<String> {
    match v {
        Value::NULL => None,
        Value::Bytes(b) => Some(match String::from_utf8(b) {
            Ok(s) => s,
            Err(e) => hex(e.as_bytes()),
        }),
        Value::Int(i) => Some(i.to_string()),
        Value::UInt(u) => Some(u.to_string()),
        Value::Float(f) => Some(f.to_string()),
        Value::Double(f) => Some(f.to_string()),
        Value::Date(y, m, d, h, mi, s, us) => Some(if h == 0 && mi == 0 && s == 0 && us == 0 {
            format!("{y:04}-{m:02}-{d:02}")
        } else if us == 0 {
            format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}:{s:02}")
        } else {
            format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}:{s:02}.{us:06}")
        }),
        Value::Time(neg, d, h, mi, s, _us) => {
            let hours = d * 24 + h as u32;
            Some(format!("{}{hours:02}:{mi:02}:{s:02}", if neg { "-" } else { "" }))
        }
    }
}

/// The server is another computer: not this one as written (localhost, 127.x, ::1, a local
/// socket), and not through the SSH tunnel (whose TLS is done by the tunnel itself).
fn is_remote(cfg: &ConnectionConfig) -> bool {
    if cfg.via.is_some() || cfg.uses_tunnel() {
        return false;
    }
    if cfg.use_url {
        return match Opts::from_url(&mysql_url(cfg)) {
            Ok(o) => o.get_socket().is_none() && !super::net::is_loopback_host(&o.get_ip_or_hostname()),
            Err(_) => true,
        };
    }
    !super::net::is_loopback_host(&cfg.host)
}

fn mysql_url(cfg: &ConnectionConfig) -> String {
    cfg.url.trim().trim_start_matches("jdbc:").replacen("mariadb://", "mysql://", 1)
}

/// The encrypted attempt failed because of the encryption (none on the server, a broken
/// handshake), not because of the certificate (that has its own window).
pub fn tls_failed(e: &str) -> bool {
    let l = e.to_lowercase();
    !super::tls::is_cert_error(e) && ["ssl", "tls", "secure", "handshake", "not support"].iter().any(|w| l.contains(w))
}

impl MySession {
    pub fn open(cfg: &ConnectionConfig) -> DbResult<Self> {
        Self::open_as(cfg, is_remote(cfg))
    }

    /// `remote`: "Se disponibile" never goes on in clear by itself towards another computer:
    /// the person is asked first (`PLAIN_ASK`), and until then no credential leaves.
    fn open_as(cfg: &ConnectionConfig, remote: bool) -> DbResult<Self> {
        // through the SSH tunnel the TLS with the server is done by the tunnel, with the real
        // name, on this same connection (`mysql_tls`); the driver does TLS with the tunnel
        if cfg.via.is_some() {
            return match cfg.ssl_mode.as_str() {
                "require" => Self::open_with(cfg, true),
                "disable" => Self::open_with(cfg, false),
                // "Se disponibile": in clear only when the server offers no TLS at all (the
                // tunnel lets that through and marks it), never after a failed TLS
                _ => match Self::open_with(cfg, true) {
                    Err(e) if e.contains("does not have this capability") => Self::open_with(cfg, false),
                    r => r,
                },
            };
        }
        match cfg.ssl_mode.as_str() {
            "require" => Self::open_with(cfg, true),
            "disable" => Self::open_with(cfg, false),
            // "prefer": encrypted when the server offers it, otherwise in clear (towards another
            // computer only after the person said so: the encrypted attempt sends nothing of the
            // login before TLS is up)
            _ => match Self::open_with(cfg, true) {
                Ok(s) => Ok(s),
                Err(e) => {
                    // never in clear because of the certificate: that is asked to the person
                    if tls_failed(&e) {
                        if remote && !cfg.plain_once {
                            return Err(super::plain_ask_error(&e));
                        }
                        let mut s = Self::open_with(cfg, false)?;
                        s.plain = true;
                        Ok(s)
                    } else {
                        Err(e)
                    }
                }
            },
        }
    }

    fn open_with(cfg: &ConnectionConfig, ssl: bool) -> DbResult<Self> {
        let ssl_opts = ssl.then(|| {
            // through the SSH tunnel: TLS with the tunnel on 127.0.0.1, which is this program;
            // the server's certificate is checked there, with the real name (`mysql_tls`)
            if cfg.via.is_some() {
                return ::mysql::SslOpts::default().with_danger_accept_invalid_certs(true).with_danger_skip_domain_validation(true);
            }
            let o = ::mysql::SslOpts::default()
                .with_danger_accept_invalid_certs(cfg.trust_server_cert)
                .with_danger_skip_domain_validation(cfg.trust_server_cert);
            // a CA file chosen by the person (MySQL can't be told to accept one certificate only)
            if !cfg.trust_server_cert && !cfg.ca_file.trim().is_empty() {
                o.with_root_cert_path(Some(std::path::PathBuf::from(cfg.ca_file.trim())))
            } else {
                o
            }
        });
        let timeout = Some(Duration::from_millis(cfg.connect_timeout_ms));
        // the server's public key from a file: the password is never encrypted with a key the
        // network could have swapped (caching_sha2_password / sha256_password without TLS)
        let server_key = match cfg.server_key_file.trim() {
            "" => None,
            f => {
                std::fs::metadata(f).map_err(|e| tf!("File della chiave pubblica del server {file}: {errore}", file = f, errore = e))?;
                Some(std::path::PathBuf::from(f))
            }
        };
        let opts: Opts = if cfg.use_url {
            let o = Opts::from_url(&mysql_url(cfg)).map_err(|e| e.to_string())?;
            let b = OptsBuilder::from_opts(o).tcp_connect_timeout(timeout).ssl_opts(ssl_opts);
            match server_key {
                Some(k) => b.server_key_path(Some(k)).into(),
                None => b.into(),
            }
        } else {
            OptsBuilder::new()
                .ip_or_hostname(Some(cfg.host.clone()))
                .tcp_port(if cfg.port == 0 { 3306 } else { cfg.port })
                .user(if cfg.user.is_empty() { None } else { Some(cfg.user.clone()) })
                .pass(if cfg.password.is_empty() { None } else { Some(cfg.password.clone()) })
                .db_name(if cfg.database.is_empty() { None } else { Some(cfg.database.clone()) })
                .tcp_connect_timeout(timeout)
                .ssl_opts(ssl_opts)
                .server_key_path(server_key)
                .into()
        };
        // "localhost": the address that answers (IPv4 or IPv6). MySQL's TLS then checks the
        // certificate against that address (the driver can't keep the name).
        let (host, port) = (opts.get_ip_or_hostname().to_string(), opts.get_tcp_port());
        let opts: Opts = match cfg.via {
            // through the SSH tunnel: its local port, and never a local socket instead (the
            // driver would ask the server for @@socket and log in again outside the tunnel)
            Some(v) => OptsBuilder::from_opts(opts).ip_or_hostname(Some(v.ip().to_string())).tcp_port(v.port()).prefer_socket(false).into(),
            None => match super::net::local_ip(&host, port)? {
                Some(ip) => OptsBuilder::from_opts(opts).ip_or_hostname(Some(ip.to_string())).into(),
                None => opts,
            },
        };
        let database = opts.get_db_name().unwrap_or("").to_string();
        let kill_opts = opts.clone();
        let mut conn = Conn::new(opts).map_err(|e| {
            let s = e.to_string();
            if s.contains("caching_sha2") && !ssl {
                tf!("{errore}\n(MySQL 8: attiva la connessione cifrata nelle impostazioni Avanzate)", errore = s)
            } else {
                s
            }
        })?;
        if cfg.read_only {
            let _ = conn.query_drop("SET SESSION TRANSACTION READ ONLY");
        }
        Ok(Self { conn, database, show_all: cfg.show_all_databases || cfg.database.is_empty(), opts: kill_opts, plain: false })
    }

    fn strings(&mut self, sql: &str) -> DbResult<Vec<Vec<String>>> {
        let rows: Vec<::mysql::Row> = self.conn.query(sql).map_err(|e| e.to_string())?;
        Ok(rows
            .into_iter()
            .map(|r| r.unwrap().into_iter().map(|v| value_str(v).unwrap_or_default()).collect())
            .collect())
    }

    /// Text rows of a query with ? parameters (catalog lookups).
    fn strings_p(&mut self, sql: &str, params: &[&str]) -> DbResult<Vec<Vec<String>>> {
        let values: Vec<Value> = params.iter().map(|s| Value::Bytes(s.as_bytes().to_vec())).collect();
        let rows: Vec<::mysql::Row> = self.conn.exec(sql, ::mysql::Params::Positional(values)).map_err(|e| e.to_string())?;
        Ok(rows.into_iter().map(|r| r.unwrap().into_iter().map(|v| value_str(v).unwrap_or_default()).collect()).collect())
    }

    fn run(&mut self, sql: &str, max_rows: usize) -> DbResult<Vec<ResultSet>> {
        let t = Instant::now();
        let mut out = Vec::new();
        let mut result = self.conn.query_iter(sql).map_err(|e| e.to_string())?;
        while let Some(set) = result.iter() {
            let columns: Vec<String> = set.columns().as_ref().iter().map(|c| c.name_str().to_string()).collect();
            let affected = set.affected_rows();
            let mut rs = ResultSet { title: short_title(sql), columns, ..Default::default() };
            for row in set {
                let row = row.map_err(|e| e.to_string())?;
                if rs.rows.len() >= max_rows {
                    rs.truncated = true;
                    continue;
                }
                rs.rows.push(row.unwrap().into_iter().map(value_str).collect());
            }
            if rs.columns.is_empty() {
                rs.affected = Some(affected);
                rs.message = Some(tf!("{comando} — righe: {n}", comando = first_keyword(sql), n = affected));
            }
            rs.elapsed_ms = t.elapsed().as_millis();
            out.push(rs);
        }
        if out.is_empty() {
            out.push(ResultSet::message(&short_title(sql), t!("Eseguito")));
        }
        Ok(out)
    }
}

fn lit(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "''"))
}

impl Session for MySession {
    fn kind(&self) -> DriverKind {
        DriverKind::MySql
    }

    fn plain_fallback(&self) -> bool {
        self.plain
    }

    fn dialect(&mut self) -> ddl::Dialect {
        let v = self.strings("SELECT VERSION()").ok().and_then(|r| r.first().map(|x| x[0].clone())).unwrap_or_default();
        ddl::Dialect { kind: DriverKind::MySql, version: parse_version(&v), mariadb: v.to_lowercase().contains("mariadb") }
    }

    fn table_def(&mut self, path: &[Seg]) -> DbResult<ddl::TableDef> {
        let [d, _, t] = strip_dbs(path) else { return Err(t!("oggetto non valido").into()) };
        let p = [d.name.as_str(), t.name.as_str()];
        let mariadb = self.dialect().mariadb;
        let stats = self.strings_p(
            "SELECT INDEX_NAME, CAST(NON_UNIQUE AS CHAR), COLUMN_NAME FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ? ORDER BY INDEX_NAME, SEQ_IN_INDEX",
            &p,
        )?;
        let pk_cols: Vec<String> = stats.iter().filter(|r| r[0] == "PRIMARY").map(|r| r[2].clone()).collect();
        let cols = self.strings_p(
            "SELECT COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, COLUMN_DEFAULT, EXTRA, COLUMN_COMMENT, CAST(COLUMN_DEFAULT IS NULL AS CHAR) FROM information_schema.COLUMNS \
             WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ? ORDER BY ORDINAL_POSITION",
            &p,
        )?;
        let columns = cols
            .into_iter()
            .map(|r| {
                let extra = r[4].to_lowercase();
                let raw = r[3].clone();
                // MariaDB shows defaults as SQL (quoted strings); MySQL shows the bare value
                let default = if r[6] == "1" || (mariadb && raw.eq_ignore_ascii_case("NULL")) {
                    String::new()
                } else if mariadb || extra.contains("default_generated") || raw.parse::<f64>().is_ok() || raw.to_uppercase().starts_with("CURRENT_TIMESTAMP") {
                    if extra.contains("default_generated") && !raw.to_uppercase().starts_with("CURRENT_TIMESTAMP") { format!("({raw})") } else { raw }
                } else {
                    ddl::text_lit(DriverKind::MySql, &raw)
                };
                ddl::ColumnDef {
                    pk: pk_cols.contains(&r[0]),
                    orig: Some(r[0].clone()),
                    data_type: r[1].clone(),
                    not_null: r[2] == "NO",
                    default,
                    auto_inc: extra.contains("auto_increment"),
                    comment: r[5].clone(),
                    name: r[0].clone(),
                }
            })
            .collect();
        let mut indexes: Vec<ddl::IndexDef> = Vec::new();
        for r in stats.iter().filter(|r| r[0] != "PRIMARY") {
            match indexes.iter_mut().find(|i| i.name == r[0]) {
                Some(i) => i.columns.push(r[2].clone()),
                None => indexes.push(ddl::IndexDef { name: r[0].clone(), unique: r[1] == "0", columns: vec![r[2].clone()], constraint: false }),
            }
        }
        let mut fks: Vec<ddl::FkDef> = Vec::new();
        for r in self.strings_p(
            "SELECT k.CONSTRAINT_NAME, k.COLUMN_NAME, k.REFERENCED_TABLE_SCHEMA, k.REFERENCED_TABLE_NAME, k.REFERENCED_COLUMN_NAME, r.DELETE_RULE, r.UPDATE_RULE \
             FROM information_schema.KEY_COLUMN_USAGE k JOIN information_schema.REFERENTIAL_CONSTRAINTS r ON r.CONSTRAINT_SCHEMA = k.CONSTRAINT_SCHEMA AND r.CONSTRAINT_NAME = k.CONSTRAINT_NAME AND r.TABLE_NAME = k.TABLE_NAME \
             WHERE k.TABLE_SCHEMA = ? AND k.TABLE_NAME = ? AND k.REFERENCED_TABLE_NAME IS NOT NULL ORDER BY k.CONSTRAINT_NAME, k.ORDINAL_POSITION",
            &p,
        )? {
            match fks.iter_mut().find(|f| f.name == r[0]) {
                Some(f) => {
                    f.columns.push(r[1].clone());
                    f.ref_columns.push(r[4].clone());
                }
                None => fks.push(ddl::FkDef {
                    name: r[0].clone(),
                    columns: vec![r[1].clone()],
                    ref_schema: if r[2] == d.name { String::new() } else { r[2].clone() },
                    ref_table: r[3].clone(),
                    ref_columns: vec![r[4].clone()],
                    on_delete: r[5].clone(),
                    on_update: r[6].clone(),
                }),
            }
        }
        let opts = self.strings_p("SELECT COALESCE(ENGINE,''), COALESCE(TABLE_COLLATION,''), COALESCE(TABLE_COMMENT,'') FROM information_schema.TABLES WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ?", &p)?;
        let (engine, collation, comment) = opts.first().map(|r| (r[0].clone(), r[1].clone(), r[2].clone())).unwrap_or_default();
        let charset = collation.split('_').next().unwrap_or("").to_string();
        Ok(ddl::TableDef { db: d.name.clone(), name: t.name.clone(), columns, indexes, fks, engine, charset, collation, comment, ..Default::default() })
    }

    fn view_sql(&mut self, path: &[Seg]) -> DbResult<String> {
        let [d, _, v] = strip_dbs(path) else { return Err(t!("oggetto non valido").into()) };
        self.strings_p("SELECT VIEW_DEFINITION FROM information_schema.VIEWS WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ?", &[d.name.as_str(), v.name.as_str()])?
            .first()
            .map(|r| r[0].clone())
            .ok_or_else(|| t!("Vista non trovata").into())
    }

    /// KILL QUERY on a second connection: the statement stops, this connection stays open.
    fn canceller(&mut self) -> Option<Canceller> {
        let id = self.conn.connection_id();
        let opts = self.opts.clone();
        Some(std::sync::Arc::new(move || {
            let mut c = Conn::new(opts.clone()).map_err(|e| e.to_string())?;
            c.query_drop(format!("KILL QUERY {id}")).map_err(|e| e.to_string())
        }))
    }

    fn qualified(&self, path: &[Seg]) -> Option<String> {
        match strip_dbs(path) {
            [d, _, t] if t.kind == NodeKind::Table => Some(format!("{}.{}", quote_ident(DriverKind::MySql, &d.name), quote_ident(DriverKind::MySql, &t.name))),
            _ => None,
        }
    }

    fn exec_affected(&mut self, sql: &str) -> DbResult<u64> {
        self.conn.query_drop(sql).map_err(|e| e.to_string())?;
        Ok(self.conn.affected_rows())
    }

    /// Values as parameters of a prepared statement: no escaping at all, so the session's
    /// NO_BACKSLASH_ESCAPES can't change what is written.
    fn exec_params(&mut self, sql: &str, params: &[Option<String>]) -> DbResult<u64> {
        let values: Vec<Value> = params.iter().map(|v| v.as_ref().map(|s| Value::Bytes(s.as_bytes().to_vec())).unwrap_or(Value::NULL)).collect();
        let p = if values.is_empty() { ::mysql::Params::Empty } else { ::mysql::Params::Positional(values) };
        self.conn.exec_drop(sql, p).map_err(|e| e.to_string())?;
        Ok(self.conn.affected_rows())
    }

    fn tx_words(&self) -> (&'static str, &'static str, &'static str) {
        ("START TRANSACTION", "COMMIT", "ROLLBACK")
    }

    fn table_meta(&mut self, path: &[Seg]) -> DbResult<TableMeta> {
        let [d, _, t] = strip_dbs(path) else { return Err(t!("oggetto non valido").into()) };
        let (db, tn) = (lit(&d.name), lit(&t.name));
        let columns = self
            .strings(&format!(
                "SELECT column_name, column_type, is_nullable, column_key, extra, COALESCE(column_default,'') FROM information_schema.columns WHERE table_schema={db} AND table_name={tn} ORDER BY ordinal_position"
            ))?
            .into_iter()
            .map(|r| ColMeta {
                name: r[0].clone(),
                data_type: r[1].clone(),
                not_null: r[2] == "NO",
                pk: r[3] == "PRI",
                auto_inc: r[4].contains("auto_increment"),
                default: r[5].clone(),
            })
            .collect();
        let to_fk = |r: Vec<String>| FkMeta { table: r[0].clone(), column: r[1].clone(), ref_table: r[2].clone(), ref_column: r[3].clone() };
        let fks = self
            .strings(&format!(
                "SELECT table_name, column_name, referenced_table_name, referenced_column_name FROM information_schema.key_column_usage WHERE table_schema={db} AND table_name={tn} AND referenced_table_name IS NOT NULL"
            ))?
            .into_iter()
            .map(to_fk)
            .collect();
        let refs = self
            .strings(&format!(
                "SELECT table_name, column_name, referenced_table_name, referenced_column_name FROM information_schema.key_column_usage WHERE referenced_table_schema={db} AND referenced_table_name={tn}"
            ))?
            .into_iter()
            .map(to_fk)
            .collect();
        let indexes = self
            .strings(&format!(
                "SELECT index_name, GROUP_CONCAT(column_name ORDER BY seq_in_index) FROM information_schema.statistics WHERE table_schema={db} AND table_name={tn} GROUP BY index_name"
            ))?
            .into_iter()
            .map(|r| (r[0].clone(), r[1].clone()))
            .collect();
        let ddl = self
            .strings(&format!("SHOW CREATE TABLE {}.{}", quote_ident(DriverKind::MySql, &d.name), quote_ident(DriverKind::MySql, &t.name)))
            .ok()
            .and_then(|r| r.first().and_then(|x| x.get(1).cloned()))
            .unwrap_or_default();
        Ok(TableMeta {
            name: t.name.clone(),
            kind: if t.kind == NodeKind::View { "VIEW".into() } else { "TABLE".into() },
            columns,
            fks,
            refs,
            indexes,
            ddl,
        })
    }

    fn version(&mut self) -> String {
        self.strings("SELECT VERSION()")
            .ok()
            .and_then(|r| r.first().map(|x| x[0].clone()))
            .map(|v| if v.to_lowercase().contains("mariadb") { format!("MariaDB {v}") } else { format!("MySQL {v}") })
            .unwrap_or_else(|| "MySQL".into())
    }

    fn children(&mut self, path: &[Seg]) -> DbResult<Vec<NodeInfo>> {
        if path.is_empty() {
            return Ok(server_folders());
        }
        if let [f] = path {
            match (f.kind, f.name.as_str()) {
                (NodeKind::Folder, "users") => {
                    return Ok(self
                        .strings("SELECT user, host FROM mysql.user ORDER BY user, host")?
                        .into_iter()
                        .map(|r| NodeInfo::node(NodeKind::Info, format!("{}@{}", r[0], r[1]), "", true))
                        .collect());
                }
                (NodeKind::Folder, "admin") => return Ok(vec![info_node("sessions", || t!("Sessioni"))]),
                (NodeKind::Folder, "sysinfo") => {
                    return Ok(vec![
                        info_node("session_status", || t!("Stato della sessione")),
                        info_node("status", || t!("Stato globale")),
                        info_node("session_variables", || t!("Variabili della sessione")),
                        info_node("variables", || t!("Variabili globali")),
                        info_node("engines", || t!("Motori di archiviazione")),
                        info_node("charsets", || t!("Set di caratteri")),
                        info_node("privileges", || t!("Privilegi degli utenti")),
                        info_node("plugins", || t!("Plugin")),
                    ]);
                }
                _ => {}
            }
        }
        // "Databases > db > …" works like the old paths that started at the database
        let path = strip_dbs(path);
        match path {
            [] => {
                if !self.show_all && !self.database.is_empty() {
                    return Ok(vec![NodeInfo::node(NodeKind::Database, self.database.clone(), "", false)]);
                }
                Ok(self.strings("SHOW DATABASES")?.into_iter().map(|r| NodeInfo::node(NodeKind::Database, r[0].clone(), "", false)).collect())
            }
            [d] if d.kind == NodeKind::Database => Ok(vec![
                NodeInfo::folder("tables", || t!("Tabelle")),
                NodeInfo::folder("views", || t!("Viste")),
                NodeInfo::folder("procedures", || t!("Procedure")),
                NodeInfo::folder("triggers", || t!("Trigger")),
            ]),
            [d, f] if f.kind == NodeKind::Folder => {
                let db = lit(&d.name);
                let (sql, kind, leaf) = match f.name.as_str() {
                    "tables" => (format!("SELECT table_name, COALESCE(table_rows,'') FROM information_schema.tables WHERE table_schema={db} AND table_type='BASE TABLE' ORDER BY 1"), NodeKind::Table, false),
                    "views" => (format!("SELECT table_name, '' FROM information_schema.views WHERE table_schema={db} ORDER BY 1"), NodeKind::View, false),
                    "procedures" => (format!("SELECT routine_name, routine_type FROM information_schema.routines WHERE routine_schema={db} ORDER BY 1"), NodeKind::Info, true),
                    _ => (format!("SELECT trigger_name, event_object_table FROM information_schema.triggers WHERE trigger_schema={db} ORDER BY 1"), NodeKind::Trigger, true),
                };
                Ok(self
                    .strings(&sql)?
                    .into_iter()
                    .map(|r| {
                        let detail = if kind == NodeKind::Table && !r[1].is_empty() { Label::Rows(r[1].clone()) } else { r[1].clone().into() };
                        NodeInfo::node(kind, r[0].clone(), detail, leaf)
                    })
                    .collect())
            }
            [d, _, t] => {
                let rows = self.strings(&format!(
                    "SELECT column_name, column_type, is_nullable, column_key FROM information_schema.columns WHERE table_schema={} AND table_name={} ORDER BY ordinal_position",
                    lit(&d.name),
                    lit(&t.name)
                ))?;
                Ok(rows
                    .into_iter()
                    .map(|r| {
                        let mut d = r[1].clone();
                        if r[3] == "PRI" {
                            d.push_str(" · PK");
                        }
                        if r[2] == "NO" {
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
        for s in split_sql(text) {
            out.extend(self.run(&s, max_rows)?);
        }
        Ok(out)
    }

    fn open_object(&mut self, path: &[Seg], filter: &str, max_rows: usize) -> DbResult<ResultSet> {
        let [d, _, t] = strip_dbs(path) else { return Err(t!("oggetto non valido").into()) };
        let q = format!("{}.{}", quote_ident(DriverKind::MySql, &d.name), quote_ident(DriverKind::MySql, &t.name));
        let mut r = self.run(&select_sql(DriverKind::MySql, &q, filter, max_rows + 1), max_rows)?.remove(0);
        r.title = t.name.clone();
        Ok(r)
    }

    fn describe(&mut self, path: &[Seg]) -> DbResult<Vec<(String, String)>> {
        if let [d, _, t] = strip_dbs(path) {
            let rows = self.strings(&format!(
                "SELECT engine, COALESCE(table_rows,''), COALESCE(ROUND((data_length+index_length)/1024),''), COALESCE(table_collation,''), COALESCE(create_time,'') FROM information_schema.tables WHERE table_schema={} AND table_name={}",
                lit(&d.name),
                lit(&t.name)
            ))?;
            if let Some(r) = rows.first() {
                return Ok(vec![
                    ("Database".into(), d.name.clone()),
                    (t!("Nome").into(), t.name.clone()),
                    ("Engine".into(), r[0].clone()),
                    (t!("Righe (stima)").into(), r[1].clone()),
                    (t!("Dimensione").into(), format!("{} KB", r[2])),
                    ("Collation".into(), r[3].clone()),
                    (t!("Creata").into(), r[4].clone()),
                ]);
            }
        }
        Ok(vec![])
    }
}

#[cfg(test)]
mod plain_tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::mpsc;

    const USER: &str = "utente_prova";

    /// A MySQL server that doesn't offer TLS (or that someone on the network made look so): it
    /// greets, then reports what each connection sent after the greeting.
    fn server_without_tls() -> (u16, mpsc::Receiver<Vec<u8>>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || loop {
            let Ok((mut s, _)) = l.accept() else { return };
            // protocol 10, no CLIENT_SSL (0x0800) among the capabilities
            let caps: u32 = 0x0001 | 0x0004 | 0x0008 | 0x0200 | 0x2000 | 0x8000 | 0x0008_0000;
            let mut g = vec![10];
            g.extend_from_slice(b"8.4.0-prova\0");
            g.extend_from_slice(&7u32.to_le_bytes());
            g.extend_from_slice(b"abcdefgh\0");
            g.extend_from_slice(&(caps as u16).to_le_bytes());
            g.push(45);
            g.extend_from_slice(&2u16.to_le_bytes());
            g.extend_from_slice(&((caps >> 16) as u16).to_le_bytes());
            g.push(21);
            g.extend_from_slice(&[0u8; 10]);
            g.extend_from_slice(b"ijklmnopqrst\0mysql_native_password\0");
            let mut p = vec![g.len() as u8, (g.len() >> 8) as u8, 0, 0];
            p.extend_from_slice(&g);
            s.write_all(&p).unwrap();
            s.set_read_timeout(Some(Duration::from_millis(400))).unwrap();
            let mut got = Vec::new();
            let mut b = [0u8; 512];
            while let Ok(n) = s.read(&mut b) {
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&b[..n]);
            }
            if tx.send(got).is_err() {
                return;
            }
        });
        (port, rx)
    }

    fn cfg(port: u16, ssl: &str) -> ConnectionConfig {
        ConnectionConfig {
            kind: DriverKind::MySql,
            host: "127.0.0.1".into(),
            port,
            user: USER.into(),
            password: "Segreta-di-prova".into(),
            ssl_mode: ssl.into(),
            connect_timeout_ms: 3000,
            ..Default::default()
        }
    }

    fn has_user(b: &[u8]) -> bool {
        b.windows(USER.len()).any(|w| w == USER.as_bytes())
    }

    /// "Se disponibile" towards another computer with no TLS: asked first, nothing of the login
    /// leaves (at most the driver's COM_QUIT). After "Continua questa volta", or towards this
    /// computer, it goes on in clear as before.
    #[test]
    fn prefer_asks_before_going_on_in_clear() {
        let (port, seen) = server_without_tls();
        let e = MySession::open_as(&cfg(port, "prefer"), true).err().expect("asked");
        assert!(e.starts_with(super::super::PLAIN_ASK), "{e}");
        let sent = seen.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(sent.is_empty() || sent == [1, 0, 0, 0, 1], "only COM_QUIT: {sent:?}");
        assert!(seen.recv_timeout(Duration::from_millis(800)).is_err(), "no second connection in clear");
        // accepted for this session: the login goes (here the fake server only reads it)
        let mut once = cfg(port, "prefer");
        once.plain_once = true;
        let _ = MySession::open_as(&once, true);
        let _ = seen.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(has_user(&seen.recv_timeout(Duration::from_secs(5)).unwrap()), "the second attempt logs in");
        // this computer: as before, without asking
        let _ = MySession::open_as(&cfg(port, "prefer"), false);
        let _ = seen.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(has_user(&seen.recv_timeout(Duration::from_secs(5)).unwrap()));
        // "Disattivata" is the person's choice: in clear at once
        let _ = MySession::open_as(&cfg(port, "disable"), true);
        assert!(has_user(&seen.recv_timeout(Duration::from_secs(5)).unwrap()));
        // "Obbligatoria": never in clear
        let e = MySession::open_as(&cfg(port, "require"), true).err().unwrap();
        assert!(!e.contains(super::super::PLAIN_ASK), "{e}");
        assert!(!has_user(&seen.recv_timeout(Duration::from_secs(5)).unwrap()));
    }

    #[test]
    fn which_servers_are_another_computer() {
        let c = |host: &str| ConnectionConfig { kind: DriverKind::MySql, host: host.into(), ..Default::default() };
        for h in ["localhost", "127.0.0.1", "127.0.1.1", "::1", "[::1]", "LOCALHOST"] {
            assert!(!is_remote(&c(h)), "{h}");
        }
        for h in ["db.example.test", "192.168.1.20", "10.0.0.5", "::ffff:10.0.0.5"] {
            assert!(is_remote(&c(h)), "{h}");
        }
        let mut t = c("db.example.test");
        t.ssh.enabled = true;
        t.ssh.host = "ssh.example.test".into();
        assert!(!is_remote(&t), "through the SSH tunnel");
        let url = |u: &str| ConnectionConfig { kind: DriverKind::MySql, use_url: true, url: u.into(), ..Default::default() };
        assert!(!is_remote(&url("mysql://u@127.0.0.1:3306/db")));
        assert!(is_remote(&url("jdbc:mariadb://db.example.test/db")));
    }

    /// A server public key file that isn't there: said plainly, before connecting.
    #[test]
    fn server_key_file_must_exist() {
        let mut c = cfg(1, "disable");
        c.server_key_file = std::env::temp_dir().join("dbnova-manca-chiave.pem").to_string_lossy().into();
        let e = MySession::open_as(&c, true).err().unwrap();
        assert!(e.starts_with("File della chiave pubblica del server"), "{e}");
    }
}
