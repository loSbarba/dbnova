//! "Connetti tramite: Host / URL" in the connection window: the address made from the fields
//! (host, port, database, user and, for MongoDB, the options its address carries) and the fields
//! read back from an address. The password never goes into the address: it stays in its own
//! field (and in the system's password store).
//!
//! The address holds what the driver reads from it in URL mode. The settings of the "Avanzate"
//! tab that apply in both modes (encryption of PostgreSQL, MySQL and SQL Server, certificate
//! files, connection timeout) stay there; when an address has them, reading it moves them there.
//! An address with something the fields can't hold (several servers, mongodb+srv://, options
//! without a field…) isn't converted: `from_url` lists those parts, and the window stays on URL.

use crate::model::{ado_pairs, ado_quote, libpq_pairs, pct_decode, pct_encode, AdoPair, ConnectionConfig, DriverKind};

/// A setting of the "Avanzate" tab that an address can carry.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Moved {
    Ssl,
    Timeout,
    CaFile,
    AnyCertificate,
}

impl Moved {
    /// How the note under the address calls it.
    pub fn label(self) -> &'static str {
        match self {
            Moved::Ssl => t!("connessione cifrata (SSL)"),
            Moved::Timeout => t!("timeout di connessione"),
            Moved::CaFile => t!("file dell'autorità di certificazione"),
            Moved::AnyCertificate => t!("accetta qualsiasi certificato"),
        }
    }
}

/// The fields read from an address.
pub struct Parsed {
    /// The connection with the fields filled in (Host mode).
    pub cfg: ConnectionConfig,
    /// The settings of the "Avanzate" tab that the address set (to tell the person).
    pub moved: Vec<Moved>,
}

/// The address of the connection made from its fields, without the password.
pub fn to_url(c: &ConnectionConfig) -> String {
    match c.kind {
        DriverKind::MongoDb => mongo_url(c),
        DriverKind::SqlServer => ado_string(c),
        DriverKind::Postgres => uri("postgresql", c),
        DriverKind::MySql => uri(if c.driver_id == "mariadb" { "mariadb" } else { "mysql" }, c),
        DriverKind::Sqlite | DriverKind::Csv => String::new(),
    }
}

/// The fields read from the connection's address (`c.url`). Err: the parts the fields can't hold
/// (never a password or another value that could be secret: options are named by key only).
pub fn from_url(c: &ConnectionConfig) -> Result<Parsed, Vec<String>> {
    let mut r = Reader { c: c.clone(), moved: Vec::new(), bad: Vec::new() };
    r.c.use_url = false;
    let url = c.url.trim();
    match c.kind {
        DriverKind::MongoDb => r.mongo(url),
        DriverKind::SqlServer => r.sqlserver(url),
        DriverKind::Postgres => r.postgres(url),
        DriverKind::MySql => r.mysql(url),
        DriverKind::Sqlite | DriverKind::Csv => {}
    }
    if r.bad.is_empty() {
        Ok(Parsed { cfg: r.c, moved: r.moved })
    } else {
        Err(r.bad)
    }
}

/// What of the fields can't go into an address the driver accepts (empty: none). SQL Server's
/// `key=value;` string takes ASCII characters only (the driver refuses the others), also in the
/// password that is put back in when connecting; the password itself is never shown.
pub fn host_only(c: &ConnectionConfig) -> Vec<String> {
    if c.kind != DriverKind::SqlServer {
        return Vec::new();
    }
    [
        (t!("il server contiene lettere accentate o altri caratteri non ASCII, che SQL Server non accetta nel testo di connessione"), &c.host),
        (t!("il database contiene lettere accentate o altri caratteri non ASCII, che SQL Server non accetta nel testo di connessione"), &c.database),
        (t!("il nome utente contiene lettere accentate o altri caratteri non ASCII, che SQL Server non accetta nel testo di connessione"), &c.user),
        (t!("la password contiene lettere accentate o altri caratteri non ASCII, che SQL Server non accetta nel testo di connessione"), &c.password),
    ]
    .into_iter()
    .filter(|(_, v)| !v.is_ascii())
    .map(|(why, _)| why.to_string())
    .collect()
}

