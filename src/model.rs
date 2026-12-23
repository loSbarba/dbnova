use crate::i18n::tr;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The engines this build can really talk to.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Hash, Default)]
pub enum DriverKind {
    #[default]
    Sqlite,
    Postgres,
    MySql,
    SqlServer,
    MongoDb,
    /// A folder of CSV files, read into an in-memory SQLite database (read-only).
    Csv,
}

impl DriverKind {
    pub fn is_file(self) -> bool {
        matches!(self, DriverKind::Sqlite | DriverKind::Csv)
    }
    pub fn is_mongo(self) -> bool {
        matches!(self, DriverKind::MongoDb)
    }
}

pub struct DriverInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub subtitle: &'static str,
    /// None: shown in the catalogue but not available in this version yet.
    pub kind: Option<DriverKind>,
    pub categories: &'static [&'static str],
    pub score: u32,
    pub badge: &'static str,
    pub color: [u8; 3],
    pub default_port: u16,
    pub default_user: &'static str,
    pub default_db: &'static str,
    pub url_template: &'static str,
}

impl DriverInfo {
    /// The small line under a short name ("API MongoDB" under "Cosmos DB"), or "".
    pub fn tag(&self) -> &'static str {
        match self.id {
            "cosmos" => t!("API MongoDB"),
            _ => "",
        }
    }
    /// The name as shown on screen (only "File CSV" has words to translate).
    pub fn title(&self) -> &'static str {
        tr(self.name)
    }
    /// The small description, as shown on screen.
    pub fn detail(&self) -> &'static str {
        tr(self.subtitle)
    }
    /// The name with its tag, where there is room ("Cosmos DB · API MongoDB").
    pub fn label(&self) -> String {
        match self.tag() {
            "" => self.title().to_string(),
            t => format!("{} · {t}", self.title()),
        }
    }
}

/// The groups of the drivers in a new connection. These names are compared (`DriverInfo.categories`,
/// "All" is every driver): what is shown is `category_label`.
pub const CATEGORIES: &[&str] = &[
    "All",
    "Popular",
    "SQL",
    "NoSQL",
    "Analytical",
    "Files",
    "Embedded",
    "Timeseries",
    "Hadoop / BigData",
    "Full-text search",
];

