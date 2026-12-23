use super::sqlite::short_title;
use super::*;
use ::postgres::{Client, Config, NoTls, SimpleQueryMessage};
use std::time::Duration;

/// PostgreSQL keeps one connection per database (a connection can only see its own database),
/// opened the first time that database is expanded in the navigator.
pub struct PgSession {
    clients: std::collections::HashMap<String, Client>,
    /// the database the next statement runs on
    cur: String,
    /// the database of the connection settings (the SQL editor runs here)
    database: String,
    cfg: ConnectionConfig,
    /// the SSL mode that worked for the first connection
    ssl: String,
    /// server_version_num, e.g. 90600 or 170002
    version_num: i64,
    /// "prefer" ended up without encryption
    plain: bool,
}

/// The same settings, connecting to the SSH tunnel's local address: the host name stays (TLS
/// checks the certificate against it), `hostaddr` and the port are the tunnel's.
fn through_tunnel(c: &Config, via: std::net::SocketAddr) -> Config {
    let mut n = Config::new();
    let host = match c.get_hosts().first() {
        Some(::postgres::config::Host::Tcp(h)) => h.clone(),
        _ => "localhost".to_string(),
    };
    n.host(&host).hostaddr(via.ip()).port(via.port());
    if let Some(u) = c.get_user() {
        n.user(u);
    }
    if let Some(p) = c.get_password() {
        n.password(p);
    }
    if let Some(d) = c.get_dbname() {
        n.dbname(d);
    }
    if let Some(o) = c.get_options() {
        n.options(o);
    }
    if let Some(a) = c.get_application_name() {
        n.application_name(a);
    }
    if let Some(t) = c.get_connect_timeout() {
        n.connect_timeout(*t);
    }
    n.ssl_mode(c.get_ssl_mode());
    n.channel_binding(c.get_channel_binding());
    n
}

/// The server is another computer: some host isn't this one as written (localhost, 127.x, ::1,
/// a Unix socket), and the connection doesn't go through the SSH tunnel.
fn is_remote(cfg: &ConnectionConfig) -> bool {
    if cfg.via.is_some() || cfg.uses_tunnel() {
        return false;
    }
    match PgSession::base_config(cfg) {
        Ok(c) => c.get_hosts().iter().any(|h| matches!(h, ::postgres::config::Host::Tcp(h) if !super::net::is_loopback_host(h))),
        Err(_) => true,
    }
}

/// The encrypted attempt failed for a TLS reason (no TLS on the server, a broken handshake), not
/// because of the certificate (that has its own window).
pub fn tls_failed(e: &str) -> bool {
    let l = e.to_lowercase();
    !super::tls::is_cert_error(e) && (l.contains("tls") || l.contains("ssl"))
}

impl PgSession {
    pub fn open(cfg: &ConnectionConfig) -> DbResult<Self> {
        Self::open_as(cfg, is_remote(cfg))
    }

    /// `remote`: "Se disponibile" towards another computer only tries the encrypted connection
    /// (the password is never sent before TLS is up) and never retries in clear by itself: the
    /// person is asked first (`PLAIN_ASK`). After "Continua questa volta", and towards this
    /// computer, it goes on in clear as before.
    fn open_as(cfg: &ConnectionConfig, remote: bool) -> DbResult<Self> {
        let strict = remote && cfg.ssl_mode == "prefer" && !cfg.plain_once && cfg.cert_sha256.is_none();
        // the databases opened later in the session use the same mode: never in clear either
        let mut ssl = if strict { "require".to_string() } else { cfg.ssl_mode.clone() };
        let first = Self::connect(cfg, &ssl, None);
        let (client, database) = match first {
            Err(e) if strict && tls_failed(&e) => return Err(super::plain_ask_error(&e)),
            // "prefer": if the encrypted attempt fails for a TLS reason, try once in clear — but
            // never because of the certificate (that is asked to the person, not skipped)
            Err(e) if cfg.ssl_mode == "prefer" && tls_failed(&e) && cfg.cert_sha256.is_none() => {
                ssl = "disable".into();
                Self::connect(cfg, "disable", None)?
            }
            r => r?,
        };
        let mut s = Self {
            clients: [(database.clone(), client)].into_iter().collect(),
            cur: database.clone(),
            database,
            cfg: cfg.clone(),
            ssl,
            version_num: 0,
            plain: false,
        };
        s.version_num = s
            .strings("SHOW server_version_num")
            .ok()
            .and_then(|r| r.first().and_then(|x| x[0].parse().ok()))
            .unwrap_or(80000);
        // "prefer": did it end up in clear? (after a TLS failure, or a server without TLS)
        s.plain = cfg.ssl_mode == "prefer"
            && (s.ssl == "disable"
                || (s.version_num >= 90500 && s.strings("SELECT ssl::text FROM pg_stat_ssl WHERE pid = pg_backend_pid()").ok().and_then(|r| r.first().map(|x| x[0] == "false")).unwrap_or(false)));
        Ok(s)
    }