// ------------------------------------------------------------------------- fields → address

/// `host`, `[v6]`, or a socket path / odd name percent-encoded.
fn host_part(h: &str) -> String {
    if h.contains(':') && !h.starts_with('[') {
        format!("[{h}]")
    } else if h.contains(['/', '@', '?', '#', ',', '%', ' ', '[', ']']) {
        pct_encode(h)
    } else {
        h.to_string()
    }
}

/// `user@host:port` (the port only when set).
fn authority(c: &ConnectionConfig, port: u16) -> String {
    let mut s = String::new();
    if !c.user.is_empty() {
        s.push_str(&pct_encode(&c.user));
        s.push('@');
    }
    s.push_str(&host_part(c.host.trim()));
    if port != 0 {
        s.push(':');
        s.push_str(&port.to_string());
    }
    s
}

/// PostgreSQL and MySQL: `scheme://user@host:port/database`.
fn uri(scheme: &str, c: &ConnectionConfig) -> String {
    let mut s = format!("{scheme}://{}", authority(c, c.port));
    if !c.database.is_empty() {
        s.push('/');
        s.push_str(&pct_encode(&c.database));
    }
    s
}

/// MongoDB: `mongodb://user@host:port/database?…` with what the address carries in URL mode
/// (authentication database and mechanism, replica set or direct connection, TLS), as the
/// fields mean it in Host mode.
fn mongo_url(c: &ConnectionConfig) -> String {
    let mut s = format!("mongodb://{}/", authority(c, if c.port == 0 { 27017 } else { c.port }));
    s.push_str(&pct_encode(&c.database));
    let mut params: Vec<String> = Vec::new();
    let auth_db = c.auth_db.trim();
    // with a user the authentication database is always written: without it the address would
    // use the database above instead of "admin"
    if !c.user.is_empty() || (!auth_db.is_empty() && auth_db != "admin") {
        params.push(format!("authSource={}", pct_encode(if auth_db.is_empty() { "admin" } else { auth_db })));
    }
    if mongo_mechanism(&c.auth_mechanism) {
        params.push(format!("authMechanism={}", c.auth_mechanism));
    }
    if !c.replica_set.trim().is_empty() {
        params.push(format!("replicaSet={}", pct_encode(c.replica_set.trim())));
    } else if c.direct_connection {
        params.push("directConnection=true".into());
    }
    if c.tls {
        params.push("tls=true".into());
        if c.trust_server_cert {
            params.push("tlsAllowInvalidCertificates=true".into());
        }
    }
    if !params.is_empty() {
        s.push('?');
        s.push_str(&params.join("&"));
    }
    s
}

/// The mechanisms of the "Meccanismo" list ("Automatico" is none).
fn mongo_mechanism(m: &str) -> bool {
    matches!(m, "SCRAM-SHA-256" | "SCRAM-SHA-1" | "MONGODB-CR")
}

/// SQL Server: `server=tcp:host,port;database=…;user=…` (the form of the URL field).
fn ado_string(c: &ConnectionConfig) -> String {
    let mut parts = vec![format!("server={}", ado_quote(&format!("tcp:{},{}", c.host.trim(), if c.port == 0 { 1433 } else { c.port })))];
    if !c.database.is_empty() {
        parts.push(format!("database={}", ado_quote(&c.database)));
    }
    if !c.user.is_empty() {
        parts.push(format!("user={}", ado_quote(&c.user)));
    }
    parts.join(";")
}

// ------------------------------------------------------------------------- address → fields

struct Reader {
    c: ConnectionConfig,
    moved: Vec<Moved>,
    bad: Vec<String>,
}

/// The parts of `scheme://user:password@hosts/path?query`.
struct Uri<'a> {
    user: Option<String>,
    pass: Option<String>,
    hosts: Vec<&'a str>,
    path: String,
    /// (key as written, value decoded)
    query: Vec<(String, String)>,
}