/// A category's name on screen.
pub fn category_label(category: &'static str) -> &'static str {
    match category {
        "All" => t!("Tutti"),
        "Popular" => t!("Popolari"),
        "Analytical" => t!("Analitici"),
        "Files" => tc!("più di uno", "File"),
        "Embedded" => t!("Incorporati"),
        "Timeseries" => t!("Serie temporali"),
        "Full-text search" => t!("Ricerca full-text"),
        // SQL, NoSQL, Hadoop / BigData
        name => name,
    }
}

// Default ports, users and URL templates of each driver (see MECHANICS.md).
static DRIVERS: &[DriverInfo] = &[
    DriverInfo { id: "sqlite", name: "SQLite", subtitle: tn!("SQLite (file locale)"), kind: Some(DriverKind::Sqlite), categories: &["Popular", "SQL", "Embedded", "Files"], score: 100, badge: "SL", color: [56, 132, 214], default_port: 0, default_user: "", default_db: "", url_template: "sqlite:{file}" },
    DriverInfo { id: "postgres", name: "PostgreSQL", subtitle: "PostgreSQL driver", kind: Some(DriverKind::Postgres), categories: &["Popular", "SQL"], score: 98, badge: "PG", color: [51, 103, 145], default_port: 5432, default_user: "postgres", default_db: "postgres", url_template: "postgresql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "mysql", name: "MySQL", subtitle: "MySQL driver", kind: Some(DriverKind::MySql), categories: &["Popular", "SQL"], score: 97, badge: "My", color: [0, 117, 143], default_port: 3306, default_user: "root", default_db: "", url_template: "mysql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "mariadb", name: "MariaDB", subtitle: "MariaDB driver", kind: Some(DriverKind::MySql), categories: &["Popular", "SQL"], score: 96, badge: "Ma", color: [192, 118, 94], default_port: 3306, default_user: "root", default_db: "", url_template: "mariadb://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "mongodb", name: "MongoDB", subtitle: tn!("MongoDB 2.6 e successivi"), kind: Some(DriverKind::MongoDb), categories: &["Popular", "NoSQL"], score: 95, badge: "Mg", color: [71, 162, 72], default_port: 27017, default_user: "", default_db: "admin", url_template: "mongodb://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "sqlserver", name: "SQL Server", subtitle: "Microsoft SQL Server driver", kind: Some(DriverKind::SqlServer), categories: &["Popular", "SQL"], score: 94, badge: "MS", color: [204, 41, 39], default_port: 1433, default_user: "sa", default_db: "master", url_template: "sqlserver://{host}[:{port}][;databaseName={database}]" },
    DriverInfo { id: "timescale", name: "TimescaleDB", subtitle: tn!("compatibile PostgreSQL"), kind: Some(DriverKind::Postgres), categories: &["SQL", "Timeseries"], score: 60, badge: "Ts", color: [244, 186, 47], default_port: 5432, default_user: "postgres", default_db: "postgres", url_template: "postgresql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "greenplum", name: "Greenplum", subtitle: tn!("compatibile PostgreSQL"), kind: Some(DriverKind::Postgres), categories: &["SQL", "Analytical", "Hadoop / BigData"], score: 50, badge: "Gp", color: [64, 164, 136], default_port: 5432, default_user: "postgres", default_db: "postgres", url_template: "postgresql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "cockroach", name: "CockroachDB", subtitle: tn!("compatibile PostgreSQL"), kind: Some(DriverKind::Postgres), categories: &["SQL"], score: 55, badge: "Cr", color: [99, 82, 200], default_port: 26257, default_user: "root", default_db: "defaultdb", url_template: "postgresql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "tidb", name: "TiDB", subtitle: tn!("compatibile MySQL"), kind: Some(DriverKind::MySql), categories: &["SQL", "Analytical"], score: 52, badge: "Ti", color: [225, 64, 74], default_port: 4000, default_user: "root", default_db: "", url_template: "mysql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "oracle", name: "Oracle", subtitle: tn!("non ancora disponibile"), kind: None, categories: &["Popular", "SQL"], score: 90, badge: "Or", color: [199, 70, 52], default_port: 1521, default_user: "", default_db: "", url_template: "" },
    DriverInfo { id: "redis", name: "Redis", subtitle: tn!("non ancora disponibile"), kind: None, categories: &["NoSQL"], score: 58, badge: "Rd", color: [214, 52, 42], default_port: 6379, default_user: "", default_db: "", url_template: "" },
    DriverInfo { id: "cassandra", name: "Cassandra", subtitle: tn!("non ancora disponibile"), kind: None, categories: &["NoSQL", "Hadoop / BigData"], score: 50, badge: "Cs", color: [30, 140, 190], default_port: 9042, default_user: "", default_db: "", url_template: "" },
    DriverInfo { id: "elastic", name: "Elasticsearch", subtitle: tn!("non ancora disponibile"), kind: None, categories: &["NoSQL", "Full-text search"], score: 48, badge: "Es", color: [0, 160, 150], default_port: 9200, default_user: "", default_db: "", url_template: "" },
    DriverInfo { id: "csv", name: tn!("File CSV"), subtitle: tn!("cartella di file CSV, interrogabili in SQL"), kind: Some(DriverKind::Csv), categories: &["Files", "Embedded", "Popular"], score: 80, badge: "CSV", color: [90, 160, 90], default_port: 0, default_user: "", default_db: "", url_template: "csv:{file}" },
    // PostgreSQL-compatible servers and services
    DriverInfo { id: "redshift", name: "Amazon Redshift", subtitle: tn!("compatibile PostgreSQL (SSL)"), kind: Some(DriverKind::Postgres), categories: &["Analytical", "SQL"], score: 58, badge: "RS", color: [140, 79, 255], default_port: 5439, default_user: "awsuser", default_db: "dev", url_template: "postgresql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "aurora-pg", name: "Aurora PostgreSQL", subtitle: tn!("compatibile PostgreSQL (SSL)"), kind: Some(DriverKind::Postgres), categories: &["SQL"], score: 57, badge: "AP", color: [255, 153, 0], default_port: 5432, default_user: "postgres", default_db: "postgres", url_template: "postgresql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "yugabyte", name: "YugabyteDB", subtitle: tn!("compatibile PostgreSQL"), kind: Some(DriverKind::Postgres), categories: &["SQL"], score: 45, badge: "Yb", color: [255, 98, 0], default_port: 5433, default_user: "yugabyte", default_db: "yugabyte", url_template: "postgresql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "neon", name: "Neon", subtitle: tn!("PostgreSQL nel cloud (SSL)"), kind: Some(DriverKind::Postgres), categories: &["SQL"], score: 44, badge: "Ne", color: [0, 229, 153], default_port: 5432, default_user: "", default_db: "neondb", url_template: "postgresql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "supabase", name: "Supabase", subtitle: tn!("PostgreSQL nel cloud (SSL)"), kind: Some(DriverKind::Postgres), categories: &["SQL"], score: 44, badge: "Sb", color: [62, 207, 142], default_port: 5432, default_user: "postgres", default_db: "postgres", url_template: "postgresql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "citus", name: "Citus", subtitle: tn!("compatibile PostgreSQL"), kind: Some(DriverKind::Postgres), categories: &["SQL", "Analytical"], score: 35, badge: "Ci", color: [52, 132, 197], default_port: 5432, default_user: "postgres", default_db: "postgres", url_template: "postgresql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "questdb", name: "QuestDB", subtitle: tn!("protocollo PostgreSQL"), kind: Some(DriverKind::Postgres), categories: &["Timeseries", "Analytical"], score: 40, badge: "Qd", color: [210, 40, 110], default_port: 8812, default_user: "admin", default_db: "qdb", url_template: "postgresql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "cratedb", name: "CrateDB", subtitle: tn!("protocollo PostgreSQL"), kind: Some(DriverKind::Postgres), categories: &["Analytical", "Full-text search"], score: 36, badge: "Cr", color: [0, 158, 220], default_port: 5432, default_user: "crate", default_db: "doc", url_template: "postgresql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "materialize", name: "Materialize", subtitle: tn!("protocollo PostgreSQL"), kind: Some(DriverKind::Postgres), categories: &["Analytical"], score: 33, badge: "Mz", color: [120, 70, 230], default_port: 6875, default_user: "materialize", default_db: "materialize", url_template: "postgresql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "risingwave", name: "RisingWave", subtitle: tn!("protocollo PostgreSQL"), kind: Some(DriverKind::Postgres), categories: &["Analytical", "Timeseries"], score: 32, badge: "Rw", color: [0, 102, 255], default_port: 4566, default_user: "root", default_db: "dev", url_template: "postgresql://{host}[:{port}]/[{database}]" },
    // MySQL-compatible servers and services
    DriverInfo { id: "percona", name: "Percona Server", subtitle: tn!("compatibile MySQL"), kind: Some(DriverKind::MySql), categories: &["SQL"], score: 50, badge: "Pc", color: [222, 70, 50], default_port: 3306, default_user: "root", default_db: "", url_template: "mysql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "aurora-my", name: "Aurora MySQL", subtitle: tn!("compatibile MySQL (SSL)"), kind: Some(DriverKind::MySql), categories: &["SQL"], score: 56, badge: "AM", color: [255, 153, 0], default_port: 3306, default_user: "admin", default_db: "", url_template: "mysql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "planetscale", name: "PlanetScale", subtitle: tn!("compatibile MySQL (SSL)"), kind: Some(DriverKind::MySql), categories: &["SQL"], score: 40, badge: "PS", color: [40, 40, 40], default_port: 3306, default_user: "", default_db: "", url_template: "mysql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "singlestore", name: "SingleStore", subtitle: tn!("compatibile MySQL"), kind: Some(DriverKind::MySql), categories: &["SQL", "Analytical"], score: 38, badge: "S2", color: [170, 50, 230], default_port: 3306, default_user: "root", default_db: "", url_template: "mysql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "starrocks", name: "StarRocks", subtitle: tn!("protocollo MySQL"), kind: Some(DriverKind::MySql), categories: &["Analytical"], score: 36, badge: "SR", color: [255, 110, 40], default_port: 9030, default_user: "root", default_db: "", url_template: "mysql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "doris", name: "Apache Doris", subtitle: tn!("protocollo MySQL"), kind: Some(DriverKind::MySql), categories: &["Analytical", "Hadoop / BigData"], score: 35, badge: "Do", color: [80, 120, 240], default_port: 9030, default_user: "root", default_db: "", url_template: "mysql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "oceanbase", name: "OceanBase", subtitle: tn!("modalità MySQL"), kind: Some(DriverKind::MySql), categories: &["SQL"], score: 34, badge: "OB", color: [0, 110, 255], default_port: 2881, default_user: "root@sys", default_db: "", url_template: "mysql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "clickhouse-my", name: "ClickHouse", subtitle: tn!("tramite protocollo MySQL, porta 9004"), kind: Some(DriverKind::MySql), categories: &["Analytical"], score: 66, badge: "CH", color: [230, 190, 40], default_port: 9004, default_user: "default", default_db: "", url_template: "mysql://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "manticore", name: "Manticore Search", subtitle: tn!("protocollo MySQL"), kind: Some(DriverKind::MySql), categories: &["Full-text search"], score: 30, badge: "Mn", color: [40, 160, 120], default_port: 9306, default_user: "", default_db: "", url_template: "mysql://{host}[:{port}]/[{database}]" },
    // SQL Server family
    DriverInfo { id: "azuresql", name: "Azure SQL Database", subtitle: tn!("compatibile SQL Server (cifrato)"), kind: Some(DriverKind::SqlServer), categories: &["SQL"], score: 60, badge: "Az", color: [0, 120, 212], default_port: 1433, default_user: "", default_db: "master", url_template: "sqlserver://{host}[:{port}][;databaseName={database}]" },
    // MongoDB-compatible services
    DriverInfo { id: "docdb", name: "Amazon DocumentDB", subtitle: tn!("compatibile MongoDB (TLS)"), kind: Some(DriverKind::MongoDb), categories: &["NoSQL"], score: 55, badge: "DD", color: [60, 72, 204], default_port: 27017, default_user: "", default_db: "admin", url_template: "mongodb://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "cosmos", name: "Cosmos DB", subtitle: tn!("Azure Cosmos DB, API MongoDB (TLS)"), kind: Some(DriverKind::MongoDb), categories: &["NoSQL"], score: 54, badge: "Co", color: [0, 120, 212], default_port: 10255, default_user: "", default_db: "admin", url_template: "mongodb://{host}[:{port}]/[{database}]" },
    DriverInfo { id: "ferretdb", name: "FerretDB", subtitle: tn!("compatibile MongoDB"), kind: Some(DriverKind::MongoDb), categories: &["NoSQL"], score: 40, badge: "Fe", color: [255, 127, 80], default_port: 27017, default_user: "", default_db: "admin", url_template: "mongodb://{host}[:{port}]/[{database}]" },
];

pub fn drivers() -> &'static [DriverInfo] {
    DRIVERS
}

pub fn driver(id: &str) -> &'static DriverInfo {
    DRIVERS.iter().find(|d| d.id == id).unwrap_or(&DRIVERS[0])
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct ConnectionConfig {
    pub id: u64,
    pub name: String,
    pub driver_id: String,
    pub kind: DriverKind,
    pub use_url: bool,
    pub url: String,
    pub host: String,
    pub port: u16,
    pub database: String,
    pub file_path: String,
    pub user: String,
    pub password: String,
    pub save_password: bool,
    pub show_all_databases: bool,
    pub auth_db: String,
    pub auth_mechanism: String,
    pub replica_set: String,
    pub tls: bool,
    pub direct_connection: bool,
    pub trust_server_cert: bool,
    pub read_only: bool,
    pub connect_timeout_ms: u64,
    pub sample: bool,
    /// Encrypted connection for PostgreSQL / MySQL / SQL Server: "disable", "prefer" or "require".
    pub ssl_mode: String,
    /// The folder it's in (None: the main level of the tree).
    pub folder: Option<u64>,
    /// "", "prod", "staging" or "dev" (files from before 0.6.0: none).
    pub environment: String,
    /// A colour chosen by the person, instead of the environment's (RGB).
    pub color: Option<[u8; 3]>,
    /// A personalised environment's label (at most 8 characters; "CUSTOM" when empty).
    pub env_label: String,
    /// Time limit for queries in seconds (0 = none); None = the general setting.
    pub query_timeout_secs: Option<u64>,
    /// The user name isn't known yet (imported from DBeaver without it): asked with the
    /// password at the first connection.
    pub ask_login: bool,
    /// "Fidati di questo certificato": the SHA-256 of the one server certificate accepted
    /// ("AB:CD:…"), for the drivers that can check it (PostgreSQL, MongoDB single server).
    pub cert_sha256: Option<String>,
    /// A certificate authority file (PEM) to verify the server with, besides the system's.
    pub ca_file: String,
    /// "Tunnel SSH" (MySQL/MariaDB, PostgreSQL, SQL Server, MongoDB and compatibles).
    pub ssh: SshTunnel,
    /// Only while connecting through the SSH tunnel: its local address (127.0.0.1:port). The
    /// driver connects there and keeps the server's real name for TLS. Never saved.
    #[serde(skip)]
    pub via: Option<std::net::SocketAddr>,
    /// MySQL: the server's RSA public key (PEM) for caching_sha2_password / sha256_password on a
    /// connection without TLS, instead of the one the server sends (files before 0.8.2: none).
    pub server_key_file: String,
    /// Only while connecting: the person accepted to go on without encryption towards another
    /// computer, until Dbnova is closed ("Continua questa volta", see `plain_fingerprint`).
    /// Never saved.
    #[serde(skip)]
    pub plain_once: bool,
}

/// How the SSH tunnel logs in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SshAuth {
    #[default]
    Password,
    /// a private key file (OpenSSH or PEM), with an optional passphrase
    Key,
    /// the keys of the SSH agent (OpenSSH agent or Pageant on Windows, ssh-agent elsewhere)
    Agent,
}

/// "Tunnel SSH": the database is reached through an SSH server, like `ssh -L`.
/// The password or passphrase (`secret`) is never written in connections.json nor in exports:
/// it lives in the system's password store, like the database passwords.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SshTunnel {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub auth: SshAuth,
    /// the private key file (only its path is kept, never its content)
    pub key_path: String,
    /// keep the password / passphrase in the password store (otherwise asked when connecting)
    pub save_secret: bool,
    /// the server key accepted by the person: "SHA256:…" (OpenSSH's fingerprint)
    pub host_key: Option<String>,
    /// its type ("ssh-ed25519"), shown with it
    pub host_key_type: String,
    /// the SSH password or the key's passphrase (in memory only)
    #[serde(skip)]
    pub secret: String,
}

impl Default for SshTunnel {
    fn default() -> Self {
        Self {
            enabled: false,
            host: String::new(),
            port: 22,
            user: String::new(),
            auth: SshAuth::Password,
            key_path: String::new(),
            save_secret: true,
            host_key: None,
            host_key_type: String::new(),
            secret: String::new(),
        }
    }
}

impl std::fmt::Debug for SshTunnel {
    // never the secret, whatever is logged
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SshTunnel")
            .field("enabled", &self.enabled)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("user", &self.user)
            .field("auth", &self.auth)
            .field("key_path", &self.key_path)
            .field("host_key", &self.host_key)
            .finish_non_exhaustive()
    }
}

impl SshTunnel {
    pub fn port(&self) -> u16 {
        if self.port == 0 { 22 } else { self.port }
    }
    /// "utente@host:22", for messages and the log.
    pub fn label(&self) -> String {
        let user = self.user.trim();
        let at = if user.is_empty() { String::new() } else { format!("{user}@") };
        format!("{at}{}:{}", self.host.trim(), self.port())
    }
}

/// Longest text of a personalised environment's label.
pub const ENV_LABEL_MAX: usize = 8;

/// The environments a connection can belong to: (key, name shown).
pub const ENVIRONMENTS: &[(&str, &str)] = &[("", tn!("Nessuno")), ("prod", tn!("Produzione")), ("staging", tn!("Staging")), ("dev", tn!("Sviluppo/Test"))];

/// The colour of each environment (RGB): red, orange, green.
pub fn environment_rgb(env: &str) -> Option<[u8; 3]> {
    match env {
        "prod" => Some([220, 38, 38]),
        "staging" => Some([234, 120, 12]),
        "dev" => Some([22, 163, 74]),
        _ => None,
    }
}

impl Default for ConnectionConfig {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            driver_id: "sqlite".into(),
            kind: DriverKind::Sqlite,
            use_url: false,
            url: String::new(),
            host: "localhost".into(),
            port: 0,
            database: String::new(),
            file_path: String::new(),
            user: String::new(),
            password: String::new(),
            save_password: true,
            show_all_databases: true,
            auth_db: "admin".into(),
            auth_mechanism: "Automatico".into(),
            replica_set: String::new(),
            tls: false,
            direct_connection: true,
            // certificates and host names are checked (files from before 0.6.1 keep their own value)
            trust_server_cert: false,
            read_only: false,
            // 10 s to connect
            connect_timeout_ms: 10_000,
            sample: false,
            ssl_mode: "prefer".into(),
            folder: None,
            environment: String::new(),
            color: None,
            env_label: String::new(),
            query_timeout_secs: None,
            ask_login: false,
            cert_sha256: None,
            ca_file: String::new(),
            ssh: SshTunnel::default(),
            via: None,
            server_key_file: String::new(),
            plain_once: false,
        }
    }
}