    fn cl(&mut self) -> &mut Client {
        self.clients.get_mut(&self.cur).expect("connessione al database corrente") // i18n:ok (never shown)
    }

    /// Switches to a database, connecting to it the first time.
    fn use_db(&mut self, db: &str) -> DbResult<()> {
        if !self.clients.contains_key(db) {
            let (c, _) = Self::connect(&self.cfg, &self.ssl, Some(db))?;
            self.clients.insert(db.to_string(), c);
        }
        self.cur = db.to_string();
        Ok(())
    }

    /// Paths under "Databases > <db>" switch to that database and lose the prefix;
    /// other paths run on the connection's own database.
    fn route<'a>(&mut self, path: &'a [Seg]) -> DbResult<&'a [Seg]> {
        if let Some((db, rest)) = split_db(path) {
            self.use_db(db)?;
            return Ok(rest);
        }
        let d = self.database.clone();
        self.use_db(&d)?;
        Ok(path)
    }

    /// The connection's settings as the driver reads them (address, user, password, database).
    fn base_config(cfg: &ConnectionConfig) -> DbResult<Config> {
        Ok(if cfg.use_url {
            cfg.url.trim().trim_start_matches("jdbc:").parse().map_err(|e: ::postgres::Error| e.to_string())?
        } else {
            let mut c = Config::new();
            c.host(&cfg.host).port(if cfg.port == 0 { 5432 } else { cfg.port });
            if !cfg.user.is_empty() {
                c.user(&cfg.user);
            }
            if !cfg.password.is_empty() {
                c.password(&cfg.password);
            }
            if !cfg.database.is_empty() {
                c.dbname(&cfg.database);
            }
            c
        })
    }

    fn connect(cfg: &ConnectionConfig, ssl: &str, db: Option<&str>) -> DbResult<(Client, String)> {
        let mut c = Self::base_config(cfg)?;
        if let Some(d) = db {
            c.dbname(d);
        }
        c.connect_timeout(Duration::from_millis(cfg.connect_timeout_ms));
        // through the SSH tunnel: connect to its local port, the server's name stays for TLS
        if let Some(v) = cfg.via {
            c = through_tunnel(&c, v);
        }
        // "localhost": the address that answers (IPv4 or IPv6); the name stays for TLS
        let local = match c.get_hosts() {
            _ if cfg.via.is_some() => None,
            [::postgres::config::Host::Tcp(h)] if super::net::is_localhost(h) => Some(h.clone()),
            _ => None,
        };
        if let Some(h) = local {
            let port = c.get_ports().first().copied().unwrap_or(5432);
            if let Some(ip) = super::net::local_ip(&h, port)? {
                c.hostaddr(ip);
            }
        }
        // no application_name: servers before 9.0 refuse unknown start-up settings
        let mut client = if ssl == "disable" && cfg.cert_sha256.is_none() {
            c.ssl_mode(::postgres::config::SslMode::Disable);
            c.connect(NoTls).map_err(|e| pretty_err(&e))?
        } else if cfg.cert_sha256.is_some() {
            // "Fidati di questo certificato": only that certificate, on an encrypted connection
            c.ssl_mode(::postgres::config::SslMode::Require);
            let tls = super::tls::PgRustls { config: std::sync::Arc::new(super::tls::client_config(cfg)?) };
            c.connect(tls).map_err(|e| pretty_err(&e))?
        } else {
            c.ssl_mode(if ssl == "require" { ::postgres::config::SslMode::Require } else { ::postgres::config::SslMode::Prefer });
            let tls = super::tls::native_connector(cfg)?;
            c.connect(postgres_native_tls::MakeTlsConnector::new(tls)).map_err(|e| pretty_err(&e))?
        };
        let _ = client.simple_query("SET application_name = 'dbnova'");
        // a backslash never escapes anything in '...' (a database owner can turn this off)
        let _ = client.simple_query("SET standard_conforming_strings = on");
        if cfg.read_only {
            let _ = client.simple_query("SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY");
        }
        let user = if cfg.user.is_empty() { "postgres".to_string() } else { cfg.user.clone() };
        let database = c.get_dbname().map(|s| s.to_string()).unwrap_or(user);
        Ok((client, database))
    }

    fn strings(&mut self, sql: &str) -> DbResult<Vec<Vec<String>>> {
        let msgs = self.cl().simple_query(sql).map_err(|e| pretty_err(&e))?;
        let mut out = Vec::new();
        for m in msgs {
            if let SimpleQueryMessage::Row(r) = m {
                out.push((0..r.len()).map(|i| r.get(i).unwrap_or("").to_string()).collect());
            }
        }
        Ok(out)
    }

    /// A catalog query with names passed as $1, $2… (every column must be cast to text).
    fn strings_p(&mut self, sql: &str, params: &[&str]) -> DbResult<Vec<Vec<String>>> {
        let p: Vec<TextParam> = params.iter().map(|s| TextParam(Some(s))).collect();
        let refs: Vec<&(dyn ::postgres::types::ToSql + Sync)> = p.iter().map(|x| x as &(dyn ::postgres::types::ToSql + Sync)).collect();
        let rows = self.cl().query(sql, &refs).map_err(|e| pretty_err(&e))?;
        Ok(rows.iter().map(|r| (0..r.len()).map(|i| r.try_get::<_, Option<String>>(i).ok().flatten().unwrap_or_default()).collect()).collect())
    }

    fn run_one(&mut self, sql: &str, max_rows: usize) -> DbResult<ResultSet> {
        let t = Instant::now();
        let msgs = self.cl().simple_query(sql).map_err(|e| pretty_err(&e))?;
        let mut rs = ResultSet { title: short_title(sql), ..Default::default() };
        let mut saw_rows = false;
        for m in msgs {
            match m {
                SimpleQueryMessage::RowDescription(cols) => {
                    saw_rows = true;
                    rs.columns = cols.iter().map(|c| c.name().to_string()).collect();
                }
                SimpleQueryMessage::Row(r) => {
                    saw_rows = true;
                    if rs.columns.is_empty() {
                        rs.columns = r.columns().iter().map(|c| c.name().to_string()).collect();
                    }
                    if rs.rows.len() >= max_rows {
                        rs.truncated = true;
                        continue;
                    }
                    rs.rows.push((0..r.len()).map(|i| r.get(i).map(|s| s.to_string())).collect());
                }
                SimpleQueryMessage::CommandComplete(n) => {
                    if !saw_rows {
                        rs.affected = Some(n);
                        rs.message = Some(tf!("{comando} — righe: {n}", comando = first_keyword(sql), n = n));
                    }
                }
                _ => {}
            }
        }
        rs.elapsed_ms = t.elapsed().as_millis();
        Ok(rs)
    }
}