fn split_uri(rest: &str) -> Uri<'_> {
    let rest = rest.split('#').next().unwrap_or("");
    let (main, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (auth, path) = main.split_once('/').unwrap_or((main, ""));
    let (userinfo, hosts) = match auth.rsplit_once('@') {
        Some((u, h)) => (Some(u), h),
        None => (None, auth),
    };
    let (user, pass) = match userinfo {
        Some(u) => match u.split_once(':') {
            Some((a, b)) => (Some(pct_decode(a)), Some(pct_decode(b))),
            None => (Some(pct_decode(u)), None),
        },
        None => (None, None),
    };
    Uri {
        user,
        pass,
        hosts: hosts.split(',').filter(|h| !h.is_empty()).collect(),
        path: pct_decode(path),
        query: query
            .split('&')
            .filter(|kv| !kv.is_empty())
            .map(|kv| {
                let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
                (pct_decode(k), pct_decode(v))
            })
            .collect(),
    }
}

/// `host`, `host:port`, `[v6]:port`: the host (decoded) and the port if written.
fn host_port(h: &str) -> Result<(String, Option<u16>), String> {
    let (host, port) = if let Some(r) = h.strip_prefix('[') {
        let (a, after) = r.split_once(']').ok_or_else(|| tf!("il server «{nome}»", nome = h))?;
        (a.to_string(), after.strip_prefix(':'))
    } else {
        match h.rsplit_once(':') {
            Some((a, p)) if !a.contains(':') => (pct_decode(a), Some(p)),
            // an IPv6 address without brackets and without port
            Some(_) => (h.to_string(), None),
            None => (pct_decode(h), None),
        }
    };
    let port = match port.filter(|p| !p.is_empty()) {
        Some(p) => Some(p.parse::<u16>().map_err(|_| tf!("la porta «{porta}»", porta = p))?),
        None => None,
    };
    Ok((host, port))
}

fn bool_value(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "1" => Some(true),
        "false" | "no" | "0" => Some(false),
        _ => None,
    }
}

impl Reader {
    fn moved(&mut self, what: Moved) {
        if !self.moved.contains(&what) {
            self.moved.push(what);
        }
    }

    fn option(&mut self, key: &str) {
        self.bad.push(tf!("l'opzione «{nome}»", nome = key));
    }

    fn value(&mut self, key: &str, v: &str) {
        self.bad.push(tf!("il valore «{valore}» dell'opzione «{nome}»", valore = v, nome = key));
    }

    /// A password written in the address goes to its field (like `take_url_password`).
    fn password(&mut self, pw: Option<String>) {
        if let Some(pw) = pw.filter(|p| !p.is_empty()) {
            self.c.password = pw;
            self.c.save_password = true;
        }
    }

    /// The one server of the address (several: not representable).
    fn server(&mut self, hosts: &[&str], default_port: u16) {
        match hosts {
            [] => {
                self.c.host = String::new();
                self.c.port = default_port;
            }
            [h] => match host_port(h) {
                Ok((host, port)) => {
                    self.c.host = host;
                    self.c.port = port.unwrap_or(default_port);
                }
                Err(e) => self.bad.push(e),
            },
            _ => self.bad.push(tf!("più server ({elenco})", elenco = hosts.join(", "))),
        }
    }

    /// PostgreSQL's sslmode → "Connessione cifrata (SSL)".
    fn sslmode(&mut self, key: &str, v: &str) {
        let mode = match v.to_ascii_lowercase().as_str() {
            "disable" => "disable",
            "allow" | "prefer" => "prefer",
            "require" | "verify-ca" | "verify-full" => "require",
            _ => return self.value(key, v),
        };
        self.c.ssl_mode = mode.into();
        self.moved(Moved::Ssl);
    }

    fn timeout(&mut self, key: &str, v: &str) {
        match v.trim().parse::<u64>() {
            Ok(s) if s >= 1 => {
                self.c.connect_timeout_ms = s * 1000;
                self.moved(Moved::Timeout);
            }
            _ => self.value(key, v),
        }
    }

    fn ca_file(&mut self, v: &str) {
        self.c.ca_file = v.to_string();
        self.moved(Moved::CaFile);
    }