impl ConnectionConfig {
    pub fn for_driver(d: &DriverInfo) -> Self {
        // cloud services only accept encrypted connections
        let cloud = ["redshift", "neon", "supabase", "azuresql", "docdb", "cosmos", "planetscale", "aurora-pg", "aurora-my", "singlestore"];
        let tls = cloud.contains(&d.id);
        Self {
            driver_id: d.id.into(),
            kind: d.kind.unwrap_or_default(),
            port: d.default_port,
            user: d.default_user.into(),
            database: if d.kind == Some(DriverKind::MongoDb) { String::new() } else { d.default_db.into() },
            ssl_mode: if tls { "require".into() } else { "prefer".into() },
            tls,
            direct_connection: d.id != "docdb" && d.id != "cosmos",
            ..Default::default()
        }
    }

    pub fn driver(&self) -> &'static DriverInfo {
        driver(&self.driver_id)
    }

    /// Accepts any server certificate: anyone on the network could pretend to be the server.
    /// Only meaningful for server connections that may use TLS.
    pub fn insecure_tls(&self) -> bool {
        self.trust_server_cert && !self.kind.is_file()
    }

    /// The connection goes through an SSH tunnel.
    pub fn uses_tunnel(&self) -> bool {
        self.ssh.enabled && !self.kind.is_file()
    }

    /// The SSH password or passphrase has to be asked before connecting: it isn't known (not
    /// saved, or nothing in the password store, as after an import). A key without passphrase
    /// and the agent need nothing.
    pub fn needs_ssh_prompt(&self) -> bool {
        self.uses_tunnel() && self.ssh.secret.is_empty() && self.ssh_secret_used()
    }

    /// The tunnel's login uses a password or passphrase.
    pub fn ssh_secret_used(&self) -> bool {
        match self.ssh.auth {
            SshAuth::Password => true,
            SshAuth::Key => crate::db::ssh::key_needs_passphrase(&self.ssh.key_path),
            SshAuth::Agent => false,
        }
    }

    pub fn is_production(&self) -> bool {
        self.environment == "prod"
    }

    /// "Produzione", "Staging", "Sviluppo/Test", or None.
    pub fn environment_name(&self) -> Option<&'static str> {
        ENVIRONMENTS.iter().find(|e| !e.0.is_empty() && e.0 == self.environment).map(|e| tr(e.1))
    }

    /// The environment's label and colour: PROD, STAGING or TEST, or for a personalised one
    /// (a colour without an environment) the person's text, "CUSTOM" when there is none.
    /// None: no environment (no label, no stripe).
    pub fn env_badge(&self) -> Option<(String, [u8; 3])> {
        let rgb = self.env_rgb()?;
        let text = match self.environment.as_str() {
            "prod" => "PROD".to_string(),
            "staging" => "STAGING".to_string(),
            "dev" => "TEST".to_string(),
            _ => {
                let t: String = self.env_label.trim().chars().take(ENV_LABEL_MAX).collect();
                if t.trim().is_empty() { "CUSTOM".to_string() } else { t.trim().to_uppercase() }
            }
        };
        Some((text, rgb))
    }

    /// The colour shown for this connection: the chosen one, else its environment's.
    pub fn env_rgb(&self) -> Option<[u8; 3]> {
        self.color.or_else(|| environment_rgb(&self.environment))
    }

    /// The address preview shown on the "Principale" tab (without the password).
    pub fn url_preview(&self) -> String {
        if self.use_url {
            return self.url.clone();
        }
        if self.kind == DriverKind::Csv {
            return format!("csv:{}", self.file_path);
        }
        if self.kind.is_file() {
            return format!("sqlite:{}", self.file_path);
        }
        // the same address "Connetti tramite: URL" would show
        crate::connurl::to_url(self)
    }

    /// URL mode: moves a password written in the address into `password`, which is kept in the
    /// system's password store instead of connections.json. True when the address changed.
    pub fn take_url_password(&mut self) -> bool {
        if !self.use_url {
            return false;
        }
        let (url, pw) = split_url_password(&self.url);
        let Some(pw) = pw else { return false };
        self.url = url;
        if !pw.is_empty() {
            self.password = pw;
            self.save_password = true;
        }
        true
    }

    /// What "Continua questa volta" (going on without encryption) was accepted for: the server's
    /// address and the encryption settings. If any of them changes, it is asked again.
    pub fn plain_fingerprint(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}|{:?}|{}|{}",
            self.use_url, self.url, self.host, self.port, self.ssl_mode, self.trust_server_cert, self.cert_sha256, self.ca_file, self.ssh.enabled
        )
    }

    /// What the connection worker gets: in URL mode the password goes back into the address.
    pub fn for_connecting(&self) -> ConnectionConfig {
        let mut c = self.clone();
        if c.use_url && !c.password.is_empty() && split_url_password(&c.url).1.is_none() {
            c.url = join_url_password(&c.url, &c.password);
        }
        c
    }

    /// The connection logs in with a user name (so it may need a password).
    pub fn has_login(&self) -> bool {
        if self.kind.is_file() {
            return false;
        }
        if self.use_url { url_has_user(&self.url) } else { !self.user.trim().is_empty() }
    }

    /// The password has to be asked before connecting: it isn't saved and isn't known yet.
    pub fn needs_password_prompt(&self) -> bool {
        !self.save_password && self.password.is_empty() && (self.has_login() || (self.ask_login && !self.kind.is_file()))
    }

    pub fn display_detail(&self) -> String {
        if self.kind.is_file() {
            std::path::Path::new(&self.file_path)
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default()
        } else if self.use_url {
            "URL".into()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

pub(crate) fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn pct_encode(s: &str) -> String {
    s.bytes()
        .map(|c| if c.is_ascii_alphanumeric() || b"-._~".contains(&c) { (c as char).to_string() } else { format!("%{c:02X}") })
        .collect()
}

/// The `user:password@` part of `scheme://…` addresses: (start of authority, its text).
fn url_authority(url: &str) -> Option<(usize, &str)> {
    let i = url.find("://")? + 3;
    let rest = &url[i..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    Some((i, &rest[..end]))
}

/// One `key=value` of a SQL Server connection string: its key (trimmed, lower case), its value
/// and where the entry is.
pub(crate) struct AdoPair {
    pub(crate) key: String,
    pub(crate) value: String,
    pub(crate) range: std::ops::Range<usize>,
}

/// The entries of a SQL Server `key=value;` string, read as the driver (tiberius) reads them:
/// a value in "…" or '…' (a doubled quote is one quote), in {…} (no '}' inside), or up to the
/// next ';' with the spaces around it trimmed; "==" in a key is one '='. None when it isn't one.
pub(crate) fn ado_pairs(s: &str) -> Option<Vec<AdoPair>> {
    let c: Vec<(usize, char)> = s.char_indices().collect();
    let at = |i: usize| c.get(i).map(|x| x.1);
    let pos = |i: usize| c.get(i).map(|x| x.0).unwrap_or(s.len());
    let mut out = Vec::new();
    let mut i = 0;
    loop {
        while matches!(at(i), Some(ch) if ch == ';' || ch.is_whitespace()) {
            i += 1;
        }
        if i >= c.len() {
            break;
        }
        let start = i;
        let mut key = String::new();
        loop {
            match at(i) {
                None | Some(';') => return None,
                Some('=') if at(i + 1) == Some('=') => {
                    key.push('=');
                    i += 2;
                }
                Some('=') => {
                    i += 1;
                    break;
                }
                Some(ch) => {
                    key.push(ch);
                    i += 1;
                }
            }
        }
        let key = key.trim().to_lowercase();
        if key.is_empty() {
            return None;
        }
        while matches!(at(i), Some(ch) if ch.is_whitespace()) {
            i += 1;
        }
        let value = match at(i) {
            Some(open @ ('"' | '\'' | '{')) => {
                let close = if open == '{' { '}' } else { open };
                i += 1;
                let mut v = String::new();
                loop {
                    match at(i) {
                        None => return None,
                        Some(ch) if ch == close && open != '{' && at(i + 1) == Some(close) => {
                            v.push(ch);
                            i += 2;
                        }
                        Some(ch) if ch == close => {
                            i += 1;
                            break;
                        }
                        Some(ch) => {
                            v.push(ch);
                            i += 1;
                        }
                    }
                }
                // after the closing quote or brace only spaces, then ';' or the end
                while matches!(at(i), Some(ch) if ch.is_whitespace()) {
                    i += 1;
                }
                if !matches!(at(i), None | Some(';')) {
                    return None;
                }
                v
            }
            _ => {
                let from = i;
                while !matches!(at(i), None | Some(';')) {
                    i += 1;
                }
                s[pos(from)..pos(i)].trim_end().to_string()
            }
        };
        out.push(AdoPair { key, value, range: pos(start)..pos(i) });
        if at(i) == Some(';') {
            i += 1;
        }
    }
    Some(out)
}

/// A value for a SQL Server `key=value;` string: as it is, or in "…" (with " doubled) when it
/// has a ';', starts with a quote, a brace or '=' ("==" is read as part of the key), or starts
/// or ends with a space. The driver doesn't take a '}' inside {…}, so quotes are used.
pub(crate) fn ado_quote(v: &str) -> String {
    let plain = !v.contains(';') && !v.starts_with(['"', '\'', '{', '=']) && v.trim() == v;
    if plain { v.to_string() } else { format!("\"{}\"", v.replace('"', "\"\"")) }
}

/// SQL Server style `Key=value;` strings: the index and value of the password entry.
fn ado_password(url: &str) -> Option<(std::ops::Range<usize>, String)> {
    if let Some(pairs) = ado_pairs(url) {
        return pairs.into_iter().find(|p| matches!(p.key.as_str(), "password" | "pwd")).map(|p| (p.range, p.value));
    }
    // a string the driver can't read: the password is still taken out by a looser reading, so
    // that it isn't kept in the connections file. Entries end at ';' unless it's inside {…}.
    let b = url.as_bytes();
    let mut segs = Vec::new();
    let (mut start, mut i, mut braces) = (0, 0, false);
    while i < b.len() {
        match b[i] {
            b'{' if !braces => braces = true,
            b'}' if braces && b.get(i + 1) == Some(&b'}') => i += 1,
            b'}' if braces => braces = false,
            b';' if !braces => {
                segs.push(start..i);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    segs.push(start..b.len());
    for range in segs {
        let seg = &url[range.clone()];
        let Some((k, v)) = seg.split_once('=') else { continue };
        if matches!(k.trim().to_lowercase().as_str(), "password" | "pwd") {
            let v = v.trim();
            let v = v.strip_prefix('{').and_then(|x| x.strip_suffix('}')).map(|x| x.replace("}}", "}")).unwrap_or_else(|| v.to_string());
            return Some((range, v));
        }
    }
    None
}

/// An address without its password, and the password (decoded) if it had one: in the
/// `user:password@` part or as `?password=` of `scheme://…` addresses, in SQL Server style
/// `Password=…;` strings, and in PostgreSQL's `key=value` strings (`password=…`).
pub fn split_url_password(url: &str) -> (String, Option<String>) {
    if let Some((start, auth)) = url_authority(url) {
        let mut out = url.to_string();
        let mut pw = None;
        if let Some(at) = auth.rfind('@') {
            if let Some(colon) = auth[..at].find(':') {
                let user = &auth[..colon];
                pw = Some(pct_decode(&auth[colon + 1..at]));
                out = format!("{}{}{}", &url[..start], user, &url[start + at..]);
            }
        }
        // PostgreSQL also reads ?password=… (a second one, if any, goes as well)
        let (out, in_query) = remove_query_params(&out, |k| k == "password");
        return (out, pw.or(in_query));
    }
    // PostgreSQL's key=value strings first: "password=x host=h" isn't a SQL Server string
    if let Some(pairs) = libpq_pairs(url) {
        if let Some(p) = pairs.iter().find(|p| p.key.eq_ignore_ascii_case("password")) {
            return (without_pairs(url, &pairs, |k| k.eq_ignore_ascii_case("password")), Some(p.value.clone()));
        }
    }
    if let Some((range, pw)) = ado_password(url) {
        let mut s = String::new();
        s.push_str(&url[..range.start]);
        let after = &url[(range.end + 1).min(url.len())..];
        s.push_str(after);
        let s = s.trim_end_matches(';').to_string();
        return (s, Some(pw));
    }
    (url.to_string(), None)
}

/// The address with no secret at all, for an export without passwords: besides the password
/// (`split_url_password`), the other secret settings (`sslpassword`, keys, tokens…) in the query
/// of `scheme://…` addresses and in PostgreSQL's `key=value` strings; then, as a last net, the
/// log's filter over whatever `key=value` is left.
pub fn strip_url_secrets(url: &str) -> String {
    let (url, _) = split_url_password(url);
    let url = if url_authority(&url).is_some() {
        remove_query_params(&url, crate::applog::secret_key).0
    } else if let Some(pairs) = libpq_pairs(&url) {
        without_pairs(&url, &pairs, crate::applog::secret_key)
    } else {
        url
    };
    crate::applog::redact_pairs(&url)
}

/// `scheme://…?a=1&b=2`: without the parameters whose (decoded, lower-case) name matches `drop`;
/// the value of the first one removed.
fn remove_query_params(url: &str, drop: impl Fn(&str) -> bool) -> (String, Option<String>) {
    let Some(q) = url.find('?') else { return (url.to_string(), None) };
    let (head, rest) = (&url[..q], &url[q + 1..]);
    let (query, frag) = match rest.find('#') {
        Some(h) => (&rest[..h], &rest[h..]),
        None => (rest, ""),
    };
    let mut first = None;
    let kept: Vec<&str> = query
        .split('&')
        .filter(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            if drop(&pct_decode(k).to_lowercase()) {
                first.get_or_insert_with(|| pct_decode(&v.replace('+', " ")));
                false
            } else {
                true
            }
        })
        .collect();
    let mut out = head.to_string();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    out.push_str(frag);
    (out, first)
}

/// One `key=value` of a PostgreSQL connection string: where it is and its (unquoted) value.
pub(crate) struct Pair {
    pub(crate) key: String,
    pub(crate) value: String,
    range: std::ops::Range<usize>,
}

/// `host=h user=u password='a b'`: PostgreSQL's key=value form (values in '…' with \' and \\,
/// spaces around '='). None when the text isn't one (an address, a SQL Server string).
pub(crate) fn libpq_pairs(s: &str) -> Option<Vec<Pair>> {
    if s.contains("://") || s.contains(';') {
        return None;
    }
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        let start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' {
            i += 1;
        }
        let key = s[start..i].to_string();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if key.is_empty() || b.get(i) != Some(&b'=') {
            return None;
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = Vec::new();
        if b.get(i) == Some(&b'\'') {
            i += 1;
            loop {
                match b.get(i) {
                    None => return None,
                    Some(b'\\') if i + 1 < b.len() => {
                        value.push(b[i + 1]);
                        i += 2;
                    }
                    Some(b'\'') => {
                        i += 1;
                        break;
                    }
                    Some(&c) => {
                        value.push(c);
                        i += 1;
                    }
                }
            }
        } else {
            while i < b.len() && !b[i].is_ascii_whitespace() {
                if b[i] == b'\\' && i + 1 < b.len() {
                    i += 1;
                }
                value.push(b[i]);
                i += 1;
            }
        }
        out.push(Pair { key, value: String::from_utf8_lossy(&value).into_owned(), range: start..i });
    }
    (!out.is_empty()).then_some(out)
}

/// The key=value string without the pairs whose key matches `drop` (spaces tidied).
fn without_pairs(s: &str, pairs: &[Pair], drop: impl Fn(&str) -> bool) -> String {
    pairs.iter().filter(|p| !drop(&p.key.to_lowercase())).map(|p| &s[p.range.clone()]).collect::<Vec<_>>().join(" ")
}

/// Puts a password back into an address made by `split_url_password`.
pub fn join_url_password(url: &str, pw: &str) -> String {
    if let Some((start, auth)) = url_authority(url) {
        return match auth.rfind('@') {
            Some(at) => format!("{}{}:{}{}", &url[..start], &auth[..at], pct_encode(pw), &url[start + at..]),
            // no user in the address (PostgreSQL: ?user=…): the password goes in the query too
            None => {
                let (head, frag) = url.split_at(url.find('#').unwrap_or(url.len()));
                let sep = if head.contains('?') { '&' } else { '?' };
                format!("{head}{sep}password={}{frag}", pct_encode(pw))
            }
        };
    }
    if libpq_pairs(url).is_some() {
        return format!("{} password='{}'", url.trim_end(), pw.replace('\\', "\\\\").replace('\'', "\\'"));
    }
    format!("{};Password={}", url.trim_end_matches(';'), ado_quote(pw))
}

fn url_has_user(url: &str) -> bool {
    if let Some((_, auth)) = url_authority(url) {
        return auth.rfind('@').map(|at| !auth[..at].split(':').next().unwrap_or("").is_empty()).unwrap_or(false);
    }
    url.split(';').any(|seg| {
        seg.split_once('=').map(|(k, v)| matches!(k.trim().to_lowercase().as_str(), "user id" | "uid" | "user") && !v.trim().is_empty()).unwrap_or(false)
    })
}

/// Screenshot and demo runs (`--screenshot`, `--demo`) only look: nothing is written in the data
/// folder (connections and settings, session, history, snippets, scripts, passwords, sample
/// database; the log is), so they can't touch the person's tabs or data even in the real folder.
static LOOK_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
thread_local! {
    /// tests: look-only on this thread only (the other tests, in parallel, keep writing)
    pub static TEST_LOOK_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Called once at start for `--screenshot` and `--demo` runs.
pub fn set_look_only() {
    LOOK_ONLY.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Nothing may be written in the data folder (see `set_look_only`).
pub fn look_only() -> bool {
    #[cfg(test)]
    if TEST_LOOK_ONLY.with(|t| t.get()) {
        return true;
    }
    LOOK_ONLY.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn app_dir() -> PathBuf {
    // DBNOVA_DATA_DIR: another folder for settings and passwords (tests, portable copies)
    let d = match std::env::var_os("DBNOVA_DATA_DIR").filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("dbnova"),
    };
    if !look_only() {
        let _ = std::fs::create_dir_all(&d);
    }
    d
}

pub fn scripts_dir() -> PathBuf {
    let d = app_dir().join("scripts");
    if !look_only() {
        let _ = std::fs::create_dir_all(&d);
    }
    d
}

/// A folder of the connection tree. Folders can be inside folders.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Folder {
    pub id: u64,
    pub name: String,
    /// the folder it's in (None: the main level)
    pub parent: Option<u64>,
    /// open in the tree (remembered between starts)
    pub open: bool,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Store {
    pub connections: Vec<ConnectionConfig>,
    /// Folders of the connection tree (files from before 0.5.0 have none).
    pub folders: Vec<Folder>,
    /// Kept for older versions reading this file: the look last shown (see `theme`).
    pub dark: bool,
    /// "chiaro", "scuro" or "auto" (follow the system). Files from before 0.6.0 don't have it:
    /// they keep the light or dark look they had (`dark`); new installations start on "auto".
    #[serde(default)]
    pub theme: String,
    /// "it", "en" or "auto" (Italian on a system in Italian, English on the others). Files from
    /// before 0.9.0 don't have it: they stay in Italian; new installations start on "auto".
    #[serde(default)]
    pub language: String,
    /// Ask before UPDATE / DELETE without WHERE, DROP, TRUNCATE and every write on production
    /// (files from before 0.6.0 don't have it: on).
    #[serde(default = "yes")]
    pub confirm_risky: bool,
    /// Reopen the tabs (with their SQL) at the next start (files from before 0.6.0: on).
    #[serde(default = "yes")]
    pub restore_tabs: bool,
    /// Queries running longer are stopped (seconds; 0 = no limit). Connections may override it.
    pub query_timeout_secs: u64,
    /// The 0.6.1 notice about connections that accept unverified certificates was shown.
    pub cert_notice_seen: bool,
    /// Check every ~45 s that idle open connections still answer (files before 0.6.1: on).
    #[serde(default = "yes")]
    pub keepalive: bool,
    /// Look for a new version (latest.json on github.com) at every start; Aiuto > Cerca
    /// aggiornamenti works either way (files before 0.8.4: on).
    #[serde(default = "yes")]
    pub check_updates: bool,
    pub max_rows: usize,
    pub next_id: u64,
    /// The query history of versions before 0.8.0: moved to history.db at the first start,
    /// then empty (and no longer written).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<HistoryEntry>,
    /// Query history (history.db): on, how much is kept (days, entries; 0 = no limit), and
    /// whether the queries of Production connections are left out (files before 0.8.0: on,
    /// 90 days, 20000 entries, no).
    #[serde(default = "yes")]
    pub history_enabled: bool,
    #[serde(default = "history_days")]
    pub history_days: u32,
    #[serde(default = "history_max")]
    pub history_max: u32,
    pub history_skip_production: bool,
    /// Palette comandi (Ctrl+P): the items opened last (keys, newest first).
    pub palette_recent: Vec<String>,
    /// The last view chosen for MongoDB collections: "elenco", "json" or "tabella".
    pub mongo_view: String,
    /// The last view chosen for SQL tables (empty: table).
    pub sql_view: String,
    /// "Pannello valore" of the data tabs left open: data tabs open with it showing. It opens
    /// only from its button; older files don't have the field: closed.
    pub show_value_panel: bool,
    /// Editor SQL > Formatta: keywords "maiuscole", "minuscole" or "invariate" (files before
    /// 0.8.0: maiuscole) and spaces per level (2 or 4).
    pub format_keywords: String,
    pub format_indent: usize,
    /// The connection each saved script was written for (file → connection id), for
    /// Editor SQL > Apri editor SQL (files before 0.8.0: none).
    pub script_conns: std::collections::BTreeMap<String, u64>,
    /// Screenshot / test runs never write the file (their example connections stay in memory).
    #[serde(skip)]
    pub no_save: bool,
    /// Connections whose password the password store didn't take (locked by the master password,
    /// or failing): kept only in memory and saved there as soon as it opens (`flush_unsaved`).
    /// Never written in this file.
    #[serde(skip)]
    pub unsaved_pw: std::collections::HashSet<u64>,
    /// The same for the SSH tunnel's password or passphrase.
    #[serde(skip)]
    pub unsaved_ssh: std::collections::HashSet<u64>,
    /// Passwords found in clear in this file (written by older versions) that couldn't be moved
    /// to the password store yet: they stay where they were until they are moved, so they aren't
    /// lost. A password typed in this version never comes here.
    #[serde(skip)]
    pub legacy_plain: std::collections::HashSet<u64>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct HistoryEntry {
    pub connection: String,
    pub text: String,
    pub when: String,
    pub ok: bool,
    pub ms: u128,
}

impl Default for Store {
    fn default() -> Self {
        Store {
            connections: Vec::new(),
            folders: Vec::new(),
            dark: false,
            theme: "auto".into(),
            language: "auto".into(),
            confirm_risky: true,
            restore_tabs: true,
            query_timeout_secs: 0,
            cert_notice_seen: false,
            keepalive: true,
            check_updates: true,
            max_rows: 0,
            next_id: 0,
            history: Vec::new(),
            history_enabled: true,
            history_days: HISTORY_DAYS,
            history_max: HISTORY_MAX_ENTRIES,
            history_skip_production: false,
            palette_recent: Vec::new(),
            mongo_view: String::new(),
            sql_view: String::new(),
            show_value_panel: false,
            format_keywords: "maiuscole".into(),
            script_conns: Default::default(),
            format_indent: 2,
            no_save: false,
            unsaved_pw: Default::default(),
            unsaved_ssh: Default::default(),
            legacy_plain: Default::default(),
        }
    }
}

/// Query history kept by default: 90 days, 20000 entries.
pub const HISTORY_DAYS: u32 = 90;
pub const HISTORY_MAX_ENTRIES: u32 = 20_000;

fn history_days() -> u32 {
    HISTORY_DAYS
}

fn history_max() -> u32 {
    HISTORY_MAX_ENTRIES
}
/// Rows fetched when opening a table.
pub const DEFAULT_MAX_ROWS: usize = 200;

/// The SSH tunnel's password or passphrase is to be kept in the password store.
fn ssh_secret_to_save(c: &ConnectionConfig) -> bool {
    c.uses_tunnel() && c.ssh.save_secret && c.ssh.auth != SshAuth::Agent && !c.ssh.secret.is_empty()
}

impl Store {
    fn path() -> PathBuf {
        app_dir().join("connections.json")
    }

    pub fn load() -> Option<Store> {
        let text = std::fs::read_to_string(Self::path()).ok()?;
        let mut s: Store = serde_json::from_str(&text).ok()?;
        s.fix_theme();
        s.fix_language();
        s.fix_folders();
        if s.max_rows == 0 {
            s.max_rows = DEFAULT_MAX_ROWS;
        }
        if s.format_indent != 4 {
            s.format_indent = 2;
        }
        Some(s)
    }

    pub fn save(&self) {
        if self.no_save || look_only() {
            return;
        }
        if let Err(e) = self.save_to(&Self::path()) {
            crate::applog::write(&format!("Impostazioni: connections.json non salvato: {e}"));
        }
    }

    /// Writes the file readable only by the user (0600 on macOS/Linux), replaced in one step.
    fn save_to(&self, path: &std::path::Path) -> std::io::Result<()> {
        let text = self.disk_text().ok_or_else(|| std::io::Error::other("impostazioni non serializzabili"))?; // i18n:ok (log)
        crate::secrets::write_private(path, text.as_bytes())
    }

    /// The text of connections.json. Passwords live in the system's password store, never here:
    /// the only ones left are those found here from older versions and not moved yet
    /// (`legacy_plain`).
    fn disk_text(&self) -> Option<String> {
        let mut copy = self.clone();
        for c in &mut copy.connections {
            if !(c.save_password && self.legacy_plain.contains(&c.id)) {
                c.password.clear();
            }
        }
        serde_json::to_string_pretty(&copy).ok()
    }

    /// Files written before 0.5.0 (or when the password store failed, before 0.8.2) kept
    /// passwords in clear (in the password field or inside the address). Moves each one with
    /// `put` (the password store); the ones that fail stay in the file until they are moved
    /// (`flush_unsaved`, also right after the master password is given). Returns (how many
    /// moved, "name: error" of the failed ones; no passwords) and whether the file has to be
    /// written again.
    pub fn migrate_passwords(&mut self, mut put: impl FnMut(u64, &str) -> Result<(), String>) -> (usize, Vec<String>, bool) {
        let (mut moved, mut failed, mut changed) = (0, Vec::new(), false);
        for c in self.connections.iter_mut() {
            changed |= c.take_url_password();
            if c.password.is_empty() {
                continue;
            }
            changed = true;
            if !c.save_password {
                c.password.clear();
                continue;
            }
            match put(c.id, &c.password) {
                Ok(()) => {
                    moved += 1;
                    self.unsaved_pw.remove(&c.id);
                    self.legacy_plain.remove(&c.id);
                }
                Err(e) => {
                    self.unsaved_pw.insert(c.id);
                    self.legacy_plain.insert(c.id);
                    failed.push(format!("{}: {e}", c.name));
                }
            }
        }
        (moved, failed, changed)
    }

    /// A connection's password was given or changed: `put` saves it in the password store. If
    /// that fails (locked by the master password, or any other error) it stays only in memory,
    /// to be saved by `flush_unsaved`: never in this file.
    pub fn keep_password(&mut self, c: &ConnectionConfig, put: impl FnOnce(u64, &str) -> Result<(), crate::secrets::SecretError>) -> Result<(), crate::secrets::SecretError> {
        // an older clear copy in the file goes in any case: the new password replaces it
        self.legacy_plain.remove(&c.id);
        if !c.save_password || c.password.is_empty() {
            self.unsaved_pw.remove(&c.id);
            return Ok(());
        }
        let r = put(c.id, &c.password);
        if r.is_ok() {
            self.unsaved_pw.remove(&c.id);
        } else {
            self.unsaved_pw.insert(c.id);
        }
        r
    }

    /// The same for the SSH tunnel's password or passphrase (never in this file anyway).
    pub fn keep_ssh_secret(&mut self, c: &ConnectionConfig, put: impl FnOnce(u64, &str) -> Result<(), crate::secrets::SecretError>) -> Result<(), crate::secrets::SecretError> {
        if !ssh_secret_to_save(c) {
            self.unsaved_ssh.remove(&c.id);
            return Ok(());
        }
        let r = put(c.id, &c.ssh.secret);
        if r.is_ok() {
            self.unsaved_ssh.remove(&c.id);
        } else {
            self.unsaved_ssh.insert(c.id);
        }
        r
    }

    /// A connection was deleted: nothing of it waits for the password store any more.
    pub fn forget_unsaved(&mut self, id: u64) {
        self.unsaved_pw.remove(&id);
        self.unsaved_ssh.remove(&id);
        self.legacy_plain.remove(&id);
    }

    /// The passwords that the password store didn't take (`unsaved_pw`, `unsaved_ssh`), saved
    /// now with `put_pw` / `put_ssh` (after the master password is given). The clear copies
    /// left in the file by older versions go away with the next `save`. Returns how many were
    /// saved and "name: error" of the ones that failed again (no passwords).
    pub fn flush_unsaved(&mut self, mut put_pw: impl FnMut(u64, &str) -> Result<(), String>, mut put_ssh: impl FnMut(u64, &str) -> Result<(), String>) -> (usize, Vec<String>) {
        let (mut saved, mut failed) = (0, Vec::new());
        let mut ids: Vec<u64> = self.unsaved_pw.iter().copied().collect();
        ids.sort_unstable();
        for id in ids {
            let Some(c) = self.connections.iter().find(|c| c.id == id) else {
                self.forget_unsaved(id);
                continue;
            };
            if !c.save_password || c.password.is_empty() {
                self.unsaved_pw.remove(&id);
                self.legacy_plain.remove(&id);
                continue;
            }
            match put_pw(id, &c.password) {
                Ok(()) => {
                    saved += 1;
                    self.unsaved_pw.remove(&id);
                    self.legacy_plain.remove(&id);
                }
                Err(e) => failed.push(format!("{}: {e}", c.name)),
            }
        }
        let mut ids: Vec<u64> = self.unsaved_ssh.iter().copied().collect();
        ids.sort_unstable();
        for id in ids {
            let Some(c) = self.connections.iter().find(|c| c.id == id) else {
                self.unsaved_ssh.remove(&id);
                continue;
            };
            if !ssh_secret_to_save(c) {
                self.unsaved_ssh.remove(&id);
                continue;
            }
            match put_ssh(id, &c.ssh.secret) {
                Ok(()) => {
                    saved += 1;
                    self.unsaved_ssh.remove(&id);
                }
                Err(e) => failed.push(format!("{} (SSH): {e}", c.name)),
            }
        }
        (saved, failed)
    }

    /// A settings file from before 0.6.0: the light or dark look chosen then stays.
    pub fn fix_theme(&mut self) {
        if !matches!(self.theme.as_str(), "chiaro" | "scuro" | "auto") {
            self.theme = if self.dark { "scuro" } else { "chiaro" }.into();
        }
    }

    /// A settings file from before 0.9.0: Dbnova was only in Italian.
    pub fn fix_language(&mut self) {
        if !crate::i18n::SETTINGS.iter().any(|(v, _)| *v == self.language) {
            self.language = "it".into();
        }
    }

    /// A script was saved at `path` for `conn` (links to files no longer there are dropped).
    pub fn link_script(&mut self, path: &std::path::Path, conn: u64) {
        self.script_conns.retain(|p, _| std::path::Path::new(p).exists());
        self.script_conns.insert(path.to_string_lossy().to_string(), conn);
    }

    /// The script last saved for a connection (the newest file still there).
    pub fn last_script(&self, conn: u64) -> Option<PathBuf> {
        self.script_conns
            .iter()
            .filter(|(_, c)| **c == conn)
            .filter_map(|(p, _)| {
                let p = PathBuf::from(p);
                let when = std::fs::metadata(&p).and_then(|m| m.modified()).ok()?;
                Some((when, p))
            })
            .max_by_key(|(when, _)| *when)
            .map(|(_, p)| p)
    }

    /// What the query history keeps.
    pub fn history_keep(&self) -> crate::history::Keep {
        crate::history::Keep { days: self.history_days, max: self.history_max }
    }

    /// The options of Editor SQL > Formatta.
    pub fn format_options(&self) -> crate::sqlfmt::Options {
        crate::sqlfmt::Options { case: crate::sqlfmt::KwCase::from_setting(&self.format_keywords), indent: if self.format_indent == 4 { 4 } else { 2 } }
    }

    /// The time limit of a connection's queries in seconds: its own, else the general one (0 = none).
    pub fn time_limit(&self, conn: u64) -> u64 {
        self.connections.iter().find(|c| c.id == conn).and_then(|c| c.query_timeout_secs).unwrap_or(self.query_timeout_secs)
    }

    // ------------------------------------------------------------------------- folders

    pub fn folder(&self, id: u64) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    /// Folders and connections directly inside `parent`, each in alphabetical order (case ignored).
    pub fn folder_items(&self, parent: Option<u64>) -> (Vec<Folder>, Vec<ConnectionConfig>) {
        let mut f: Vec<Folder> = self.folders.iter().filter(|f| f.parent == parent).cloned().collect();
        let mut c: Vec<ConnectionConfig> = self.connections.iter().filter(|c| c.folder == parent).cloned().collect();
        f.sort_by_key(|x| x.name.to_lowercase());
        c.sort_by_key(|x| x.name.to_lowercase());
        (f, c)
    }

    pub fn new_folder(&mut self, name: &str, parent: Option<u64>) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        let parent = parent.filter(|p| self.folder(*p).is_some());
        self.folders.push(Folder { id, name: name.trim().to_string(), parent, open: true });
        id
    }

    /// `folder` is `ancestor` or is somewhere inside it.
    pub fn folder_within(&self, folder: u64, ancestor: u64) -> bool {
        let mut cur = Some(folder);
        for _ in 0..=self.folders.len() {
            match cur {
                Some(f) if f == ancestor => return true,
                Some(f) => cur = self.folder(f).and_then(|x| x.parent),
                None => return false,
            }
        }
        false
    }

    pub fn move_connection(&mut self, conn: u64, to: Option<u64>) -> bool {
        if to.is_some_and(|t| self.folder(t).is_none()) {
            return false;
        }
        match self.connections.iter_mut().find(|c| c.id == conn) {
            Some(c) if c.folder != to => {
                c.folder = to;
                true
            }
            _ => false,
        }
    }

    /// Moves a folder (with everything in it); refused into itself or one of its own folders.
    pub fn move_folder(&mut self, id: u64, to: Option<u64>) -> bool {
        if let Some(t) = to {
            if self.folder(t).is_none() || self.folder_within(t, id) {
                return false;
            }
        }
        match self.folders.iter_mut().find(|f| f.id == id) {
            Some(f) if f.parent != to => {
                f.parent = to;
                true
            }
            _ => false,
        }
    }

    /// Deletes a folder: the connections and folders in it go back to the main level.
    pub fn delete_folder(&mut self, id: u64) {
        for c in self.connections.iter_mut().filter(|c| c.folder == Some(id)) {
            c.folder = None;
        }
        for f in self.folders.iter_mut().filter(|f| f.parent == Some(id)) {
            f.parent = None;
        }
        self.folders.retain(|f| f.id != id);
    }

    /// The folders that hold these connections, with the folders above them (for exporting a part).
    pub fn folders_for(&self, conns: &[u64]) -> Vec<Folder> {
        let mut keep = std::collections::HashSet::new();
        for c in self.connections.iter().filter(|c| conns.contains(&c.id)) {
            let mut cur = c.folder;
            for _ in 0..=self.folders.len() {
                let Some(f) = cur else { break };
                if !keep.insert(f) {
                    break;
                }
                cur = self.folder(f).and_then(|x| x.parent);
            }
        }
        self.folders.iter().filter(|f| keep.contains(&f.id)).cloned().collect()
    }

    /// Every connection in a folder and in the folders inside it.
    pub fn connections_in(&self, folder: u64) -> Vec<u64> {
        self.connections.iter().filter(|c| c.folder.is_some_and(|f| self.folder_within(f, folder))).map(|c| c.id).collect()
    }

    /// "Produzione / Europa"
    pub fn folder_path(&self, id: u64) -> String {
        let mut names = Vec::new();
        let mut cur = Some(id);
        for _ in 0..=self.folders.len() {
            let Some(f) = cur.and_then(|c| self.folder(c)) else { break };
            names.push(f.name.clone());
            cur = f.parent;
        }
        names.reverse();
        names.join(" / ")
    }

    /// Repairs what a hand-edited or damaged file could contain: links to missing folders and
    /// folders inside themselves go back to the main level.
    pub fn fix_folders(&mut self) {
        let ids: std::collections::HashSet<u64> = self.folders.iter().map(|f| f.id).collect();
        for c in self.connections.iter_mut() {
            if c.folder.is_some_and(|f| !ids.contains(&f)) {
                c.folder = None;
            }
        }
        for i in 0..self.folders.len() {
            let (id, parent) = (self.folders[i].id, self.folders[i].parent);
            if let Some(p) = parent {
                if !ids.contains(&p) || p == id || self.folder_within(p, id) {
                    self.folders[i].parent = None;
                }
            }
        }
    }

    /// For the filter: the folders and connections to show. A connection matches by its name, a
    /// folder by its name (then all it holds shows); a folder also shows when anything inside does.
    pub fn filtered(&self, needle: &str) -> (std::collections::HashSet<u64>, std::collections::HashSet<u64>) {
        let n = needle.trim().to_lowercase();
        let mut folders = std::collections::HashSet::new();
        let mut conns = std::collections::HashSet::new();
        let folder_match = |f: &Folder| !n.is_empty() && f.name.to_lowercase().contains(&n);
        // a folder whose name matches, or one of its parents does
        let shown_whole = |fid: u64| self.folders.iter().any(|f| folder_match(f) && self.folder_within(fid, f.id));
        for c in &self.connections {
            let whole = c.folder.is_some_and(shown_whole);
            if n.is_empty() || whole || c.name.to_lowercase().contains(&n) {
                conns.insert(c.id);
            }
        }
        for f in &self.folders {
            if n.is_empty() || shown_whole(f.id) {
                folders.insert(f.id);
            }
        }
        // every folder above something shown is shown too
        let mut add: Vec<u64> = self.connections.iter().filter(|c| conns.contains(&c.id)).filter_map(|c| c.folder).collect();
        add.extend(folders.iter().copied());
        while let Some(f) = add.pop() {
            folders.insert(f);
            if let Some(p) = self.folder(f).and_then(|x| x.parent) {
                if !folders.contains(&p) {
                    add.push(p);
                }
            }
        }
        (folders, conns)
    }
}

#[cfg(test)]
mod language_tests {
    use super::*;

    #[test]
    fn categories_have_their_names_and_still_filter() {
        use crate::i18n::{Lang, with_lang};
        let shown = |l: Lang| with_lang(l, || CATEGORIES.iter().map(|c| category_label(c)).collect::<Vec<_>>());
        assert_eq!(shown(Lang::It), ["Tutti", "Popolari", "SQL", "NoSQL", "Analitici", "File", "Incorporati", "Serie temporali", "Hadoop / BigData", "Ricerca full-text"]);
        assert_eq!(shown(Lang::En), ["All", "Popular", "SQL", "NoSQL", "Analytical", "Files", "Embedded", "Time series", "Hadoop / BigData", "Full-text search"]);
        // the filter compares the names in the code: every group of a driver is in the list, and
        // every group has drivers
        assert!(drivers().iter().flat_map(|d| d.categories).all(|c| CATEGORIES.contains(c)));
        assert!(CATEGORIES.iter().filter(|c| **c != "All").all(|c| drivers().iter().any(|d| d.categories.contains(c))));
    }

    /// Settings from before 0.9.0 stay in Italian; new installations follow the system.
    #[test]
    fn old_settings_stay_in_italian() {
        let read = |json: &str| {
            let mut s: Store = serde_json::from_str(json).unwrap();
            s.fix_language();
            s.language
        };
        assert_eq!(read(r#"{"theme": "auto", "connections": []}"#), "it");
        assert_eq!(read(r#"{"language": "en"}"#), "en");
        assert_eq!(read(r#"{"language": "auto"}"#), "auto");
        // the language of a newer version, not known here
        assert_eq!(read(r#"{"language": "fr"}"#), "it");
        assert_eq!(Store::default().language, "auto");
    }
}

#[cfg(test)]
mod folder_tests {
    use super::*;

    fn conn(id: u64, name: &str, folder: Option<u64>) -> ConnectionConfig {
        ConnectionConfig { id, name: name.into(), folder, ..Default::default() }
    }

    #[test]
    fn last_script_of_a_connection() {
        let dir = std::env::temp_dir().join(format!("dbnova-last-script-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let (a, b, c) = (dir.join("a.sql"), dir.join("b.sql"), dir.join("c.sql"));
        let mut s = Store::default();
        assert_eq!(s.last_script(1), None);
        std::fs::write(&a, "SELECT 1").unwrap();
        s.link_script(&a, 1);
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(&b, "SELECT 2").unwrap();
        s.link_script(&b, 1);
        std::fs::write(&c, "SELECT 3").unwrap();
        s.link_script(&c, 2);
        assert_eq!(s.last_script(1), Some(b.clone()));
        assert_eq!(s.last_script(2), Some(c.clone()));
        // a deleted file no longer counts (and its link goes at the next save)
        std::fs::remove_file(&b).unwrap();
        assert_eq!(s.last_script(1), Some(a.clone()));
        s.link_script(&c, 2);
        assert!(!s.script_conns.contains_key(&b.to_string_lossy().to_string()));
        // a settings file from before has no links
        let old: Store = serde_json::from_str(r#"{"connections": [], "max_rows": 200}"#).unwrap();
        assert!(old.script_conns.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folders_hold_connections_and_folders() {
        let mut s = Store { next_id: 10, ..Default::default() };
        let prod = s.new_folder("Produzione", None);
        let eu = s.new_folder("Europa", Some(prod));
        let test = s.new_folder("Test", None);
        s.connections = vec![conn(1, "zeta", None), conn(2, "Alfa", None), conn(3, "ordini", Some(eu)), conn(4, "clienti", Some(eu))];
        // alphabetical, folders first (the tree draws folders, then connections)
        let (f, c) = s.folder_items(None);
        assert_eq!(f.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Produzione", "Test"]);
        assert_eq!(c.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Alfa", "zeta"]);
        assert_eq!(s.folder_path(eu), "Produzione / Europa");
        // no folder inside itself or inside its own sub-folder
        assert!(!s.move_folder(prod, Some(eu)));
        assert!(!s.move_folder(prod, Some(prod)));
        assert!(s.move_folder(test, Some(prod)));
        assert!(s.move_connection(1, Some(test)));
        assert!(!s.move_connection(1, Some(999)), "no such folder");
        // exporting a part: only the folders that hold it, with their parents
        let names = |v: Vec<Folder>| v.into_iter().map(|f| f.name).collect::<Vec<_>>();
        assert_eq!(names(s.folders_for(&[3])), ["Produzione", "Europa"]);
        assert!(s.folders_for(&[2]).is_empty());
        let mut inside = s.connections_in(prod);
        inside.sort();
        assert_eq!(inside, [1, 3, 4], "connection 1 is in Test, now inside Produzione");
        // deleting: what was inside goes to the main level
        s.delete_folder(prod);
        assert!(s.folder(prod).is_none());
        assert_eq!(s.folder(eu).unwrap().parent, None);
        assert_eq!(s.folder(test).unwrap().parent, None);
        assert_eq!(s.connections[2].folder, Some(eu));
    }

    #[test]
    fn filter_opens_the_folders_that_hold_a_match() {
        let mut s = Store { next_id: 10, ..Default::default() };
        let prod = s.new_folder("Produzione", None);
        let eu = s.new_folder("Europa", Some(prod));
        let other = s.new_folder("Archivio", None);
        s.connections = vec![conn(1, "ordini", Some(eu)), conn(2, "clienti", Some(eu)), conn(3, "vecchio", Some(other)), conn(4, "locale", None)];
        let (f, c) = s.filtered("ordi");
        assert_eq!(c, [1].into_iter().collect());
        assert_eq!(f, [prod, eu].into_iter().collect());
        // a folder's name shows all it holds
        let (f, c) = s.filtered("europa");
        assert_eq!(c, [1, 2].into_iter().collect());
        assert_eq!(f, [prod, eu].into_iter().collect());
        let (f, c) = s.filtered("");
        assert_eq!((f.len(), c.len()), (3, 4));
    }

    #[test]
    fn files_without_folders_still_load_and_damaged_links_are_repaired() {
        let old: Store = serde_json::from_str(r#"{"connections":[{"id":1,"name":"a"}],"next_id":2}"#).unwrap();
        assert!(old.folders.is_empty() && old.connections[0].folder.is_none());
        let mut s: Store = serde_json::from_str(
            r#"{"connections":[{"id":1,"name":"a","folder":77}],"folders":[{"id":5,"name":"x","parent":6},{"id":6,"name":"y","parent":5}],"next_id":8}"#,
        )
        .unwrap();
        s.fix_folders();
        assert_eq!(s.connections[0].folder, None);
        assert!(s.folders.iter().any(|f| f.parent.is_none()), "the loop is broken");
        let (f, _) = s.folder_items(None);
        assert!(!f.is_empty());
    }
}

#[cfg(test)]
mod password_tests {
    use super::*;

    #[test]
    fn ssh_secrets_never_go_in_the_settings_file() {
        let mut c = ConnectionConfig::for_driver(driver("postgres"));
        c.id = 7;
        c.ssh = SshTunnel {
            enabled: true,
            host: "bastion.example".into(),
            user: "ops".into(),
            auth: SshAuth::Key,
            key_path: "C:/chiavi/id_ed25519".into(),
            host_key: Some("SHA256:lMtNsaCFv29lgVcES5yuo9xP9nN1x7bUkY0Q1E9Pubc".into()),
            secret: "Segreto-SSH-123".into(),
            ..Default::default()
        };
        c.via = Some("127.0.0.1:50000".parse().unwrap());
        // what Store::save writes
        let store = Store { connections: vec![c.clone()], ..Default::default() };
        let json = serde_json::to_string_pretty(&store).unwrap();
        assert!(!json.contains("Segreto-SSH-123"), "{json}");
        assert!(!json.contains("50000"), "the tunnel's local port is never saved");
        assert!(json.contains("bastion.example") && json.contains("id_ed25519") && json.contains("SHA256:lMtNsa"));
        let back: Store = serde_json::from_str(&json).unwrap();
        let b = &back.connections[0];
        assert!(b.ssh.enabled && b.ssh.secret.is_empty() && b.via.is_none());
        assert_eq!((b.ssh.auth, b.ssh.port, b.ssh.user.as_str()), (SshAuth::Key, 22, "ops"));
        // the log never shows it either
        assert!(!format!("{c:?}").contains("Segreto-SSH-123"));
        // files from before the tunnel: no tunnel, port 22, secret saved by default
        let old: ConnectionConfig = serde_json::from_str(r#"{"name": "vecchia", "kind": "Postgres", "host": "db"}"#).unwrap();
        assert!(!old.ssh.enabled && old.ssh.port == 22 && old.ssh.save_secret && !old.uses_tunnel());
        // a tunnel only for server connections
        let mut f = ConnectionConfig::for_driver(driver("sqlite"));
        f.ssh.enabled = true;
        assert!(!f.uses_tunnel());
    }

    #[test]
    fn passwords_come_out_of_addresses() {
        let (u, p) = split_url_password("mongodb://ann:p%40ss%3Aw@h1:27017,h2/db?tls=true");
        assert_eq!(u, "mongodb://ann@h1:27017,h2/db?tls=true");
        assert_eq!(p.as_deref(), Some("p@ss:w"));
        assert_eq!(join_url_password(&u, "p@ss:w"), "mongodb://ann:p%40ss%3Aw@h1:27017,h2/db?tls=true");
        assert_eq!(split_url_password("postgresql://h/db"), ("postgresql://h/db".into(), None));
        assert_eq!(split_url_password("mysql://root@h/db"), ("mysql://root@h/db".into(), None));
        let (u, p) = split_url_password("Server=h;User Id=sa;Password=Ab;c;Encrypt=true");
        assert_eq!((u.as_str(), p.as_deref()), ("Server=h;User Id=sa;c;Encrypt=true", Some("Ab")));
        assert_eq!(split_url_password(&join_url_password("Server=h;User Id=sa", "x;y")).1.as_deref(), Some("x;y"));
        // SQL Server: put back so that the driver reads it ('}' and quotes too), and taken out again
        for pw in ["x;y", "a;b}", "{a}", "\"q\"", "'s'", " sp ", "=eq", "semplice"] {
            let joined = join_url_password("Server=h;User Id=sa", pw);
            tiberius::Config::from_ado_string(&joined).unwrap_or_else(|e| panic!("{joined}: {e}"));
            assert_eq!(ado_pairs(&joined).and_then(|p| p.into_iter().find(|p| p.key == "password")).map(|p| p.value).as_deref(), Some(pw), "{joined}");
            assert_eq!(split_url_password(&joined), ("Server=h;User Id=sa".to_string(), Some(pw.to_string())), "{joined}");
        }
        let (u, p) = split_url_password("Server=h;Password=\"a;b\"\"c\";Encrypt=true");
        assert_eq!((u.as_str(), p.as_deref()), ("Server=h;Encrypt=true", Some("a;b\"c")));
        assert!(url_has_user("mongodb://ann@h") && !url_has_user("mongodb://h") && url_has_user("Server=h;User Id=sa"));
    }

    /// PostgreSQL passwords as ?password=… and in key=value strings: moved out like the others,
    /// and put back so that the driver reads the same password.
    #[test]
    fn postgres_passwords_in_query_and_key_value_strings() {
        let cases = [
            ("postgresql://app@db.example.test/x?password=S3gr%26ta&sslmode=require", "postgresql://app@db.example.test/x?sslmode=require", "S3gr&ta"), // controllo-pubblico:ok
            ("postgresql://db.example.test/x?user=app&password=pw", "postgresql://db.example.test/x?user=app", "pw"),
            ("host=db.example.test user=app password='a b\\'c\\\\d' dbname=x", "host=db.example.test user=app dbname=x", "a b'c\\d"),
            ("host=db.example.test password = semplice", "host=db.example.test", "semplice"),
        ];
        for (url, without, pw) in cases {
            let (u, p) = split_url_password(url);
            assert_eq!((u.as_str(), p.as_deref()), (without, Some(pw)), "{url}");
            // back together, the driver reads the same password
            let joined = join_url_password(&u, pw);
            let c: ::postgres::Config = joined.parse().unwrap_or_else(|e| panic!("{joined}: {e}"));
            assert_eq!(c.get_password(), Some(pw.as_bytes()), "{joined}");
            assert_eq!(split_url_password(&joined), (u.clone(), Some(pw.to_string())), "{joined}");
        }
        // nothing to take
        assert_eq!(split_url_password("host=h user=u dbname=x"), ("host=h user=u dbname=x".into(), None));
        assert_eq!(split_url_password("postgresql://u@h/db?sslmode=require"), ("postgresql://u@h/db?sslmode=require".into(), None));
        // the other secrets, only for exports
        assert_eq!(strip_url_secrets("postgresql://u:p@h/db?sslpassword=k&application_name=a"), "postgresql://u@h/db?application_name=a");
        assert_eq!(strip_url_secrets("host=h sslpassword='k k' user=u"), "host=h user=u");
        assert_eq!(strip_url_secrets("mongodb://h/?authMechanism=PLAIN"), "mongodb://h/?authMechanism=PLAIN");
    }

    #[test]
    fn old_files_lose_their_clear_passwords() {
        let mut s = Store::default();
        let mut a = ConnectionConfig { id: 1, name: "a".into(), kind: DriverKind::Postgres, user: "u".into(), password: "one".into(), ..Default::default() };
        let b = ConnectionConfig { id: 2, name: "b".into(), kind: DriverKind::MongoDb, use_url: true, url: "mongodb://u:two@h/".into(), save_password: false, ..Default::default() };
        let c = ConnectionConfig { id: 3, name: "c".into(), kind: DriverKind::MySql, user: "u".into(), password: "three".into(), ..Default::default() };
        a.save_password = true;
        s.connections = vec![a, b, c];
        let mut kept = std::collections::HashMap::new();
        let (moved, failed, changed) = s.migrate_passwords(|id, pw| if id == 3 { Err("archivio non disponibile".into()) } else { kept.insert(id, pw.to_string()); Ok(()) });
        assert!(changed);
        assert_eq!(moved, 2);
        assert_eq!(kept.get(&1).map(String::as_str), Some("one"));
        assert_eq!(kept.get(&2).map(String::as_str), Some("two"), "password from the address");
        assert_eq!(failed, vec!["c: archivio non disponibile".to_string()]);
        assert!(!failed[0].contains("three"), "no password in messages");
        assert_eq!(s.connections[1].url, "mongodb://u@h/");
        // what would be written: only the old one that failed keeps its password (until moved)
        let text = s.disk_text().unwrap();
        assert!(!text.contains("one") && !text.contains("two") && text.contains("three"));
        // the worker gets the password back in the address
        assert_eq!(s.connections[1].for_connecting().url, "mongodb://u:two@h/");
        assert!(!s.connections[1].needs_password_prompt());
    }

    /// A pre-0.5 connections.json in a temporary folder, migrated to this system's real password
    /// store (Windows: Credential Manager), then read back. Run alone: it sets DBNOVA_DATA_DIR.
    #[test]
    #[ignore]
    fn migration_end_to_end() {
        let dir = std::env::temp_dir().join(format!("dbnova-migration-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        unsafe { std::env::set_var("DBNOVA_DATA_DIR", &dir) };
        // fixed test-only ids, cleaned before and after (a failed run leaves nothing behind for long)
        let id = 9_100_000_026_884u64;
        let _ = crate::secrets::delete(id);
        let _ = crate::secrets::delete(id + 1);
        let old = format!(
            r#"{{"connections":[{{"id":{id},"name":"prova","driver_id":"postgres","kind":"Postgres","user":"u","password":"Segreta-di-prova!","save_password":true}},
               {{"id":{},"name":"url","driver_id":"mongodb","kind":"MongoDb","use_url":true,"url":"mongodb://u:Url-segreta@h/","save_password":false}}],"next_id":3}}"#,
            id + 1
        );
        std::fs::write(dir.join("connections.json"), old).unwrap();
        let mut s = Store::load().unwrap();
        let (moved, failed, changed) = s.migrate_passwords(|i, pw| crate::secrets::set(i, pw).map_err(|e| e.to_string()));
        assert_eq!((moved, failed.len(), changed), (2, 0, true));
        s.save();
        let text = std::fs::read_to_string(dir.join("connections.json")).unwrap();
        assert!(!text.contains("Segreta-di-prova") && !text.contains("Url-segreta"), "{text}");
        assert_eq!(crate::secrets::get(id).unwrap().as_deref(), Some("Segreta-di-prova!"));
        assert_eq!(crate::secrets::get(id + 1).unwrap().as_deref(), Some("Url-segreta"));
        // a second start finds nothing more to move
        let mut again = Store::load().unwrap();
        assert_eq!(again.migrate_passwords(|_, _| Ok(())), (0, vec![], false));
        crate::secrets::delete(id).unwrap();
        crate::secrets::delete(id + 1).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A password typed while the password store is locked (master password not given yet) or
    /// failing never goes in connections.json: it waits in memory and is saved when the store
    /// opens.
    #[test]
    fn locked_or_failing_store_never_writes_passwords_in_the_file() {
        use crate::secrets::SecretError;
        let mut s = Store::default();
        let a = ConnectionConfig { id: 1, name: "a".into(), kind: DriverKind::Postgres, user: "u".into(), password: "Nuova-segreta-1".into(), save_password: true, ..Default::default() };
        let mut b = ConnectionConfig { id: 2, name: "b".into(), kind: DriverKind::MySql, user: "u".into(), password: "Nuova-segreta-2".into(), save_password: true, ..Default::default() };
        b.ssh = SshTunnel { enabled: true, host: "ssh.esempio.test".into(), user: "u".into(), secret: "Segreto-ssh-3".into(), ..Default::default() };
        s.connections = vec![a.clone(), b.clone()];
        assert_eq!(s.keep_password(&a, |_, _| Err(SecretError::Locked)), Err(SecretError::Locked));
        assert!(s.keep_password(&b, |_, _| Err(SecretError::Failed("portachiavi non disponibile".into()))).is_err());
        assert_eq!(s.keep_ssh_secret(&b, |_, _| Err(SecretError::Locked)), Err(SecretError::Locked));
        let text = s.disk_text().unwrap();
        assert!(!text.contains("Nuova-segreta") && !text.contains("Segreto-ssh"), "{text}");
        // still there for this session
        assert_eq!(s.connections[0].password, "Nuova-segreta-1");
        // the store opens (master password given): they all go there
        let (mut pw, mut ssh) = (std::collections::HashMap::new(), std::collections::HashMap::new());
        let (saved, failed) = s.flush_unsaved(
            |id, p| {
                pw.insert(id, p.to_string());
                Ok(())
            },
            |id, p| {
                ssh.insert(id, p.to_string());
                Ok(())
            },
        );
        assert_eq!((saved, failed), (3, vec![]));
        assert_eq!(pw.get(&1).map(String::as_str), Some("Nuova-segreta-1"));
        assert_eq!(pw.get(&2).map(String::as_str), Some("Nuova-segreta-2"));
        assert_eq!(ssh.get(&2).map(String::as_str), Some("Segreto-ssh-3"));
        assert!(s.unsaved_pw.is_empty() && s.unsaved_ssh.is_empty());
        assert_eq!(s.flush_unsaved(|_, _| panic!("nothing left"), |_, _| panic!("nothing left")), (0, vec![]));
        // saved fine the first time: nothing waits
        assert!(s.keep_password(&a, |_, _| Ok(())).is_ok() && s.unsaved_pw.is_empty());
    }

    /// Clear passwords left in connections.json by older versions: not lost while the store is
    /// locked, gone from the file once they are moved. A password changed in the meantime
    /// replaces the old clear copy right away.
    #[test]
    fn old_clear_passwords_leave_the_file_once_moved() {
        use crate::secrets::SecretError;
        let mut s = Store::default();
        s.connections = vec![
            ConnectionConfig { id: 5, name: "vecchia".into(), kind: DriverKind::Postgres, user: "u".into(), password: "Vecchia-in-chiaro".into(), save_password: true, ..Default::default() },
            ConnectionConfig { id: 6, name: "cambiata".into(), kind: DriverKind::MySql, user: "u".into(), password: "Altra-in-chiaro".into(), save_password: true, ..Default::default() },
        ];
        let (moved, failed, changed) = s.migrate_passwords(|_, _| Err(SecretError::Locked.to_string()));
        assert_eq!((moved, failed.len(), changed), (0, 2, true));
        let text = s.disk_text().unwrap();
        assert!(text.contains("Vecchia-in-chiaro") && text.contains("Altra-in-chiaro"), "not lost while locked");
        // the second one gets a new password while still locked: no clear copy any more
        s.connections[1].password = "Cambiata-adesso".into();
        let changed = s.connections[1].clone();
        assert!(s.keep_password(&changed, |_, _| Err(SecretError::Locked)).is_err());
        let text = s.disk_text().unwrap();
        assert!(text.contains("Vecchia-in-chiaro") && !text.contains("Altra-in-chiaro") && !text.contains("Cambiata-adesso"), "{text}");
        // unlocked: moved, and the file has no password left
        let mut kept = Vec::new();
        let (saved, _) = s.flush_unsaved(
            |id, p| {
                kept.push((id, p.to_string()));
                Ok(())
            },
            |_, _| Ok(()),
        );
        assert_eq!(saved, 2);
        assert_eq!(kept, vec![(5, "Vecchia-in-chiaro".to_string()), (6, "Cambiata-adesso".to_string())]);
        let text = s.disk_text().unwrap();
        assert!(!text.contains("in-chiaro") && !text.contains("Cambiata"), "{text}");
    }

    /// connections.json is replaced in one step and, on macOS/Linux, only the user can read it
    /// (also when the old file was readable by others).
    #[test]
    fn settings_file_is_private() {
        let dir = std::env::temp_dir().join(format!("dbnova-settings-private-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("connections.json");
        std::fs::write(&f, "{}").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        let mut s = Store::default();
        s.connections.push(ConnectionConfig { id: 1, name: "a".into(), kind: DriverKind::Postgres, password: "Mai-nel-file".into(), save_password: true, ..Default::default() });
        s.save_to(&f).unwrap();
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(text.contains("\"name\": \"a\"") && !text.contains("Mai-nel-file"));
        assert!(!dir.join("connections.json.tmp").exists(), "the temporary file is renamed");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod look_only_tests {
    use super::*;

    /// Screenshot and demo runs: connections and settings, session, snippets, the password file
    /// and the history leave nothing in the data folder; the sample database is a temporary copy.
    #[test]
    fn look_only_runs_write_nothing() {
        let dir = std::env::temp_dir().join(format!("dbnova-look-only-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store { connections: vec![ConnectionConfig { id: 1, name: "prova".into(), ..Default::default() }], ..Default::default() };
        let session = crate::session::Saved { version: crate::session::VERSION, ..Default::default() };

        TEST_LOOK_ONLY.with(|t| t.set(true));
        store.save_to(&dir.join("connections.json")).unwrap();
        crate::session::save_to(&dir.join("session.json"), &session).unwrap();
        crate::secrets::write_private(&dir.join("snippets.json"), b"[]").unwrap();
        let _ = crate::secrets::FileStore::new(dir.clone(), 1000).set(1, "segreta-di-prova");
        // (the file would be made right here, before the history's thread starts)
        let h = crate::history::History::open(Some(dir.join("history.db")), crate::history::Keep { days: 0, max: 0 }, None);
        let in_memory = h.path.is_none();
        drop(h);
        let sample = crate::sample::sample_path();
        let in_dir = |d: &std::path::Path| std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect::<Vec<_>>();
        let left = in_dir(&dir);
        TEST_LOOK_ONLY.with(|t| t.set(false));

        assert!(left.is_empty(), "scritti nella cartella dati: {left:?}");
        assert!(in_memory, "la cronologia deve restare in memoria");
        assert!(sample.starts_with(std::env::temp_dir().join("dbnova-demo")), "{}", sample.display());
        // the same calls write when the run isn't look-only
        store.save_to(&dir.join("connections.json")).unwrap();
        crate::session::save_to(&dir.join("session.json"), &session).unwrap();
        let mut written = in_dir(&dir);
        written.sort();
        assert_eq!(written, ["connections.json", "session.json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