fn pretty_err(e: &::postgres::Error) -> String {
    if let Some(db) = e.as_db_error() {
        format!("{}: {}", db.severity(), db.message())
    } else {
        let mut s = e.to_string();
        let mut src = std::error::Error::source(e);
        while let Some(x) = src {
            s.push_str(&format!("\n{x}"));
            src = x.source();
        }
        s
    }
}

/// A value sent as a parameter in text form: the server reads it as the column's type (like a
/// literal), but it can never end the statement early, whatever it contains.
#[derive(Debug)]
pub struct TextParam<'a>(pub Option<&'a str>);

impl ::postgres::types::ToSql for TextParam<'_> {
    fn to_sql(&self, _ty: &::postgres::types::Type, out: &mut bytes::BytesMut) -> Result<::postgres::types::IsNull, Box<dyn std::error::Error + Sync + Send>> {
        match self.0 {
            Some(s) => {
                out.extend_from_slice(s.as_bytes());
                Ok(::postgres::types::IsNull::No)
            }
            None => Ok(::postgres::types::IsNull::Yes),
        }
    }
    fn accepts(_: &::postgres::types::Type) -> bool {
        true
    }
    fn encode_format(&self, _: &::postgres::types::Type) -> ::postgres::types::Format {
        ::postgres::types::Format::Text
    }
    ::postgres::types::to_sql_checked!();
}

impl Session for PgSession {
    fn kind(&self) -> DriverKind {
        DriverKind::Postgres
    }

    fn plain_fallback(&self) -> bool {
        self.plain
    }

    fn dialect(&mut self) -> ddl::Dialect {
        let v = self.version_num;
        // 90624 → 9.6.24; 170002 → 17.0.2
        let version = if v >= 100000 { ((v / 10000) as u32, 0, (v % 10000) as u32) } else { ((v / 10000) as u32, (v / 100 % 100) as u32, (v % 100) as u32) };
        ddl::Dialect { kind: DriverKind::Postgres, version, mariadb: false }
    }

    fn enter(&mut self, path: &[Seg]) -> DbResult<()> {
        self.route(path).map(|_| ())
    }