    fn mysql(&mut self, url: &str) {
        let url = url.strip_prefix("jdbc:").unwrap_or(url);
        let Some(rest) = url.strip_prefix("mysql://").or_else(|| url.strip_prefix("mariadb://")) else {
            return self.bad.push(t!("un indirizzo che non inizia con mysql:// o mariadb://").into());
        };
        let u = split_uri(rest);
        self.server(&u.hosts, 3306);
        self.c.user = u.user.unwrap_or_default();
        self.password(u.pass);
        self.c.database = u.path;
        for (k, _) in &u.query {
            self.option(k);
        }
    }

    fn postgres(&mut self, url: &str) {
        let url = url.strip_prefix("jdbc:").unwrap_or(url);
        if let Some(rest) = url.strip_prefix("postgresql://").or_else(|| url.strip_prefix("postgres://")) {
            let u = split_uri(rest);
            self.server(&u.hosts, 5432);
            self.c.user = u.user.unwrap_or_default();
            self.password(u.pass);
            self.c.database = u.path;
            for (k, v) in &u.query {
                self.postgres_option(k, v);
            }
        } else if let Some(pairs) = libpq_pairs(url) {
            // host=… port=… dbname=… user=…: what isn't written is the driver's default
            self.c.host = String::new();
            self.c.port = 5432;
            self.c.user = String::new();
            self.c.database = String::new();
            for p in &pairs {
                match p.key.to_ascii_lowercase().as_str() {
                    "host" if p.value.contains(',') => self.bad.push(tf!("più server ({elenco})", elenco = p.value)),
                    "host" => self.c.host = p.value.clone(),
                    "port" => match p.value.parse::<u16>() {
                        Ok(n) => self.c.port = n,
                        Err(_) => self.bad.push(tf!("la porta «{porta}»", porta = p.value)),
                    },
                    _ => self.postgres_option(&p.key, &p.value),
                }
            }
        } else {
            self.bad.push(t!("un indirizzo che non inizia con postgresql:// e non è nella forma host=… dbname=…").into());
        }
    }

    /// The options of a PostgreSQL address or key=value string (not host and port).
    fn postgres_option(&mut self, key: &str, v: &str) {
        match key.to_ascii_lowercase().as_str() {
            "user" => self.c.user = v.to_string(),
            "password" => self.password(Some(v.to_string())),
            "dbname" => self.c.database = v.to_string(),
            "sslmode" => self.sslmode(key, v),
            "connect_timeout" => self.timeout(key, v),
            "sslrootcert" => self.ca_file(v),
            _ => self.option(key),
        }
    }

    fn sqlserver(&mut self, url: &str) {
        let Some(entries) = ado_pairs(url).filter(|_| !url.contains("://")) else {
            return self.bad.push(t!("un testo che non è nella forma server=…;database=…;user=…").into());
        };
        self.c.host = String::new();
        self.c.port = 1433;
        self.c.user = String::new();
        self.c.database = String::new();
        for AdoPair { key, value: v, .. } in entries {
            match key.as_str() {
                "server" | "data source" | "address" | "addr" | "network address" => {
                    let s = v.trim();
                    let s = s.strip_prefix("tcp:").unwrap_or(s);
                    let (host, port) = match s.rsplit_once(',') {
                        Some((h, p)) => (h.trim(), Some(p.trim())),
                        None => (s, None),
                    };
                    if host.contains('\\') {
                        self.bad.push(tf!("l'istanza con nome ({nome})", nome = host));
                    } else if host.contains(':') {
                        self.bad.push(tf!("il server «{nome}»", nome = s));
                    }
                    self.c.host = host.to_string();
                    if let Some(p) = port {
                        match p.parse::<u16>() {
                            Ok(n) => self.c.port = n,
                            Err(_) => self.bad.push(tf!("la porta «{porta}»", porta = p)),
                        }
                    }
                }
                "database" | "initial catalog" | "databasename" => self.c.database = v,
                "user" | "user id" | "uid" | "username" => self.c.user = v,
                "password" | "pwd" => self.password(Some(v)),
                "trustservercertificate" => match bool_value(&v) {
                    Some(b) => {
                        self.c.trust_server_cert = b;
                        if b {
                            self.c.cert_sha256 = None;
                        }
                        self.moved(Moved::AnyCertificate);
                    }
                    None => self.value("TrustServerCertificate", &v),
                },
                "encrypt" => {
                    let mode = match v.trim().to_ascii_lowercase().as_str() {
                        "true" | "yes" => "require",
                        "false" | "no" => "prefer",
                        "danger_plaintext" => "disable",
                        _ => {
                            self.value("Encrypt", &v);
                            continue;
                        }
                    };
                    self.c.ssl_mode = mode.into();
                    self.moved(Moved::Ssl);
                }
                _ => self.option(&key),
            }
        }
    }