    fn table_def(&mut self, path: &[Seg]) -> DbResult<ddl::TableDef> {
        let rest = self.route(path)?.to_vec();
        let [s, _, t] = rest.as_slice() else { return Err(t!("oggetto non valido").into()) };
        let oid = self
            .strings_p("SELECT c.oid::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = $1 AND c.relname = $2", &[s.name.as_str(), t.name.as_str()])?
            .first()
            .map(|r| r[0].clone())
            .ok_or(t!("Tabella non trovata"))?;
        let o = [oid.as_str()];
        let identity = if self.version_num >= 100000 { "(a.attidentity <> '')" } else { "false" };
        let cols = self.strings_p(
            &format!(
                "SELECT a.attname::text, format_type(a.atttypid, a.atttypmod)::text, a.attnotnull::text, COALESCE(pg_get_expr(d.adbin, d.adrelid), '')::text, {identity}::text, COALESCE(col_description(a.attrelid, a.attnum), '')::text \
                 FROM pg_attribute a LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
                 WHERE a.attrelid = $1::text::oid AND a.attnum > 0 AND NOT a.attisdropped ORDER BY a.attnum"
            ),
            &o,
        )?;
        let pk = self.strings_p(
            "SELECT con.conname::text, a.attname::text FROM pg_constraint con JOIN LATERAL unnest(con.conkey) WITH ORDINALITY k(attnum, ord) ON true \
             JOIN pg_attribute a ON a.attrelid = con.conrelid AND a.attnum = k.attnum WHERE con.conrelid = $1::text::oid AND con.contype = 'p' ORDER BY k.ord",
            &o,
        )?;
        let pk_cols: Vec<String> = pk.iter().map(|r| r[1].clone()).collect();
        let columns = cols
            .into_iter()
            .map(|r| {
                let serial = r[3].starts_with("nextval(");
                ddl::ColumnDef {
                    pk: pk_cols.contains(&r[0]),
                    orig: Some(r[0].clone()),
                    data_type: r[1].clone(),
                    not_null: r[2] == "true",
                    auto_inc: r[4] == "true" || serial,
                    default: if r[4] == "true" { String::new() } else { r[3].clone() },
                    comment: r[5].clone(),
                    name: r[0].clone(),
                }
            })
            .collect();
        let sep = '\u{1}';
        let indexes = self
            .strings_p(
                "SELECT i.relname::text, ix.indisunique::text, (SELECT string_agg(a.attname, chr(1) ORDER BY k.ord) FROM unnest(ix.indkey::int2[]) WITH ORDINALITY k(attnum, ord) \
                 JOIN pg_attribute a ON a.attrelid = ix.indrelid AND a.attnum = k.attnum)::text, (con.oid IS NOT NULL)::text, (SELECT count(*) FROM unnest(ix.indkey::int2[]) z WHERE z = 0)::text \
                 FROM pg_index ix JOIN pg_class i ON i.oid = ix.indexrelid LEFT JOIN pg_constraint con ON con.conindid = ix.indexrelid AND con.contype = 'u' \
                 WHERE ix.indrelid = $1::text::oid AND NOT ix.indisprimary ORDER BY i.relname",
                &o,
            )?
            .into_iter()
            // expression indexes can't be shown as a list of columns: left as they are
            .filter(|r| r[4] == "0" && !r[2].is_empty())
            .map(|r| ddl::IndexDef { name: r[0].clone(), unique: r[1] == "true", columns: r[2].split(sep).map(str::to_string).collect(), constraint: r[3] == "true" })
            .collect();
        let rule = |c: &str| match c {
            "c" => "CASCADE",
            "n" => "SET NULL",
            "d" => "SET DEFAULT",
            "r" => "RESTRICT",
            _ => "",
        };
        let fks = self
            .strings_p(
                "SELECT con.conname::text, (SELECT string_agg(a.attname, chr(1) ORDER BY k.ord) FROM unnest(con.conkey) WITH ORDINALITY k(attnum, ord) JOIN pg_attribute a ON a.attrelid = con.conrelid AND a.attnum = k.attnum)::text, \
                 rn.nspname::text, rc.relname::text, (SELECT string_agg(a.attname, chr(1) ORDER BY k.ord) FROM unnest(con.confkey) WITH ORDINALITY k(attnum, ord) JOIN pg_attribute a ON a.attrelid = con.confrelid AND a.attnum = k.attnum)::text, \
                 con.confdeltype::text, con.confupdtype::text \
                 FROM pg_constraint con JOIN pg_class rc ON rc.oid = con.confrelid JOIN pg_namespace rn ON rn.oid = rc.relnamespace WHERE con.conrelid = $1::text::oid AND con.contype = 'f' ORDER BY con.conname",
                &o,
            )?
            .into_iter()
            .map(|r| ddl::FkDef {
                name: r[0].clone(),
                columns: r[1].split(sep).map(str::to_string).collect(),
                ref_schema: if r[2] == s.name { String::new() } else { r[2].clone() },
                ref_table: r[3].clone(),
                ref_columns: r[4].split(sep).map(str::to_string).collect(),
                on_delete: rule(&r[5]).into(),
                on_update: rule(&r[6]).into(),
            })
            .collect();
        let comment = self.strings_p("SELECT COALESCE(obj_description($1::text::oid, 'pg_class'), '')::text", &o)?.first().map(|r| r[0].clone()).unwrap_or_default();
        Ok(ddl::TableDef {
            schema: s.name.clone(),
            name: t.name.clone(),
            columns,
            indexes,
            fks,
            comment,
            pk_name: pk.first().map(|r| r[0].clone()).unwrap_or_default(),
            ..Default::default()
        })
    }

    fn view_sql(&mut self, path: &[Seg]) -> DbResult<String> {
        let rest = self.route(path)?.to_vec();
        let [s, _, v] = rest.as_slice() else { return Err(t!("oggetto non valido").into()) };
        self.strings_p("SELECT pg_get_viewdef(c.oid, true)::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = $1 AND c.relname = $2", &[s.name.as_str(), v.name.as_str()])?
            .first()
            .map(|r| r[0].clone())
            .ok_or_else(|| t!("Vista non trovata").into())
    }

    /// A PostgreSQL cancel request, sent on a separate connection, to each of this session's
    /// connections (one per database; an idle one ignores it).
    fn canceller(&mut self) -> Option<Canceller> {
        let tokens: Vec<::postgres::CancelToken> = self.clients.values().map(|c| c.cancel_token()).collect();
        let ssl = self.ssl.clone();
        let cfg = self.cfg.clone();
        Some(std::sync::Arc::new(move || {
            let mut last = Ok(());
            for t in &tokens {
                let r = if cfg.cert_sha256.is_some() {
                    let tls = super::tls::PgRustls { config: std::sync::Arc::new(super::tls::client_config(&cfg)?) };
                    t.cancel_query(tls).map_err(|e| pretty_err(&e))
                } else if ssl == "disable" {
                    t.cancel_query(NoTls).map_err(|e| pretty_err(&e))
                } else {
                    t.cancel_query(postgres_native_tls::MakeTlsConnector::new(super::tls::native_connector(&cfg)?)).map_err(|e| pretty_err(&e))
                };
                if r.is_err() {
                    last = r;
                }
            }
            last
        }))
    }

    fn qualified(&self, path: &[Seg]) -> Option<String> {
        match split_db(path).map(|x| x.1).unwrap_or(path) {
            [s, _, t] if t.kind == NodeKind::Table => {
                Some(format!("{}.{}", quote_ident(DriverKind::Postgres, &s.name), quote_ident(DriverKind::Postgres, &t.name)))
            }
            _ => None,
        }
    }

    fn exec_affected(&mut self, sql: &str) -> DbResult<u64> {
        self.cl().execute(sql, &[]).map_err(|e| pretty_err(&e))
    }

    fn exec_params(&mut self, sql: &str, params: &[Option<String>]) -> DbResult<u64> {
        let p: Vec<TextParam> = params.iter().map(|v| TextParam(v.as_deref())).collect();
        let refs: Vec<&(dyn ::postgres::types::ToSql + Sync)> = p.iter().map(|x| x as &(dyn ::postgres::types::ToSql + Sync)).collect();
        self.cl().execute(sql, &refs).map_err(|e| pretty_err(&e))
    }

    fn table_meta(&mut self, path: &[Seg]) -> DbResult<TableMeta> {
        let path = self.route(path)?.to_vec();
        let [s, _, t] = path.as_slice() else { return Err(t!("oggetto non valido").into()) };
        // names travel as parameters ($1 schema, $2 table), never inside the SQL text
        let names = [s.name.as_str(), t.name.as_str()];
        let pks: Vec<String> = self
            .strings_p(
                "SELECT kcu.column_name::text FROM information_schema.table_constraints tc JOIN information_schema.key_column_usage kcu ON tc.constraint_name=kcu.constraint_name AND tc.table_schema=kcu.table_schema WHERE tc.constraint_type='PRIMARY KEY' AND tc.table_schema=$1 AND tc.table_name=$2",
                &names,
            )?
            .into_iter()
            .map(|r| r[0].clone())
            .collect();
        // is_identity exists from PostgreSQL 10
        let identity = if self.version_num >= 100000 { "COALESCE(is_identity,'NO')::text" } else { "'NO'::text" };
        let columns = self
            .strings_p(
                &format!(
                    "SELECT column_name::text, data_type::text, is_nullable::text, COALESCE(column_default,'')::text, {identity} FROM information_schema.columns WHERE table_schema=$1 AND table_name=$2 ORDER BY ordinal_position"
                ),
                &names,
            )?
            .into_iter()
            .map(|r| ColMeta {
                pk: pks.contains(&r[0]),
                auto_inc: r[3].starts_with("nextval") || r[4] == "YES",
                name: r[0].clone(),
                data_type: r[1].clone(),
                not_null: r[2] == "NO",
                default: r[3].clone(),
            })
            .collect();
        let fk_sql = |cond: &str| {
            format!(
                "SELECT tc.table_name::text, kcu.column_name::text, ccu.table_name::text, ccu.column_name::text FROM information_schema.table_constraints tc JOIN information_schema.key_column_usage kcu ON tc.constraint_name=kcu.constraint_name AND tc.table_schema=kcu.table_schema JOIN information_schema.constraint_column_usage ccu ON ccu.constraint_name=tc.constraint_name AND ccu.constraint_schema=tc.table_schema WHERE tc.constraint_type='FOREIGN KEY' AND tc.table_schema=$1 AND {cond}"
            )
        };
        let to_fk = |r: Vec<String>| FkMeta { table: r[0].clone(), column: r[1].clone(), ref_table: r[2].clone(), ref_column: r[3].clone() };
        let fks = self.strings_p(&fk_sql("tc.table_name=$2"), &names)?.into_iter().map(to_fk).collect();
        let refs = self.strings_p(&fk_sql("ccu.table_name=$2"), &names)?.into_iter().map(to_fk).collect();
        let indexes = self
            .strings_p("SELECT indexname::text, indexdef::text FROM pg_indexes WHERE schemaname=$1 AND tablename=$2", &names)?
            .into_iter()
            .map(|r| (r[0].clone(), r[1].clone()))
            .collect();
        Ok(TableMeta {
            name: t.name.clone(),
            kind: if t.kind == NodeKind::View { "VIEW".into() } else { "TABLE".into() },
            columns,
            fks,
            refs,
            indexes,
            ddl: String::new(),
        })
    }