    fn mongo(&mut self, url: &str) {
        if url.starts_with("mongodb+srv://") {
            return self.bad.push(t!("mongodb+srv:// (l'elenco dei server viene dal DNS)").into());
        }
        let Some(rest) = url.strip_prefix("mongodb://") else {
            return self.bad.push(t!("un indirizzo che non inizia con mongodb://").into());
        };
        let u = split_uri(rest);
        self.server(&u.hosts, 27017);
        self.c.user = u.user.unwrap_or_default();
        self.password(u.pass);
        self.c.database = u.path;
        // what the address doesn't say is off, as in URL mode
        self.c.auth_mechanism = "Automatico".into(); // i18n:ok, the saved value
        self.c.replica_set = String::new();
        self.c.direct_connection = false;
        self.c.tls = false;
        self.c.trust_server_cert = false;
        let mut auth_source = None;
        for (k, v) in &u.query {
            let flag = |r: &mut Reader, set: &mut dyn FnMut(&mut ConnectionConfig, bool)| match bool_value(v) {
                Some(b) => set(&mut r.c, b),
                None => r.value(k, v),
            };
            match k.to_ascii_lowercase().as_str() {
                "authsource" => auth_source = Some(v.clone()),
                "authmechanism" if mongo_mechanism(v) => self.c.auth_mechanism = v.clone(),
                "authmechanism" => self.bad.push(tf!("il meccanismo di autenticazione «{nome}»", nome = v)),
                "replicaset" => self.c.replica_set = v.clone(),
                "directconnection" => flag(self, &mut |c, b| c.direct_connection = b),
                "tls" | "ssl" => flag(self, &mut |c, b| c.tls = b),
                "tlsallowinvalidcertificates" | "tlsinsecure" => flag(self, &mut |c, b| {
                    c.trust_server_cert = b;
                    if b {
                        c.cert_sha256 = None;
                    }
                }),
                "tlscafile" => self.ca_file(v),
                _ => self.option(k),
            }
        }
        // without authSource the address uses its database, else "admin" (Host mode: "admin")
        self.c.auth_db = match auth_source {
            Some(a) => a,
            None if !self.c.database.is_empty() && !self.c.user.is_empty() => self.c.database.clone(),
            None => "admin".into(),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::driver;

    fn conn(id: &str) -> ConnectionConfig {
        ConnectionConfig::for_driver(driver(id))
    }

    /// fields → address → fields gives the same fields, and the address has no password
    fn round_trip(c: &ConnectionConfig) -> (String, ConnectionConfig) {
        let url = to_url(c);
        assert!(!c.password.is_empty() && !url.contains(&c.password), "password nell'indirizzo: {url}");
        let mut u = c.clone();
        u.use_url = true;
        u.url = url.clone();
        // the fields of the other mode are not what's read: blank them first
        u.host = "altro".into();
        u.port = 1;
        u.user = "altro".into();
        u.database = "altro".into();
        let back = from_url(&u).unwrap_or_else(|e| panic!("{url}: {e:?}"));
        assert!(back.moved.is_empty(), "{url}: {:?}", back.moved);
        assert!(!back.cfg.use_url);
        (url, back.cfg)
    }

    fn same_fields(a: &ConnectionConfig, b: &ConnectionConfig) {
        assert_eq!(
            (&a.host, a.port, &a.database, &a.user, &a.password, a.save_password, &a.ssl_mode, a.trust_server_cert, &a.ca_file, a.connect_timeout_ms),
            (&b.host, b.port, &b.database, &b.user, &b.password, b.save_password, &b.ssl_mode, b.trust_server_cert, &b.ca_file, b.connect_timeout_ms)
        );
        if a.kind == DriverKind::MongoDb {
            assert_eq!(
                (&a.auth_db, &a.auth_mechanism, &a.replica_set, a.direct_connection, a.tls),
                (&b.auth_db, &b.auth_mechanism, &b.replica_set, b.direct_connection, b.tls)
            );
        }
    }

    /// What is saved doesn't change with the language: "Automatico" is a value of the file.
    #[test]
    fn saved_values_stay_the_same_in_english() {
        let (new, read) = crate::i18n::with_lang(crate::i18n::Lang::En, || {
            let mut c = ConnectionConfig::for_driver(crate::model::driver("mongodb"));
            let new = c.auth_mechanism.clone();
            c.url = "mongodb://db.example.com:27017/".into();
            (new, from_url(&c).ok().map(|p| p.cfg.auth_mechanism))
        });
        assert_eq!((new.as_str(), read.as_deref()), ("Automatico", Some("Automatico")));
    }

    #[test]
    fn mysql_round_trip() {
        let mut c = conn("mysql");
        c.host = "db.example.internal".into();
        c.port = 3307;
        c.database = "vendite".into();
        c.user = "lettore".into();
        c.password = "segreta-di-prova".into();
        let (url, back) = round_trip(&c);
        assert_eq!(url, "mysql://lettore@db.example.internal:3307/vendite");
        same_fields(&c, &back);
        // MariaDB and the JDBC form are read too
        let mut m = conn("mariadb");
        m.use_url = true;
        m.url = "jdbc:mariadb://u:p%40ss@[::1]/conti".into();
        let back = from_url(&m).unwrap().cfg;
        assert_eq!((back.host.as_str(), back.port, back.user.as_str(), back.password.as_str(), back.database.as_str()), ("::1", 3306, "u", "p@ss", "conti"));
    }

    #[test]
    fn postgres_round_trip() {
        let mut c = conn("postgres");
        c.host = "pg.example.internal".into();
        c.database = "magazzino e ordini".into();
        c.user = "utente@reparto".into();
        c.password = "segreta-di-prova".into();
        c.ssl_mode = "require".into();
        let (url, back) = round_trip(&c);
        assert_eq!(url, "postgresql://utente%40reparto@pg.example.internal:5432/magazzino%20e%20ordini");
        same_fields(&c, &back);
        // a socket folder and an IPv6 address
        for host in ["/var/run/postgresql", "fd00::10"] {
            let mut s = c.clone();
            s.host = host.into();
            let (_, back) = round_trip(&s);
            same_fields(&s, &back);
        }
    }

    #[test]
    fn postgres_reads_options_and_key_value_form() {
        let mut c = conn("postgres");
        c.use_url = true;
        c.url = "postgres://pg.example.internal/vendite?user=u&password=p%26w&sslmode=verify-full&connect_timeout=7&sslrootcert=ca.pem".into(); // controllo-pubblico:ok
        let p = from_url(&c).unwrap();
        assert_eq!((p.cfg.user.as_str(), p.cfg.password.as_str(), p.cfg.port, p.cfg.ssl_mode.as_str()), ("u", "p&w", 5432, "require"));
        assert_eq!((p.cfg.connect_timeout_ms, p.cfg.ca_file.as_str()), (7000, "ca.pem"));
        assert_eq!(p.moved, [Moved::Ssl, Moved::Timeout, Moved::CaFile]);
        c.url = "host=pg.example.internal port=5433 dbname='ordini 2025' user=u password='a b' sslmode=disable".into();
        let p = from_url(&c).unwrap().cfg;
        assert_eq!((p.host.as_str(), p.port, p.database.as_str(), p.user.as_str(), p.password.as_str(), p.ssl_mode.as_str()), ("pg.example.internal", 5433, "ordini 2025", "u", "a b", "disable"));
    }

    #[test]
    fn sqlserver_round_trip() {
        let mut c = conn("sqlserver");
        c.host = "sql.example.internal".into();
        c.port = 1434;
        c.database = "Contabilità;2025".into();
        c.user = "sa".into();
        c.password = "segreta-di-prova".into();
        let (url, back) = round_trip(&c);
        assert_eq!(url, "server=tcp:sql.example.internal,1434;database=\"Contabilità;2025\";user=sa");
        same_fields(&c, &back);
        let mut u = c.clone();
        u.use_url = true;
        u.url = "Data Source=tcp:sql.example.internal;Initial Catalog=master;User ID=sa;Password=\"a;b}\";TrustServerCertificate=true;Encrypt=true".into();
        let p = from_url(&u).unwrap();
        assert_eq!((p.cfg.port, p.cfg.database.as_str(), p.cfg.password.as_str(), p.cfg.trust_server_cert, p.cfg.ssl_mode.as_str()), (1433, "master", "a;b}", true, "require"));
        assert_eq!(p.moved, [Moved::AnyCertificate, Moved::Ssl]);
    }

    #[test]
    fn mongo_round_trip() {
        let mut c = conn("mongodb");
        c.host = "mongo.example.internal".into();
        c.port = 27018;
        c.database = "catalogo".into();
        c.user = "lettore".into();
        c.password = "segreta-di-prova".into();
        c.auth_db = "utenti".into();
        c.auth_mechanism = "SCRAM-SHA-256".into();
        c.tls = true;
        c.trust_server_cert = true;
        let (url, back) = round_trip(&c);
        assert_eq!(url, "mongodb://lettore@mongo.example.internal:27018/catalogo?authSource=utenti&authMechanism=SCRAM-SHA-256&directConnection=true&tls=true&tlsAllowInvalidCertificates=true");
        same_fields(&c, &back);
        // a replica set, no user, no TLS
        let mut r = conn("mongodb");
        r.host = "mongo.example.internal".into();
        r.port = 27017;
        r.replica_set = "rs0".into();
        r.direct_connection = false;
        r.password = "segreta-di-prova".into();
        let (url, back) = round_trip(&r);
        assert_eq!(url, "mongodb://mongo.example.internal:27017/?replicaSet=rs0");
        same_fields(&r, &back);
    }

    #[test]
    fn mongo_reads_what_url_mode_reads() {
        let mut c = conn("mongodb");
        c.use_url = true;
        // without authSource the address authenticates on its database
        c.url = "mongodb://u:p@h/ordini?ssl=true&tlsCAFile=ca.pem".into();
        let p = from_url(&c).unwrap();
        assert_eq!((p.cfg.auth_db.as_str(), p.cfg.tls, p.cfg.port, p.cfg.password.as_str(), p.cfg.ca_file.as_str()), ("ordini", true, 27017, "p", "ca.pem"));
        assert_eq!(p.moved, [Moved::CaFile]);
    }

    #[test]
    fn parts_without_a_field_stay_in_url_mode() {
        let cases = [
            ("mongodb", "mongodb+srv://u:Segreta1@cluster.example.net/db", vec!["mongodb+srv:// (l'elenco dei server viene dal DNS)"]),
            ("mongodb", "mongodb://u:Segreta1@a.example.internal,b.example.internal:27018/?appName=report&authMechanism=MONGODB-X509", vec![
                "più server (a.example.internal, b.example.internal:27018)",
                "l'opzione «appName»",
                "il meccanismo di autenticazione «MONGODB-X509»",
            ]),
            ("mongodb", "mongodb://h/?tls=forse", vec!["il valore «forse» dell'opzione «tls»"]),
            ("postgres", "postgresql://u:Segreta1@h1,h2/db?application_name=x&sslpassword=Segreta2", vec!["più server (h1, h2)", "l'opzione «application_name»", "l'opzione «sslpassword»"]),
            ("postgres", "host=h hostaddr=10.0.0.1 password=Segreta1", vec!["l'opzione «hostaddr»"]),
            ("postgres", "mysql://h/db", vec!["un indirizzo che non inizia con postgresql:// e non è nella forma host=… dbname=…"]),
            ("mysql", "mysql://u:Segreta1@h:99999/db?socket=/tmp/m.sock", vec!["la porta «99999»", "l'opzione «socket»"]),
            ("sqlserver", "server=h\\SQLEXPRESS;Integrated Security=SSPI;password=Segreta1", vec!["l'istanza con nome (h\\SQLEXPRESS)", "l'opzione «integrated security»"]),
            ("sqlserver", "jdbc:sqlserver://h:1433;databaseName=x", vec!["un testo che non è nella forma server=…;database=…;user=…"]),
        ];
        for (drv, url, want) in cases {
            let mut c = conn(drv);
            c.use_url = true;
            c.url = url.into();
            let got = from_url(&c).err().unwrap_or_else(|| panic!("{url}: convertito"));
            assert_eq!(got, want, "{url}");
            assert!(got.iter().all(|g| !g.contains("Segreta")), "{url}: {got:?}");
        }
    }

    /// The addresses made from the fields are read by the drivers as the fields are in Host mode
    /// (with the password put back in, as when connecting).
    #[test]
    fn drivers_read_the_address_like_the_fields() {
        let url_mode = |c: &ConnectionConfig| {
            let mut u = c.clone();
            u.use_url = true;
            u.url = to_url(c);
            u.for_connecting()
        };
        let mut pg = conn("postgres");
        pg.host = "pg.example.internal".into();
        pg.database = "ordini 2025".into();
        pg.user = "u@reparto".into();
        pg.password = "p:w/@?".into();
        let cfg: ::postgres::Config = url_mode(&pg).url.parse().expect("postgres");
        assert!(matches!(cfg.get_hosts(), [::postgres::config::Host::Tcp(h)] if h == "pg.example.internal"));
        assert_eq!((cfg.get_ports(), cfg.get_user(), cfg.get_dbname(), cfg.get_password()), (&[5432][..], Some("u@reparto"), Some("ordini 2025"), Some(&b"p:w/@?"[..])));

        let mut my = conn("mysql");
        my.host = "my.example.internal".into();
        my.port = 3307;
        my.database = "vendite".into();
        my.user = "lettore".into();
        my.password = "p:w/@?".into();
        let o = ::mysql::Opts::from_url(&url_mode(&my).url).expect("mysql");
        assert_eq!((o.get_ip_or_hostname().to_string(), o.get_tcp_port(), o.get_user(), o.get_pass(), o.get_db_name()), ("my.example.internal".to_string(), 3307, Some("lettore"), Some("p:w/@?"), Some("vendite")));

        let mut ms = conn("sqlserver");
        ms.host = "sql.example.internal".into();
        ms.database = "Contabilita;2025".into();
        ms.password = "a;b}".into();
        assert!(host_only(&ms).is_empty());
        let t = tiberius::Config::from_ado_string(&url_mode(&ms).url).expect("sqlserver");
        assert_eq!(t.get_addr(), "sql.example.internal:1433");

        let mut mg = conn("mongodb");
        mg.host = "mongo.example.internal".into();
        mg.database = "catalogo".into();
        mg.user = "lettore".into();
        mg.password = "p:w/@?".into();
        mg.auth_mechanism = "SCRAM-SHA-1".into();
        mg.replica_set = "rs0".into();
        mg.tls = true;
        mg.trust_server_cert = true;
        let (a, b) = (crate::db::mongo::target_from(&mg).unwrap(), crate::db::mongo::target_from(&url_mode(&mg)).unwrap());
        assert_eq!(
            (&a.hosts, &a.user, &a.pass, &a.auth_source, &a.mechanism, a.tls, a.allow_invalid, &a.replica_set, &a.database),
            (&b.hosts, &b.user, &b.pass, &b.auth_source, &b.mechanism, b.tls, b.allow_invalid, &b.replica_set, &b.database)
        );
    }

    #[test]
    fn sqlserver_ascii_only() {
        let mut c = conn("sqlserver");
        c.database = "Contabilità".into();
        c.password = "perché-segreta".into();
        let got = host_only(&c);
        assert_eq!(got.len(), 2);
        assert!(got[0].starts_with("il database ") && got[1].starts_with("la password "));
        assert!(got.iter().all(|g| !g.contains("perché")));
        let mut pg = conn("postgres");
        pg.database = "Contabilità".into();
        assert!(host_only(&pg).is_empty());
    }

    #[test]
    fn empty_address_and_files() {
        assert_eq!(to_url(&conn("sqlite")), "");
        let mut c = conn("postgres");
        c.use_url = true;
        c.url = "postgresql://".into();
        let p = from_url(&c).unwrap().cfg;
        assert_eq!((p.host.as_str(), p.port), ("", 5432));
    }
}