    fn version(&mut self) -> String {
        self.strings("SHOW server_version")
            .ok()
            .and_then(|r| r.first().map(|x| format!("PostgreSQL {}", x[0])))
            .unwrap_or_else(|| "PostgreSQL".into())
    }

    fn children(&mut self, path: &[Seg]) -> DbResult<Vec<NodeInfo>> {
        match path {
            [] => Ok(server_folders()),
            [f] if f.kind == NodeKind::Folder => {
                let d = self.database.clone();
                self.use_db(&d)?;
                match f.name.as_str() {
                    "databases" => Ok(self
                        .strings("SELECT datname, pg_size_pretty(pg_database_size(datname)) FROM pg_database WHERE NOT datistemplate AND datallowconn ORDER BY 1")?
                        .into_iter()
                        .map(|r| NodeInfo::node(NodeKind::Database, r[0].clone(), r[1].clone(), false))
                        .collect()),
                    "users" => Ok(self
                        .strings("SELECT rolname, CASE WHEN rolsuper THEN 'superuser' WHEN rolcanlogin THEN 'login' ELSE 'role' END FROM pg_roles WHERE rolname NOT LIKE 'pg\\_%' ORDER BY 1")?
                        .into_iter()
                        .map(|r| NodeInfo::node(NodeKind::Info, r[0].clone(), if r[1] == "role" { Label::Own(|| t!("ruolo")) } else { r[1].clone().into() }, true))
                        .collect()),
                    "admin" => Ok(vec![info_node("sessions", || t!("Sessioni")), info_node("locks", || t!("Lock"))]),
                    "sysinfo" => Ok(vec![
                        info_node("settings", || t!("Impostazioni del server")),
                        info_node("db_stats", || t!("Statistiche dei database")),
                        info_node("extensions", || t!("Estensioni")),
                        info_node("privileges", || t!("Privilegi degli utenti")),
                    ]),
                    _ => Ok(vec![]),
                }
            }
            _ => {
                let rest = self.route(path)?.to_vec();
                self.children_in(&rest)
            }
        }
    }

    fn admin(&mut self, sql: &str) -> DbResult<String> {
        // CREATE / DROP DATABASE run outside a transaction, from the connection's own database;
        // the other databases' connections are closed so a DROP isn't blocked by ourselves
        let d = self.database.clone();
        self.clients.retain(|k, _| *k == d);
        self.use_db(&d)?;
        for s in split_sql(sql) {
            self.run_one(&s, 10)?;
        }
        Ok(t!("Fatto").into())
    }

    fn execute(&mut self, text: &str, max_rows: usize) -> DbResult<Vec<ResultSet>> {
        let d = self.database.clone();
        self.use_db(&d)?;
        let mut out = Vec::new();
        for s in split_sql(text) {
            out.push(self.run_one(&s, max_rows)?);
        }
        Ok(out)
    }

    fn apply(&mut self, path: &[Seg], ch: &Changes) -> DbResult<String> {
        let rest = self.route(path)?.to_vec();
        apply_sql(self, &rest, ch)
    }

    fn open_object(&mut self, path: &[Seg], filter: &str, max_rows: usize) -> DbResult<ResultSet> {
        let rest = self.route(path)?.to_vec();
        self.open_in(&rest, filter, max_rows)
    }

    fn describe(&mut self, path: &[Seg]) -> DbResult<Vec<(String, String)>> {
        let rest = self.route(path)?.to_vec();
        self.describe_in(&rest)
    }
}

impl PgSession {
    fn children_in(&mut self, path: &[Seg]) -> DbResult<Vec<NodeInfo>> {
        match path {
            [] => {
                let rows = self.strings(
                    "SELECT nspname FROM pg_namespace WHERE nspname NOT LIKE 'pg\\_%' AND nspname <> 'information_schema' ORDER BY nspname",
                )?;
                Ok(rows.into_iter().map(|r| NodeInfo::node(NodeKind::Schema, r[0].clone(), "", false)).collect())
            }
            [s] if s.kind == NodeKind::Schema => Ok(vec![
                NodeInfo::folder("tables", || t!("Tabelle")),
                NodeInfo::folder("views", || t!("Viste")),
                NodeInfo::folder("sequences", || t!("Sequenze")),
                NodeInfo::folder("functions", || t!("Funzioni")),
            ]),
            [s, f] if f.kind == NodeKind::Folder => {
                let (sql, kind, leaf) = match f.name.as_str() {
                    "tables" => ("SELECT table_name::text FROM information_schema.tables WHERE table_schema=$1 AND table_type='BASE TABLE' ORDER BY 1", NodeKind::Table, false),
                    "views" => ("SELECT table_name::text FROM information_schema.views WHERE table_schema=$1 ORDER BY 1", NodeKind::View, false),
                    "sequences" => ("SELECT sequence_name::text FROM information_schema.sequences WHERE sequence_schema=$1 ORDER BY 1", NodeKind::Sequence, true),
                    _ => ("SELECT routine_name::text FROM information_schema.routines WHERE routine_schema=$1 ORDER BY 1", NodeKind::Info, true),
                };
                Ok(self.strings_p(sql, &[s.name.as_str()])?.into_iter().map(|r| NodeInfo::node(kind, r[0].clone(), "", leaf)).collect())
            }
            [s, _, t] => {
                let rows = self.strings_p(
                    "SELECT column_name::text, data_type::text, is_nullable::text FROM information_schema.columns WHERE table_schema=$1 AND table_name=$2 ORDER BY ordinal_position",
                    &[s.name.as_str(), t.name.as_str()],
                )?;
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

    fn open_in(&mut self, path: &[Seg], filter: &str, max_rows: usize) -> DbResult<ResultSet> {
        let (schema, table) = match path {
            [s, _, t] => (s.name.clone(), t.name.clone()),
            _ => return Err(t!("oggetto non valido").into()),
        };
        let q = format!("{}.{}", quote_ident(DriverKind::Postgres, &schema), quote_ident(DriverKind::Postgres, &table));
        let mut r = self.run_one(&select_sql(DriverKind::Postgres, &q, filter, max_rows + 1), max_rows)?;
        r.title = table;
        Ok(r)
    }

    fn describe_in(&mut self, path: &[Seg]) -> DbResult<Vec<(String, String)>> {
        if let [s, _, t] = path {
            let q = format!("{}.{}", quote_ident(DriverKind::Postgres, &s.name), quote_ident(DriverKind::Postgres, &t.name));
            let count = self
                .strings(&format!("SELECT count(*) FROM {q}"))
                .ok()
                .and_then(|r| r.first().map(|x| x[0].clone()))
                .unwrap_or_default();
            let size = self
                .strings_p("SELECT pg_size_pretty(pg_total_relation_size($1::text::regclass))::text", &[q.as_str()])
                .ok()
                .and_then(|r| r.first().map(|x| x[0].clone()))
                .unwrap_or_default();
            return Ok(vec![
                ("Schema".into(), s.name.clone()),
                (t!("Nome").into(), t.name.clone()),
                (t!("Righe").into(), count),
                (t!("Dimensione").into(), size),
            ]);
        }
        Ok(vec![("Database".into(), self.cur.clone())])
    }
}

#[cfg(test)]
mod plain_tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::mpsc;

    const USER: &str = "utente_prova";
    const PASS: &str = "Segreta-di-prova";

    /// How the fake server answers the request for encryption.
    #[derive(Clone, Copy)]
    enum Tls {
        /// "N": no TLS (also what someone on the network can answer instead of the server)
        Refuse,
        /// "S", then the connection closes: the TLS handshake fails
        Break,
    }

    /// What one connection sent.
    #[derive(Debug, Default)]
    struct Seen {
        ssl_request: bool,
        /// the start-up message, with the user name
        startup: bool,
        /// the password, sent in clear (the fake server asks for it so)
        password: Option<String>,
    }

    fn read_n(s: &mut std::net::TcpStream, n: usize) -> Option<Vec<u8>> {
        let mut b = vec![0; n];
        s.read_exact(&mut b).ok().map(|_| b)
    }

    /// A PostgreSQL server that doesn't do TLS and asks for the password in clear
    /// (AuthenticationCleartextPassword): the worst a network attacker can play.
    fn fake_server(tls: Tls) -> (u16, mpsc::Receiver<Seen>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || loop {
            let Ok((mut s, _)) = l.accept() else { return };
            s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut seen = Seen::default();
            (|| {
                let mut head = read_n(&mut s, 8)?;
                if head == [0, 0, 0, 8, 0x04, 0xd2, 0x16, 0x2f] {
                    seen.ssl_request = true;
                    match tls {
                        Tls::Refuse => s.write_all(b"N").ok()?,
                        Tls::Break => {
                            s.write_all(b"S").ok()?;
                            return None;
                        }
                    }
                    head = read_n(&mut s, 8)?;
                }
                let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
                let body = read_n(&mut s, len.checked_sub(8)?)?;
                seen.startup = body.windows(USER.len()).any(|w| w == USER.as_bytes());
                s.write_all(&[b'R', 0, 0, 0, 8, 0, 0, 0, 3]).ok()?;
                let h = read_n(&mut s, 5)?;
                if h[0] != b'p' {
                    return None;
                }
                let len = u32::from_be_bytes([h[1], h[2], h[3], h[4]]) as usize;
                let pw = read_n(&mut s, len.checked_sub(4)?)?;
                seen.password = Some(String::from_utf8_lossy(&pw).trim_end_matches('\0').to_string());
                None::<()>
            })();
            if tx.send(seen).is_err() {
                return;
            }
        });
        (port, rx)
    }

    fn cfg(port: u16, ssl: &str) -> ConnectionConfig {
        ConnectionConfig {
            kind: DriverKind::Postgres,
            host: "127.0.0.1".into(),
            port,
            user: USER.into(),
            password: PASS.into(),
            database: "postgres".into(),
            ssl_mode: ssl.into(),
            connect_timeout_ms: 3000,
            ..Default::default()
        }
    }

    const T: Duration = Duration::from_secs(5);

    /// "Se disponibile" towards another computer: the server (or someone on the network) refuses
    /// TLS, or breaks it: no start-up message, no password, no second attempt in clear.
    #[test]
    fn prefer_asks_before_going_on_in_clear() {
        for tls in [Tls::Refuse, Tls::Break] {
            let (port, seen) = fake_server(tls);
            let e = PgSession::open_as(&cfg(port, "prefer"), true).err().expect("asked");
            assert!(e.starts_with(super::super::PLAIN_ASK), "{e}");
            let s = seen.recv_timeout(T).unwrap();
            assert!(s.ssl_request && !s.startup && s.password.is_none(), "{s:?}");
            assert!(seen.recv_timeout(Duration::from_millis(800)).is_err(), "no second attempt in clear");
        }
    }

    /// After "Continua questa volta", towards this computer, or with "Disattivata", the login goes
    /// on in clear as before (here even with the password in clear, as the fake server asks).
    #[test]
    fn in_clear_only_when_accepted() {
        let mut once = cfg(0, "prefer");
        once.plain_once = true;
        for (tls, c, remote, what) in [
            (Tls::Refuse, once.clone(), true, "accepted, no TLS"),
            (Tls::Break, once.clone(), true, "accepted, TLS broken"),
            (Tls::Refuse, cfg(0, "prefer"), false, "this computer, no TLS"),
            (Tls::Break, cfg(0, "prefer"), false, "this computer, TLS broken"),
            (Tls::Refuse, cfg(0, "disable"), true, "Disattivata"),
        ] {
            let (port, seen) = fake_server(tls);
            let mut c = c;
            c.port = port;
            let _ = PgSession::open_as(&c, remote);
            let mut got = None;
            while let Ok(s) = seen.recv_timeout(T) {
                if s.password.is_some() {
                    got = s.password;
                    break;
                }
            }
            assert_eq!(got.as_deref(), Some(PASS), "{what}");
        }
    }

    /// "Obbligatoria": never in clear, nothing asked.
    #[test]
    fn require_never_goes_in_clear() {
        let (port, seen) = fake_server(Tls::Refuse);
        let e = PgSession::open_as(&cfg(port, "require"), true).err().unwrap();
        assert!(!e.contains(super::super::PLAIN_ASK), "{e}");
        let s = seen.recv_timeout(T).unwrap();
        assert!(!s.startup && s.password.is_none());
    }

    #[test]
    fn which_servers_are_another_computer() {
        let c = |host: &str| ConnectionConfig { kind: DriverKind::Postgres, host: host.into(), port: 5432, ..Default::default() };
        for h in ["localhost", "127.0.0.1", "::1"] {
            assert!(!is_remote(&c(h)), "{h}");
        }
        for h in ["db.example.test", "192.168.1.20"] {
            assert!(is_remote(&c(h)), "{h}");
        }
        let url = |u: &str| ConnectionConfig { kind: DriverKind::Postgres, use_url: true, url: u.into(), ..Default::default() };
        assert!(!is_remote(&url("postgresql://u@localhost/db")));
        assert!(is_remote(&url("postgresql://u@localhost,db.example.test/db")), "one of the hosts is another computer");
        // a Unix socket (on Windows the driver has none: a path there is just a wrong host name)
        if cfg!(unix) {
            assert!(!is_remote(&url("host=/var/run/postgresql user=u")), "Unix socket");
        }
        let mut t = c("db.example.test");
        t.ssh.enabled = true;
        t.ssh.host = "ssh.example.test".into();
        assert!(!is_remote(&t), "through the SSH tunnel");
    }
}
