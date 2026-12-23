//! Database sessions. Every live connection runs on its own thread so the window never freezes.

pub mod csv;
pub mod ddl;
pub mod export;
pub mod import;
#[cfg(test)]
mod it;
pub mod mongo;
pub mod mongo_wire;
pub mod mssql;
pub mod mysql;
pub mod mysql_tls;
pub mod net;
pub mod own;
pub mod postgres;
pub mod shell;
pub mod sqlite;
pub mod ssh;
pub mod tls;

use crate::model::{ConnectionConfig, DriverKind};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, serde::Serialize, serde::Deserialize)]
pub enum NodeKind {
    Database,
    Schema,
    Folder,
    Table,
    View,
    Collection,
    Column,
    Index,
    Trigger,
    Sequence,
    Info,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Seg {
    pub kind: NodeKind,
    pub name: String,
}

impl Seg {
    pub fn new(kind: NodeKind, name: impl Into<String>) -> Self {
        Self { kind, name: name.into() }
    }
}

/// A name or a note in the tree. Dbnova's own are translated where they're shown, so an open tree
/// follows the language at once. What a folder is comes from its `seg`, never from this text.
#[derive(Clone, Debug)]
pub enum Label {
    /// as the server says it
    Server(String),
    Own(fn() -> &'static str),
    /// about how many rows
    Rows(String),
}

impl Label {
    pub fn text(&self) -> std::borrow::Cow<'_, str> {
        match self {
            Label::Server(s) => s.into(),
            Label::Own(f) => f().into(),
            Label::Rows(n) if n == "1" => t!("~1 riga").into(),
            Label::Rows(n) => tf!("~{n} righe", n = n).into(),
        }
    }
}

impl From<String> for Label {
    fn from(s: String) -> Self {
        Label::Server(s)
    }
}

impl From<&str> for Label {
    fn from(s: &str) -> Self {
        Label::Server(s.into())
    }
}

#[derive(Clone, Debug)]
pub struct NodeInfo {
    pub seg: Seg,
    pub label: Label,
    pub detail: Label,
    pub leaf: bool,
}

impl NodeInfo {
    /// `id` is the code that says which folder it is, `label` its name on screen: `|| t!("Viste")`.
    pub fn folder(id: &str, label: fn() -> &'static str) -> Self {
        Self { seg: Seg::new(NodeKind::Folder, id), label: Label::Own(label), detail: "".into(), leaf: false }
    }
    pub fn node(kind: NodeKind, name: impl Into<String>, detail: impl Into<Label>, leaf: bool) -> Self {
        let name = name.into();
        Self { seg: Seg::new(kind, name.clone()), label: name.into(), detail: detail.into(), leaf }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ResultSet {
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
    /// Pretty JSON per row, for document databases.
    pub documents: Option<Vec<String>>,
    pub affected: Option<u64>,
    pub message: Option<String>,
    pub truncated: bool,
    pub elapsed_ms: u128,
}

impl ResultSet {
    pub fn message(title: &str, msg: impl Into<String>) -> Self {
        Self { title: title.into(), message: Some(msg.into()), ..Default::default() }
    }
}

pub type DbResult<T> = Result<T, String>;

#[derive(Clone, Debug, Default)]
pub struct ColMeta {
    pub name: String,
    pub data_type: String,
    pub not_null: bool,
    pub pk: bool,
    pub auto_inc: bool,
    pub default: String,
}

/// `table.column` points to `ref_table.ref_column`.
#[derive(Clone, Debug, Default)]
pub struct FkMeta {
    pub table: String,
    pub column: String,
    pub ref_table: String,
    pub ref_column: String,
}

#[derive(Clone, Debug, Default)]
pub struct TableMeta {
    pub name: String,
    pub kind: String,
    pub columns: Vec<ColMeta>,
    /// Keys of this table pointing to other tables.
    pub fks: Vec<FkMeta>,
    /// Keys of other tables pointing to this one.
    pub refs: Vec<FkMeta>,
    pub indexes: Vec<(String, String)>,
    pub ddl: String,
}

impl TableMeta {
    pub fn editable(&self) -> bool {
        self.kind != "VIEW"
    }
}

/// Column name → value (None = NULL).
pub type Values = Vec<(String, Option<String>)>;

/// Edits made in the data grid, to be written to the database.
#[derive(Clone, Debug, Default)]
pub struct Changes {
    /// (row key, new values)
    pub updates: Vec<(Values, Values)>,
    pub inserts: Vec<Values>,
    pub deletes: Vec<Values>,
    /// statements run first, in the same transaction (an import's CREATE TABLE)
    pub pre: Vec<String>,
}

impl Changes {
    pub fn summary(&self) -> String {
        tf!(
            "Salvato. Righe modificate: {modificate}, aggiunte: {aggiunte}, eliminate: {eliminate}",
            modificate = self.updates.len(),
            aggiunte = self.inserts.len(),
            eliminate = self.deletes.len(),
        )
    }
}

pub fn sql_literal(kind: DriverKind, v: &Option<String>) -> String {
    match v {
        None => "NULL".into(),
        Some(s) => match kind {
            DriverKind::SqlServer => format!("N'{}'", s.replace('\'', "''")),
            DriverKind::MySql => format!("'{}'", s.replace('\\', "\\\\").replace('\'', "''")),
            _ => format!("'{}'", s.replace('\'', "''")),
        },
    }
}

/// The n-th parameter marker (1-based): $1 (PostgreSQL), @P1 (SQL Server), ? (MySQL, SQLite).
pub fn placeholder(kind: DriverKind, n: usize) -> String {
    match kind {
        DriverKind::Postgres => format!("${n}"),
        DriverKind::SqlServer => format!("@P{n}"),
        _ => "?".into(),
    }
}

/// A statement whose values travel as parameters, never inside the SQL text.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamStmt {
    pub sql: String,
    pub params: Vec<Option<String>>,
    /// must change at least one row (a row that vanished meanwhile stops the save)
    pub must_hit: bool,
}

/// "col1 = $1 AND col2 IS NULL", values appended to `params`.
fn where_params(kind: DriverKind, key: &Values, params: &mut Vec<Option<String>>) -> String {
    key.iter()
        .map(|(c, v)| match v {
            None => format!("{} IS NULL", quote_ident(kind, c)),
            Some(_) => {
                params.push(v.clone());
                format!("{} = {}", quote_ident(kind, c), placeholder(kind, params.len()))
            }
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// The grid's (and the import's) DELETE, UPDATE and INSERT statements, with parameters.
pub fn build_statements(kind: DriverKind, qualified: &str, ch: &Changes) -> Vec<ParamStmt> {
    let mut out = Vec::new();
    for key in &ch.deletes {
        let mut params = Vec::new();
        let w = where_params(kind, key, &mut params);
        out.push(ParamStmt { sql: format!("DELETE FROM {qualified} WHERE {w}"), params, must_hit: true });
    }
    for (key, vals) in &ch.updates {
        if vals.is_empty() {
            continue;
        }
        let mut params = Vec::new();
        let set = vals
            .iter()
            .map(|(c, v)| {
                params.push(v.clone());
                format!("{} = {}", quote_ident(kind, c), placeholder(kind, params.len()))
            })
            .collect::<Vec<_>>()
            .join(", ");
        let w = where_params(kind, key, &mut params);
        out.push(ParamStmt { sql: format!("UPDATE {qualified} SET {set} WHERE {w}"), params, must_hit: true });
    }
    for vals in &ch.inserts {
        let mut params = Vec::new();
        let sql = if vals.is_empty() {
            match kind {
                DriverKind::MySql => format!("INSERT INTO {qualified} () VALUES ()"),
                _ => format!("INSERT INTO {qualified} DEFAULT VALUES"),
            }
        } else {
            let cols = vals.iter().map(|(c, _)| quote_ident(kind, c)).collect::<Vec<_>>().join(", ");
            let v = vals
                .iter()
                .map(|(_, v)| {
                    params.push(v.clone());
                    placeholder(kind, params.len())
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("INSERT INTO {qualified} ({cols}) VALUES ({v})")
        };
        out.push(ParamStmt { sql, params, must_hit: false });
    }
    out
}

/// The top of a server connection's tree: Database, Utenti, Amministrazione,
/// Informazioni di sistema.
pub fn server_folders() -> Vec<NodeInfo> {
    vec![
        NodeInfo::folder("databases", || tc!("più di uno", "Database")),
        NodeInfo::folder("users", || t!("Utenti")),
        NodeInfo::folder("admin", || t!("Amministrazione")),
        NodeInfo::folder("sysinfo", || t!("Informazioni di sistema")),
    ]
}

pub fn info_node(id: &str, label: fn() -> &'static str) -> NodeInfo {
    NodeInfo { seg: Seg::new(NodeKind::Info, id), label: Label::Own(label), detail: "".into(), leaf: true }
}

/// "Databases > <db> > rest…" → (db, rest).
pub fn split_db(path: &[Seg]) -> Option<(&str, &[Seg])> {
    match path {
        [f, d, rest @ ..] if f.kind == NodeKind::Folder && f.name == "databases" && d.kind == NodeKind::Database => Some((d.name.as_str(), rest)),
        _ => None,
    }
}

/// Drops a leading "Databases" folder (MySQL paths start at the database node).
pub fn strip_dbs(path: &[Seg]) -> &[Seg] {
    match path {
        [f, rest @ ..] if f.kind == NodeKind::Folder && f.name == "databases" => rest,
        _ => path,
    }
}

/// SQL for the Amministrazione / Informazioni di sistema entries: (title, query).
pub fn info_sql(kind: DriverKind, id: &str) -> Option<(&'static str, &'static str)> {
    Some(match (kind, id) {
        (DriverKind::MySql, "sessions") => (t!("Sessioni"), "SHOW FULL PROCESSLIST"),
        (DriverKind::MySql, "session_status") => (t!("Stato della sessione"), "SHOW SESSION STATUS"),
        (DriverKind::MySql, "status") => (t!("Stato globale"), "SHOW GLOBAL STATUS"),
        (DriverKind::MySql, "session_variables") => (t!("Variabili della sessione"), "SHOW SESSION VARIABLES"),
        (DriverKind::MySql, "variables") => (t!("Variabili globali"), "SHOW GLOBAL VARIABLES"),
        (DriverKind::MySql, "engines") => (t!("Motori di archiviazione"), "SHOW ENGINES"),
        (DriverKind::MySql, "charsets") => (t!("Set di caratteri"), "SHOW CHARACTER SET"),
        (DriverKind::MySql, "privileges") => (t!("Privilegi degli utenti"), "SELECT * FROM information_schema.USER_PRIVILEGES ORDER BY GRANTEE, PRIVILEGE_TYPE"),
        (DriverKind::MySql, "plugins") => (t!("Plugin"), "SHOW PLUGINS"),
        (DriverKind::Postgres, "sessions") => (t!("Sessioni"), "SELECT pid, usename, datname, client_addr, state, backend_start, query FROM pg_stat_activity ORDER BY backend_start"),
        (DriverKind::Postgres, "locks") => (t!("Lock"), "SELECT l.pid, l.locktype, l.mode, l.granted, l.relation::regclass AS oggetto, a.usename, a.query FROM pg_locks l LEFT JOIN pg_stat_activity a ON a.pid = l.pid ORDER BY l.pid"),
        (DriverKind::Postgres, "settings") => (t!("Impostazioni"), "SELECT name, setting, unit, category, short_desc FROM pg_settings ORDER BY category, name"),
        (DriverKind::Postgres, "db_stats") => (t!("Statistiche dei database"), "SELECT datname, numbackends, xact_commit, xact_rollback, blks_read, blks_hit, tup_returned, tup_fetched, tup_inserted, tup_updated, tup_deleted FROM pg_stat_database WHERE datname IS NOT NULL ORDER BY datname"),
        (DriverKind::Postgres, "extensions") => (t!("Estensioni"), "SELECT name, default_version, installed_version, comment FROM pg_available_extensions ORDER BY installed_version IS NULL, name"),
        (DriverKind::Postgres, "privileges") => (t!("Privilegi degli utenti"), "SELECT grantee, table_schema, table_name, privilege_type FROM information_schema.role_table_grants WHERE table_schema NOT IN ('pg_catalog', 'information_schema') ORDER BY grantee, table_schema, table_name"),
        (DriverKind::SqlServer, "sessions") => (t!("Sessioni"), "SELECT session_id, login_name, host_name, program_name, status, login_time FROM sys.dm_exec_sessions WHERE is_user_process = 1"),
        (DriverKind::SqlServer, "settings") => (t!("Configurazione"), "SELECT name, value_in_use, description FROM sys.configurations ORDER BY name"),
        (DriverKind::SqlServer, "db_files") => (t!("File dei database"), "SELECT DB_NAME(database_id) AS database_name, name, type_desc, physical_name, size * 8 / 1024 AS size_mb FROM sys.master_files ORDER BY database_name"),
        (DriverKind::SqlServer, "privileges") => (t!("Privilegi degli utenti"), "SELECT pr.name AS login, pe.permission_name, pe.state_desc, pe.class_desc FROM sys.server_permissions pe JOIN sys.server_principals pr ON pe.grantee_principal_id = pr.principal_id ORDER BY pr.name"),
        _ => return None,
    })
}

/// Dashboard numbers, named the same for every database: `sessions_active`, `sessions_idle`,
/// `sessions_total` (now); `tx_commit`, `tx_rollback`, `tx_total`, `io_read`, `io_hit`, `op_*`,
/// `net_in`, `net_out` (running totals since the server started; the dashboard turns them into
/// rates per second).
pub type Stats = Vec<(String, f64)>;

pub fn stats_sql(kind: DriverKind) -> Option<&'static str> {
    Some(match kind {
        DriverKind::Postgres => {
            "SELECT (SELECT count(*) FROM pg_stat_activity WHERE state = 'active') AS sessions_active, \
             (SELECT count(*) FROM pg_stat_activity WHERE state LIKE 'idle%') AS sessions_idle, \
             (SELECT count(*) FROM pg_stat_activity) AS sessions_total, \
             sum(xact_commit) AS tx_commit, sum(xact_rollback) AS tx_rollback, sum(blks_read) AS io_read, sum(blks_hit) AS io_hit \
             FROM pg_stat_database"
        }
        DriverKind::MySql => {
            "SHOW GLOBAL STATUS WHERE Variable_name IN ('Threads_running', 'Threads_connected', 'Com_commit', 'Com_rollback', \
             'Innodb_buffer_pool_reads', 'Innodb_buffer_pool_read_requests', 'Bytes_received', 'Bytes_sent')"
        }
        DriverKind::SqlServer => {
            "SELECT (SELECT COUNT(*) FROM sys.dm_exec_sessions WHERE is_user_process = 1 AND status = 'running') AS sessions_active, \
             (SELECT COUNT(*) FROM sys.dm_exec_sessions WHERE is_user_process = 1 AND status = 'sleeping') AS sessions_idle, \
             (SELECT COUNT(*) FROM sys.dm_exec_sessions WHERE is_user_process = 1) AS sessions_total, \
             (SELECT MAX(cntr_value) FROM sys.dm_os_performance_counters WHERE RTRIM(counter_name) = 'Transactions/sec' AND RTRIM(instance_name) = '_Total') AS tx_total, \
             (SELECT MAX(cntr_value) FROM sys.dm_os_performance_counters WHERE RTRIM(counter_name) = 'Page reads/sec') AS io_read, \
             (SELECT MAX(cntr_value) FROM sys.dm_os_performance_counters WHERE RTRIM(counter_name) = 'Page lookups/sec') AS io_hit"
        }
        _ => return None,
    })
}

/// Reads the dashboard numbers out of the `stats_sql` result.
pub fn stats_from(rs: &ResultSet) -> Stats {
    let num = |v: &Option<String>| v.as_deref().and_then(|s| s.trim().parse::<f64>().ok());
    let mut out: Stats = Vec::new();
    if rs.columns.len() == 2 && rs.columns[0].eq_ignore_ascii_case("Variable_name") {
        // MySQL: one row per status variable
        for r in &rs.rows {
            let name = r[0].clone().unwrap_or_default();
            let key = match name.to_ascii_lowercase().as_str() {
                "threads_running" => "sessions_active",
                "threads_connected" => "sessions_total",
                "com_commit" => "tx_commit",
                "com_rollback" => "tx_rollback",
                "innodb_buffer_pool_reads" => "io_read",
                "innodb_buffer_pool_read_requests" => "io_hit",
                "bytes_received" => "net_in",
                "bytes_sent" => "net_out",
                _ => continue,
            };
            if let Some(v) = num(&r[1]) {
                out.push((key.into(), v));
            }
        }
        let get = |k: &str, o: &Stats| o.iter().find(|x| x.0 == k).map(|x| x.1);
        if let (Some(t), Some(a)) = (get("sessions_total", &out), get("sessions_active", &out)) {
            // Threads_running also counts server threads: never more active than connected
            let a = a.min(t);
            out.retain(|x| x.0 != "sessions_active");
            out.push(("sessions_active".into(), a));
            out.push(("sessions_idle".into(), (t - a).max(0.0)));
        }
    } else if let Some(r) = rs.rows.first() {
        for (c, v) in rs.columns.iter().zip(r) {
            if let Some(v) = num(v) {
                out.push((c.to_ascii_lowercase(), v));
            }
        }
    }
    out
}

/// "Crea nuovo utente": MySQL users have a host they may connect from ('%' = anywhere),
/// PostgreSQL roles may get CREATEDB, SQL Server gets a server login.
/// PostgreSQL "Crea nuovo utente": the password in the form the server stores, computed here, so
/// the password itself never appears in the statement (which the server may write to its log,
/// and shows in pg_stat_activity): SCRAM-SHA-256 from PostgreSQL 10, the md5 form before (9.x
/// doesn't know SCRAM: it would keep that text as the password).
pub fn pg_password_verifier(name: &str, password: &str, version: (u32, u32, u32)) -> String {
    if version.0 >= 10 {
        postgres_protocol::password::scram_sha_256(password.as_bytes())
    } else {
        postgres_protocol::password::md5(password.as_bytes(), name)
    }
}

/// "Crea nuovo utente". For PostgreSQL `password` is the verifier (`pg_password_verifier`).
pub fn create_user_sql(kind: DriverKind, name: &str, password: &str, host: &str, create_db: bool) -> String {
    let lit = |s: &str| sql_literal(kind, &Some(s.to_string()));
    match kind {
        DriverKind::MySql => format!("CREATE USER {}@{} IDENTIFIED BY {}", lit(name), lit(host), lit(password)),
        DriverKind::Postgres => format!("CREATE ROLE {} WITH LOGIN PASSWORD {}{}", quote_ident(kind, name), lit(password), if create_db { " CREATEDB" } else { "" }),
        _ => format!("CREATE LOGIN {} WITH PASSWORD = {}", quote_ident(kind, name), lit(password)),
    }
}

/// "Elimina utente": `node` is the name shown under Utenti (MySQL: user@host).
pub fn drop_user_sql(kind: DriverKind, node: &str) -> String {
    match kind {
        DriverKind::MySql => {
            let (u, h) = node.rsplit_once('@').unwrap_or((node, "%"));
            let lit = |s: &str| sql_literal(kind, &Some(s.to_string()));
            format!("DROP USER {}@{}", lit(u), lit(h))
        }
        DriverKind::Postgres => format!("DROP ROLE {}", quote_ident(kind, node)),
        _ => format!("DROP LOGIN {}", quote_ident(kind, node)),
    }
}

/// Names used by the editor's suggestions.
#[derive(Clone, Debug, Default)]
pub struct Names {
    pub schemas: Vec<String>,
    pub tables: Vec<String>,
    /// lower-case table name → columns
    pub columns: std::collections::HashMap<String, Vec<String>>,
    /// MongoDB: database → collections
    pub mongo_dbs: std::collections::BTreeMap<String, Vec<String>>,
    /// MongoDB: collection → field names (sampled)
    pub mongo_fields: std::collections::HashMap<String, Vec<String>>,
    /// Navigator paths of the databases, schemas, tables, views and collections found (for the
    /// command palette)
    pub objects: Vec<Vec<Seg>>,
}

/// Walks the navigator tree (bounded) to learn table, column and collection names.
pub fn gather_names(s: &mut dyn Session, kind: DriverKind, default_db: &str) -> Names {
    let mut n = Names::default();
    let Ok(root) = s.children(&[]) else { return n };
    if kind == DriverKind::MongoDb {
        let mut fields_budget = 40;
        for d in root.iter().filter(|x| x.seg.kind == NodeKind::Database).take(20) {
            let nodes = s.children(&[d.seg.clone()]).unwrap_or_default();
            n.objects.push(vec![d.seg.clone()]);
            n.objects.extend(nodes.iter().filter(|c| c.seg.kind == NodeKind::Collection).map(|c| vec![d.seg.clone(), c.seg.clone()]));
            let colls: Vec<String> = nodes.into_iter().map(|c| c.seg.name).collect();
            for c in &colls {
                if fields_budget == 0 || n.mongo_fields.contains_key(c) {
                    continue;
                }
                fields_budget -= 1;
                let path = [d.seg.clone(), Seg::new(NodeKind::Collection, c.clone()), Seg::new(NodeKind::Folder, "fields")];
                if let Ok(f) = s.children(&path) {
                    n.mongo_fields.insert(c.clone(), f.into_iter().map(|x| x.seg.name).collect());
                }
            }
            n.mongo_dbs.insert(d.seg.name.clone(), colls);
        }
        return n;
    }
    let mut table_paths: Vec<Vec<Seg>> = Vec::new();
    walk_names(s, kind, default_db, Vec::new(), root, 0, &mut n, &mut table_paths);
    n.objects.extend(table_paths.iter().cloned());
    for (i, p) in table_paths.iter().enumerate() {
        let name = p.last().map(|x| x.name.clone()).unwrap_or_default();
        if !n.tables.contains(&name) {
            n.tables.push(name.clone());
        }
        if i < 80 {
            if let Ok(cols) = s.children(p) {
                n.columns.insert(name.to_lowercase(), cols.into_iter().filter(|c| c.seg.kind == NodeKind::Column).map(|c| c.seg.name).collect());
            }
        }
    }
    n
}

/// Finds table folders under databases / schemas, a few levels deep.
#[allow(clippy::too_many_arguments)]
fn walk_names(
    s: &mut dyn Session,
    kind: DriverKind,
    default_db: &str,
    path: Vec<Seg>,
    kids: Vec<NodeInfo>,
    depth: usize,
    n: &mut Names,
    table_paths: &mut Vec<Vec<Seg>>,
) {
    let system = ["information_schema", "performance_schema", "mysql", "sys", "pg_catalog", "master", "model", "msdb", "tempdb"];
    for node in kids {
        if table_paths.len() > 400 || depth > 4 {
            return;
        }
        let mut p = path.clone();
        p.push(node.seg.clone());
        match node.seg.kind {
            NodeKind::Folder if node.seg.name == "tables" || node.seg.name == "views" => {
                for t in s.children(&p).unwrap_or_default() {
                    let mut tp = p.clone();
                    tp.push(t.seg);
                    table_paths.push(tp);
                }
            }
            NodeKind::Folder if node.seg.name == "databases" => {
                let dbs = s.children(&p).unwrap_or_default();
                walk_names(s, kind, default_db, p, dbs, depth + 1, n, table_paths);
            }
            NodeKind::Schema | NodeKind::Database => {
                let name = node.seg.name.to_lowercase();
                // PostgreSQL / SQL Server: only the connection's own database (others need their own connection)
                let other_db = node.seg.kind == NodeKind::Database
                    && matches!(kind, DriverKind::Postgres | DriverKind::SqlServer)
                    && !default_db.is_empty()
                    && !node.seg.name.eq_ignore_ascii_case(default_db);
                if system.contains(&name.as_str()) && node.seg.name != default_db || other_db || n.schemas.len() >= 12 {
                    continue;
                }
                n.schemas.push(node.seg.name.clone());
                n.objects.push(p.clone());
                let kids = s.children(&p).unwrap_or_default();
                walk_names(s, kind, default_db, p, kids, depth + 1, n, table_paths);
            }
            _ => {}
        }
    }
}

/// Stops the statement a session is running, from another thread (PostgreSQL cancel request,
/// MySQL KILL QUERY, SQLite interrupt, SQL Server KILL, MongoDB killOp).
pub type Canceller = std::sync::Arc<dyn Fn() -> Result<(), String> + Send + Sync>;

pub trait Session: Send {
    fn version(&mut self) -> String;
    /// A way to stop the running statement from another thread; None when the driver has none.
    fn canceller(&mut self) -> Option<Canceller> {
        None
    }
    /// After an interrupted statement the connection has to be opened again (SQL Server's KILL
    /// ends the whole session).
    fn needs_reopen(&self) -> bool {
        false
    }
    /// The time limit of the next statements, for drivers that pass it to the server
    /// (MongoDB maxTimeMS). 0 = none.
    fn set_time_limit(&mut self, _secs: u64) {}
    /// SSL "Se disponibile" ended up in clear (the server has no TLS, or TLS failed).
    fn plain_fallback(&self) -> bool {
        false
    }
    /// A tiny round trip, to see that the server is still there.
    fn ping(&mut self) -> DbResult<()> {
        self.execute("SELECT 1", 1).map(|_| ())
    }
    /// The database and its version, for the structure SQL.
    fn dialect(&mut self) -> ddl::Dialect {
        ddl::Dialect::new(self.kind())
    }
    /// The table at `path` as it is now: columns, keys, indexes, foreign keys, options.
    fn table_def(&mut self, _path: &[Seg]) -> DbResult<ddl::TableDef> {
        Err(t!("La struttura di questa tabella non si può leggere").into())
    }
    /// A view's query (or its whole CREATE VIEW where the database keeps only that).
    fn view_sql(&mut self, _path: &[Seg]) -> DbResult<String> {
        Err(t!("La definizione di questa vista non si può leggere").into())
    }
    /// Moves to the database of `path` before structure statements (PostgreSQL, SQL Server).
    fn enter(&mut self, _path: &[Seg]) -> DbResult<()> {
        Ok(())
    }
    /// After the statements, before COMMIT: SQLite checks the foreign keys of a rebuilt table.
    fn ddl_check(&mut self) -> DbResult<()> {
        Ok(())
    }
    /// Runs a change of structure: in one transaction where the database allows it, otherwise
    /// one statement after the other, stopping at the first error.
    fn run_ddl(&mut self, path: &[Seg], plan: &ddl::DdlPlan) -> Result<usize, DdlFail> {
        run_ddl_sql(self, path, plan)
    }
    fn children(&mut self, path: &[Seg]) -> DbResult<Vec<NodeInfo>>;
    fn execute(&mut self, text: &str, max_rows: usize) -> DbResult<Vec<ResultSet>>;
    fn open_object(&mut self, path: &[Seg], filter: &str, max_rows: usize) -> DbResult<ResultSet>;
    fn describe(&mut self, _path: &[Seg]) -> DbResult<Vec<(String, String)>> {
        Ok(vec![])
    }
    fn kind(&self) -> DriverKind;
    fn table_meta(&mut self, _path: &[Seg]) -> DbResult<TableMeta> {
        Err(t!("Descrizione non disponibile").into())
    }
    /// Fully qualified, quoted name of the table at `path`.
    fn qualified(&self, _path: &[Seg]) -> Option<String> {
        None
    }
    /// Runs one statement and returns how many rows it changed.
    fn exec_affected(&mut self, _sql: &str) -> DbResult<u64> {
        Err(t!("Modifica non supportata").into())
    }
    /// Runs one statement with its values as parameters (never pasted into the SQL) and
    /// returns how many rows it changed.
    fn exec_params(&mut self, _sql: &str, _params: &[Option<String>]) -> DbResult<u64> {
        Err(t!("Modifica non supportata").into())
    }
    fn tx_words(&self) -> (&'static str, &'static str, &'static str) {
        ("BEGIN", "COMMIT", "ROLLBACK")
    }
    /// Writes grid edits in one transaction: all of them or none.
    fn apply(&mut self, path: &[Seg], ch: &Changes) -> DbResult<String> {
        apply_sql(self, path, ch)
    }

    /// Server-level statements (CREATE / DROP DATABASE…), run outside the navigator's context.
    fn admin(&mut self, sql: &str) -> DbResult<String> {
        self.execute(sql, 10).map(|_| t!("Fatto").into())
    }

    /// Fills a table (or collection) with the rows of an imported file.
    /// `create`: the table doesn't exist yet and is made from the file's columns.
    fn import(&mut self, path: &[Seg], data: &import::ImportData, create: bool) -> DbResult<String> {
        if create { import::import_new_table(self, path, data) } else { import::import_sql(self, path, data) }
    }

    /// The dashboard's numbers (see `Stats`).
    fn stats(&mut self) -> DbResult<Stats> {
        let sql = stats_sql(self.kind()).ok_or(t!("La dashboard non è disponibile per questo tipo di database"))?;
        let rs = self.execute(sql, 100)?.into_iter().last().ok_or(t!("Nessun dato"))?;
        Ok(stats_from(&rs))
    }

    /// MongoDB document views: replace, insert or delete whole documents.
    fn write_docs(&mut self, _path: &[Seg], _ops: &[DocOp]) -> DbResult<String> {
        Err(t!("Questa connessione non ha documenti").into())
    }
}

/// A change of structure that stopped: how many statements were applied (and stay applied:
/// 0 when the transaction was undone), which one failed and why.
#[derive(Clone, Debug, PartialEq)]
pub struct DdlFail {
    pub applied: usize,
    pub failed: String,
    pub error: String,
    /// everything was undone (a transaction)
    pub rolled_back: bool,
}

/// The common way to run a change of structure (see `Session::run_ddl`).
pub fn run_ddl_sql<S: Session + ?Sized>(s: &mut S, path: &[Seg], plan: &ddl::DdlPlan) -> Result<usize, DdlFail> {
    let fail = |applied: usize, failed: &str, error: String, rolled_back: bool| DdlFail { applied, failed: failed.to_string(), error, rolled_back };
    s.enter(path).map_err(|e| fail(0, "", e, false))?;
    for st in &plan.pre {
        s.exec_affected(st).map_err(|e| fail(0, st, e, false))?;
    }
    let (begin, commit, rollback) = s.tx_words();
    let finish = |s: &mut S| {
        for st in &plan.post {
            let _ = s.exec_affected(st);
        }
    };
    if plan.transactional {
        if let Err(e) = s.exec_affected(begin) {
            finish(s);
            return Err(fail(0, begin, e, false));
        }
    }
    for (i, st) in plan.stmts.iter().enumerate() {
        if let Err(e) = s.exec_affected(st) {
            if plan.transactional {
                let _ = s.exec_affected(rollback);
            }
            finish(s);
            return Err(fail(if plan.transactional { 0 } else { i }, st, e, plan.transactional));
        }
    }
    if plan.transactional {
        if let Err(e) = s.ddl_check() {
            let _ = s.exec_affected(rollback);
            finish(s);
            return Err(fail(0, t!("controllo finale"), e, true));
        }
        if let Err(e) = s.exec_affected(commit) {
            let _ = s.exec_affected(rollback);
            finish(s);
            return Err(fail(0, commit, e, true));
        }
    }
    finish(s);
    Ok(plan.stmts.len())
}

/// "1.2.3-MariaDB-…" → (1, 2, 3).
pub fn parse_version(s: &str) -> (u32, u32, u32) {
    let mut it = s.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).map(|x| x.parse().unwrap_or(0));
    (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0))
}

/// One whole-document change from the MongoDB document views. `id` is the document's `_id`
/// and `doc` the new document, both as (extended) JSON text.
#[derive(Clone, Debug)]
pub enum DocOp {
    Replace { id: String, doc: String },
    Insert { doc: String },
    Delete { id: String },
}

/// A save that stopped at this statement and was undone.
fn not_saved(e: &str, sql: &str) -> String {
    tf!("{errore}\n\nNiente è stato salvato. Istruzione:\n{sql}", errore = e, sql = sql)
}

/// The common way to write grid edits: one transaction, all of them or none.
pub fn apply_sql<S: Session + ?Sized>(s: &mut S, path: &[Seg], ch: &Changes) -> DbResult<String> {
    let q = s.qualified(path).ok_or(t!("Questo oggetto non si può modificare"))?;
    let stmts = build_statements(s.kind(), &q, ch);
    let (begin, commit, rollback) = s.tx_words();
    s.exec_affected(begin)?;
    for sql in &ch.pre {
        if let Err(e) = s.exec_affected(sql) {
            let _ = s.exec_affected(rollback);
            return Err(not_saved(&e, sql));
        }
    }
    for st in &stmts {
        let (sql, must_hit) = (&st.sql, &st.must_hit);
        match s.exec_params(sql, &st.params) {
            Ok(0) if *must_hit => {
                let _ = s.exec_affected(rollback);
                return Err(tf!(
                    "Nessuna riga trovata, niente è stato salvato.\nForse la riga è stata cambiata nel frattempo: premi Aggiorna.\n\n{sql}",
                    sql = sql,
                ));
            }
            Ok(_) => {}
            Err(e) => {
                let _ = s.exec_affected(rollback);
                return Err(not_saved(&e, sql));
            }
        }
    }
    s.exec_affected(commit)?;
    Ok(ch.summary())
}

/// A connection that couldn't be opened: the message, and the SSH server's key when that is the
/// reason (unknown or changed).
#[derive(Debug)]
pub struct OpenError {
    pub text: String,
    pub ssh_key: Option<ssh::HostKeyInfo>,
}

impl OpenError {
    pub fn text(text: String) -> Self {
        Self { text, ssh_key: None }
    }
}

pub fn open(cfg: &ConnectionConfig) -> DbResult<Box<dyn Session>> {
    open_checked(cfg).map_err(|e| e.text)
}

/// Opens a session, through the SSH tunnel when the connection has one: the tunnel first, then
/// the driver on its local port. The session keeps the tunnel open until it is dropped.
pub fn open_checked(cfg: &ConnectionConfig) -> Result<Box<dyn Session>, OpenError> {
    if !cfg.uses_tunnel() || cfg.via.is_some() {
        return open_direct(cfg).map_err(OpenError::text);
    }
    let tunnel = ssh::open_for(cfg, false)?;
    let mut through = cfg.clone();
    through.via = Some(tunnel.local_addr());
    match open_direct(&through) {
        Ok(inner) => Ok(Box::new(ssh::Tunneled { inner, tunnel })),
        Err(e) => Err(OpenError::text(tunnel.explain(e))),
    }
}

fn open_direct(cfg: &ConnectionConfig) -> DbResult<Box<dyn Session>> {
    match cfg.kind {
        DriverKind::Sqlite => sqlite::SqliteSession::open(cfg).map(|s| Box::new(s) as Box<dyn Session>),
        DriverKind::Postgres => postgres::PgSession::open(cfg).map(|s| Box::new(s) as Box<dyn Session>),
        DriverKind::MySql => mysql::MySession::open(cfg).map(|s| Box::new(s) as Box<dyn Session>),
        DriverKind::SqlServer => mssql::MsSession::open(cfg).map(|s| Box::new(s) as Box<dyn Session>),
        DriverKind::MongoDb => mongo::MongoSession::open(cfg).map(|s| Box::new(s) as Box<dyn Session>),
        DriverKind::Csv => csv::CsvSession::open(cfg).map(|s| Box::new(s) as Box<dyn Session>),
    }
}

// ---------------------------------------------------------------------------------------------
// Worker thread

pub enum Job {
    Children { path: Vec<Seg> },
    /// `run`: which run of the tab this is (replies of older, abandoned runs are ignored);
    /// `limit`: the time limit in seconds (0 = none)
    Execute { tab: u64, run: u64, text: String, max_rows: usize, limit: u64 },
    Open { tab: u64, run: u64, path: Vec<Seg>, filter: String, max_rows: usize, limit: u64 },
    Describe { path: Vec<Seg> },
    Meta { tab: u64, path: Vec<Seg> },
    Apply { tab: u64, path: Vec<Seg>, changes: Changes },
    Docs { tab: u64, path: Vec<Seg>, ops: Vec<DocOp> },
    Stats,
    /// fill the table / collection at `path` with a file's rows; `refresh` is the navigator node to reload
    /// (`create`: a new table / collection made from the file)
    Import { path: Vec<Seg>, data: import::ImportData, refresh: Vec<Seg>, create: bool },
    Names,
    Export { path: Vec<Seg>, format: ExportFormat, dest: std::path::PathBuf, all: bool },
    /// create / drop a database or collection; `refresh` is the navigator node to reload after
    Admin { sql: String, refresh: Vec<Seg>, done: String },
    /// is the server still there? (every ~45 s on an idle connection)
    Ping,
    /// read a table's structure (for the table editor, "Copia SQL di creazione", "Duplica")
    TableDef { purpose: DefFor, path: Vec<Seg> },
    /// a view's definition, to edit it in the SQL editor
    ViewSql { path: Vec<Seg> },
    /// a change of structure, after its preview (`run` lets "Annulla" stop it)
    Ddl { run: u64, path: Vec<Seg>, plan: ddl::DdlPlan },
}

/// What a table's structure was read for.
#[derive(Clone, Debug, PartialEq)]
pub enum DefFor {
    /// the table editor in this tab
    Editor(u64),
    CopySql,
    Duplicate,
    /// an INSERT / UPDATE template in a new SQL editor
    Insert,
    Update,
}

/// `message` in plain language, then the driver's own text ("Dettagli"). The two parts are told
/// apart by the invisible character after the line break, whatever the word (an error made before
/// the language changed is still divided).
pub fn with_details(message: &str, raw: &str) -> String {
    format!("{message}{DETAILS_MARK}{}:\n{raw}", t!("Dettagli"))
}

const DETAILS_MARK: &str = "\n\u{2063}";
/// The same for the question to go on without encryption: the second invisible character says so.
const PLAIN_MARK: &str = "\n\u{2063}\u{2063}";

/// "Se disponibile" towards another computer, and the encryption isn't available or failed:
/// nothing of the login was sent, the person is asked (Annulla / Continua questa volta /
/// Continua sempre). The words of the question; the app recognises the error with `asks_plain`.
pub const PLAIN_ASK: &str =
    tn!("Il server non accetta una connessione cifrata: la password viaggerebbe leggibile sulla rete. Nome utente e password non sono stati inviati.");

/// The error that asks to go on without encryption, with the driver's own text as details.
pub fn plain_ask_error(raw: &str) -> String {
    format!("{}{PLAIN_MARK}{}:\n{raw}", crate::i18n::tr(PLAIN_ASK), t!("Dettagli"))
}

/// The error is the question to go on without encryption (`plain_ask_error`).
pub fn asks_plain(e: &str) -> bool {
    e.contains(PLAIN_MARK)
}

/// The error already has a plain-language message in front of the technical text.
fn has_details(e: &str) -> bool {
    e.contains(DETAILS_MARK)
}

/// (message, technical details) of an error text.
pub fn split_details(e: &str) -> (&str, Option<&str>) {
    match e.split_once(DETAILS_MARK) {
        // the rest of the line is the word "Dettagli"
        Some((m, d)) => (m, Some(d.split_once('\n').map_or("", |x| x.1))),
        None => (e, None),
    }
}

/// The plain-language message for a failed connection, when the error is a common one.
fn connect_message(cfg: &ConnectionConfig, raw: &str) -> Option<String> {
    if cfg.kind.is_file() {
        return None;
    }
    let l = raw.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| l.contains(w));
    // the lists hold what servers and systems say, in Italian too: they are always the same
    let ours = |m: &[&'static str]| m.iter().any(|m| own::says(raw, m));
    let (host, port) = tls::endpoint(cfg).unwrap_or_else(|_| (cfg.host.clone(), cfg.port));
    let at = if port == 0 { host.clone() } else { format!("{host}:{port}") };
    if tls::is_cert_error(raw) {
        return Some(t!("Il certificato del server non è verificato: nella finestra del certificato puoi controllarlo e scegliere cosa fare.").into());
    }
    if has(&["password authentication failed", "access denied for user", "login failed for user", "authentication failed", "auth failed", "accesso non riuscito", "invalid password", "password is incorrect", "28p01", "18456"]) || ours(&[own::LOGIN_FAILED]) { // i18n:ok, what servers say
        let user = cfg.user.trim();
        return Some(if user.is_empty() { t!("Utente o password non validi per questo utente.").into() } else { tf!("Utente o password non validi per {utente}.", utente = user) });
    }
    // MongoDB: a replica set (often in Docker) that names hosts this PC can't reach
    if l.contains("server selection timeout") {
        let mut others: Vec<String> = Vec::new();
        let mut rest = raw;
        while let Some(i) = rest.find("host: \"") {
            let after = &rest[i + 7..];
            let Some(end) = after.find('"') else { break };
            let h = &after[..end];
            if !h.eq_ignore_ascii_case(&host) && !net::is_localhost(h) && h != "127.0.0.1" && !others.iter().any(|o| o == h) {
                others.push(h.to_string());
            }
            rest = &after[end..];
        }
        if !others.is_empty() {
            return Some(tf!(
                "Il server ha indicato altri nodi ({nodi}) che questo PC non raggiunge. Se è un singolo server o un replica set in Docker, aggiungi directConnection=true all'indirizzo.",
                nodi = others.join(", "),
            ));
        }
    }
    if has(&["no such host", "failed to lookup address", "name or service not known", "nodename nor servname", "11001", "no address associated", "indirizzo non trovato", "host sconosciuto", "unknown host", "dns error"]) || ours(&[own::NOT_FOUND]) { // i18n:ok, what systems say
        return Some(tf!("Il nome {host} non è stato trovato. Controlla di averlo scritto correttamente.", host = host));
    }
    if has(&["connection refused", "actively refused", "os error 10061", "os error 111)", "os error 61)", "rifiutata"]) || ours(&[own::NO_LOCALHOST]) {
        return Some(tf!("Nessun database in ascolto su {indirizzo}. Controlla la porta e che il servizio sia avviato.", indirizzo = at));
    }
    if has(&["timed out", "timeout", "tempo scaduto", "os error 10060", "os error 110)", "os error 60)"]) || ours(&[own::CONNECT_TIMEOUT, own::TIMED_OUT]) {
        return Some(tf!(
            "Il server non risponde su {indirizzo}. Controlla che il database sia avviato, che la porta sia giusta e che firewall o VPN non la blocchino.",
            indirizzo = at,
        ));
    }
    if is_conn_lost(raw) {
        return Some(lost_message(cfg));
    }
    None
}

fn lost_message(cfg: &ConnectionConfig) -> String {
    tf!("Connessione persa con {nome}: il server non risponde più.", nome = cfg.name)
}

/// When an error happened, for its wording.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ErrWhen {
    Connect,
    Lost,
    Action,
}

/// An error in plain words for the common cases, with the driver's text kept as details
/// (always written to the log too).
pub fn humanize(cfg: &ConnectionConfig, raw: &str, when: ErrWhen) -> String {
    if has_details(raw) {
        return raw.to_string();
    }
    let msg = match when {
        ErrWhen::Lost => Some(lost_message(cfg)),
        // while working, only a lost connection gets other words (SQL errors stay as they are)
        ErrWhen::Action if is_conn_lost(raw) && !raw.to_lowercase().contains("lock wait") => Some(lost_message(cfg)),
        ErrWhen::Action => None,
        ErrWhen::Connect => connect_message(cfg, raw),
    };
    match msg {
        Some(m) => {
            // connection failures are already written by the caller
            if when != ErrWhen::Connect {
                crate::applog::write(&format!("Errore «{}»: {raw}", cfg.name));
            }
            with_details(&m, raw)
        }
        None => raw.to_string(),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ExportFormat {
    Csv,
    Json,
    JsonLines,
    SqlInserts,
}

impl ExportFormat {
    pub fn ext(self) -> &'static str {
        match self {
            ExportFormat::Csv => "csv",
            ExportFormat::Json => "json",
            ExportFormat::JsonLines => "jsonl",
            ExportFormat::SqlInserts => "sql",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ExportFormat::Csv => "CSV",
            ExportFormat::Json => "JSON (array)",
            ExportFormat::JsonLines => t!("JSON, un documento per riga (come mongoexport)"),
            ExportFormat::SqlInserts => t!("SQL (istruzioni INSERT)"),
        }
    }
}

pub enum Reply {
    AdminDone { conn: u64, refresh: Vec<Seg>, result: DbResult<String> },
    Names { conn: u64, names: Names },
    Exported { result: DbResult<String> },
    Meta { tab: u64, table: String, result: DbResult<TableMeta> },
    Applied { tab: u64, result: DbResult<String> },
    Stats { conn: u64, result: DbResult<Stats> },
    Imported { conn: u64, path: Vec<Seg>, refresh: Vec<Seg>, result: DbResult<String> },
    /// `plain`: SSL "Se disponibile" ended up without encryption
    Connected { conn: u64, version: String, plain: bool },
    /// `cert`: the server's certificate, when it is the reason; `ssh_key`: the SSH server's key,
    /// when it is unknown or changed
    /// `plain_ask`: the encryption isn't available, asked before going on in clear (`PLAIN_ASK`)
    ConnectFailed { conn: u64, error: String, cert: Option<tls::CertInfo>, ssh_key: Option<ssh::HostKeyInfo>, plain_ask: bool },
    Children { conn: u64, path: Vec<Seg>, result: DbResult<Vec<NodeInfo>> },
    Results { tab: u64, run: u64, result: DbResult<Vec<ResultSet>>, elapsed_ms: u128 },
    Described { conn: u64, path: Vec<Seg>, result: DbResult<Vec<(String, String)>> },
    TestResult { ok: bool, message: String, cert: Option<tls::CertInfo>, ssh_key: Option<ssh::HostKeyInfo>, plain_ask: bool },
    /// the answer to "Annulla": Err when the server couldn't be asked to stop
    CancelResult { tab: u64, run: u64, result: DbResult<()> },
    /// the server answered the ping (not sent to the window)
    Pong,
    PingFailed { conn: u64, error: String },
    /// the connection dropped and a new one was opened by itself
    Reconnected { conn: u64, version: String, plain: bool },
    /// the connection dropped and the server can't be reached: the thread has ended
    Lost { conn: u64, error: String },
    TableDef { conn: u64, purpose: DefFor, path: Vec<Seg>, result: DbResult<(ddl::TableDef, ddl::Dialect)> },
    ViewSql { conn: u64, path: Vec<Seg>, result: DbResult<(String, ddl::Dialect)> },
    DdlDone { conn: u64, run: u64, result: Result<usize, DdlFail> },
}

/// Shared between the window and a connection's thread: how to stop what it is running.
#[derive(Default)]
pub struct Control {
    canceller: std::sync::Mutex<Option<Canceller>>,
    /// the run being executed (0: none)
    running: std::sync::atomic::AtomicU64,
    /// "Annulla" was asked during the current run
    cancel_asked: std::sync::atomic::AtomicBool,
    /// a run cancelled before it started (still waiting behind another job): skipped
    skip: std::sync::atomic::AtomicU64,
}

impl Control {
    /// Asks the server to stop `run` (call it from its own thread: it talks to the server).
    /// Ok when there is nothing to stop any more or the request went out.
    pub fn cancel(&self, run: u64) -> DbResult<()> {
        use std::sync::atomic::Ordering::SeqCst;
        if self.running.load(SeqCst) != run {
            // not started yet (or already over): it won't start
            self.skip.store(run, SeqCst);
            return Ok(());
        }
        self.cancel_asked.store(true, SeqCst);
        let c = self.canceller.lock().ok().and_then(|g| g.clone());
        match c {
            Some(f) => f(),
            None => Err(t!("questo tipo di connessione non permette di interrompere una query in corso").into()),
        }
    }
}

pub struct Worker {
    pub tx: Sender<Job>,
    pub control: std::sync::Arc<Control>,
}

/// Runs one statement (or table load) so it can be stopped from the window: the session's
/// canceller is published while it runs, and a session ended by the interruption is opened
/// again. Returns None when it couldn't be reopened (the connection is then gone).
fn interruptible<T>(
    session: &mut Box<dyn Session>,
    control: &Control,
    cfg: &ConnectionConfig,
    run: u64,
    limit: u64,
    f: impl FnOnce(&mut dyn Session) -> DbResult<T>,
) -> (DbResult<T>, Option<String>) {
    use std::sync::atomic::Ordering::SeqCst;
    if control.skip.load(SeqCst) == run {
        return (Err(t!("Annullata prima di partire").into()), None);
    }
    session.set_time_limit(limit);
    let c = session.canceller();
    if let Ok(mut g) = control.canceller.lock() {
        *g = c;
    }
    control.cancel_asked.store(false, SeqCst);
    control.running.store(run, SeqCst);
    let r = f(session.as_mut());
    control.running.store(0, SeqCst);
    if let Ok(mut g) = control.canceller.lock() {
        *g = None;
    }
    let mut lost = None;
    if control.cancel_asked.swap(false, SeqCst) && r.is_err() && session.needs_reopen() {
        match open(cfg) {
            Ok(s) => *session = s,
            Err(e) => lost = Some(e),
        }
    }
    (r, lost)
}

pub fn spawn_worker(cfg: ConnectionConfig, out: Sender<Reply>, ctx: egui::Context) -> Worker {
    let (tx, rx): (Sender<Job>, Receiver<Job>) = channel();
    let control = std::sync::Arc::new(Control::default());
    let ctl = control.clone();
    std::thread::spawn(move || {
        let conn = cfg.id;
        let mut session = match open_checked(&cfg) {
            Ok(mut s) => {
                let version = s.version();
                let plain = s.plain_fallback();
                let _ = out.send(Reply::Connected { conn, version, plain });
                ctx.request_repaint();
                s
            }
            Err(OpenError { text: error, ssh_key }) => {
                let cert = if ssh_key.is_none() { cert_problem(&cfg, &error) } else { None };
                crate::applog::write(&format!("Connessione a «{}» non riuscita: {error}", cfg.name));
                let plain_ask = asks_plain(&error);
                let error = humanize(&cfg, &error, ErrWhen::Connect);
                let _ = out.send(Reply::ConnectFailed { conn, error, cert, ssh_key, plain_ask });
                ctx.request_repaint();
                return;
            }
        };
        while let Ok(job) = rx.recv() {
            let (mut reply, mut gone) = run_job(&mut session, &ctl, &cfg, &job);
            // the server went away (stopped, restarted, network): one new connection is tried at
            // once; reads are then done again by themselves, writes are not (they may have run)
            let lost_error = gone.is_none().then(|| reply_error(&reply).filter(|e| is_conn_lost(e)).map(str::to_string)).flatten();
            if let Some(e) = lost_error {
                crate::applog::write(&format!("«{}»: connessione persa ({e}), nuovo tentativo", cfg.name));
                match open(&cfg) {
                    Ok(mut s) => {
                        let version = s.version();
                        let plain = s.plain_fallback();
                        session = s;
                        crate::applog::write(&format!("«{}»: riconnesso", cfg.name));
                        let _ = out.send(Reply::Reconnected { conn, version, plain });
                        if retry_safe(&job, cfg.kind) {
                            (reply, gone) = run_job(&mut session, &ctl, &cfg, &job);
                        } else {
                            reply = with_error(
                                reply,
                                t!("La connessione con il server si era interrotta: Dbnova si è ricollegato, ma l'istruzione non è stata ripetuta per sicurezza \
                                    (potrebbe essere stata eseguita in parte). Controlla e rieseguila.")
                                .to_string(),
                            );
                        }
                    }
                    Err(e2) => {
                        crate::applog::write(&format!("«{}»: server ancora irraggiungibile ({e2})", cfg.name));
                        reply = with_error(reply, humanize(&cfg, &e, ErrWhen::Lost));
                        gone = Some(e2);
                    }
                }
            }
            // a lost connection in plain words (SQL errors stay as the server wrote them)
            if let Some(e) = reply_error(&reply).map(str::to_string) {
                let h = humanize(&cfg, &e, ErrWhen::Action);
                if h != e {
                    reply = with_error(reply, h);
                }
            }
            if !matches!(reply, Reply::Pong) {
                let _ = out.send(reply);
            }
            if let Some(error) = gone {
                let _ = out.send(Reply::Lost { conn, error });
                ctx.request_repaint();
                return;
            }
            ctx.request_repaint();
        }
    });
    Worker { tx, control }
}

/// One job on the session. The second value is set when the session ended and couldn't be
/// opened again (SQL Server after KILL).
fn run_job(session: &mut Box<dyn Session>, ctl: &Control, cfg: &ConnectionConfig, job: &Job) -> (Reply, Option<String>) {
    let conn = cfg.id;
    let reply = match job {
        Job::Children { path } => Reply::Children { conn, path: path.clone(), result: session.children(path) },
        Job::Execute { tab, run, text, max_rows, limit } => {
            let t = Instant::now();
            let (result, lost) = interruptible(session, ctl, cfg, *run, *limit, |s| s.execute(text, *max_rows));
            return (Reply::Results { tab: *tab, run: *run, result, elapsed_ms: t.elapsed().as_millis() }, lost);
        }
        Job::Open { tab, run, path, filter, max_rows, limit } => {
            let t = Instant::now();
            let (result, lost) = interruptible(session, ctl, cfg, *run, *limit, |s| s.open_object(path, filter, *max_rows).map(|r| vec![r]));
            return (Reply::Results { tab: *tab, run: *run, result, elapsed_ms: t.elapsed().as_millis() }, lost);
        }
        Job::Describe { path } => Reply::Described { conn, path: path.clone(), result: session.describe(path) },
        Job::Meta { tab, path } => {
            let table = path.last().map(|s| s.name.clone()).unwrap_or_default();
            Reply::Meta { tab: *tab, table, result: session.table_meta(path) }
        }
        Job::Apply { tab, path, changes } => Reply::Applied { tab: *tab, result: session.apply(path, changes) },
        Job::Docs { tab, path, ops } => Reply::Applied { tab: *tab, result: session.write_docs(path, ops) },
        Job::Stats => Reply::Stats { conn, result: session.stats() },
        Job::Import { path, data, refresh, create } => {
            let result = if cfg.read_only { Err(t!("Connessione in sola lettura").to_string()) } else { session.import(path, data, *create) };
            Reply::Imported { conn, path: path.clone(), refresh: refresh.clone(), result }
        }
        Job::Names => Reply::Names { conn, names: gather_names(session.as_mut(), cfg.kind, &cfg.database) },
        Job::Admin { sql, refresh, done } => {
            let result = if cfg.read_only { Err(t!("Connessione in sola lettura").to_string()) } else { session.admin(sql).map(|_| done.clone()) };
            Reply::AdminDone { conn, refresh: refresh.clone(), result }
        }
        Job::Export { path, format, dest, all } => {
            let result = if *all {
                export::export_all(session.as_mut(), cfg.kind, path, *format, dest)
            } else {
                export::export_one(session.as_mut(), cfg.kind, path, *format, dest)
            };
            Reply::Exported { result }
        }
        Job::Ping => match session.ping() {
            Ok(()) => Reply::Pong,
            Err(e) => Reply::PingFailed { conn, error: e },
        },
        Job::TableDef { purpose, path } => {
            let result = session.table_def(path).map(|t| (t, session.dialect()));
            Reply::TableDef { conn, purpose: purpose.clone(), path: path.clone(), result }
        }
        Job::ViewSql { path } => {
            let result = session.view_sql(path).map(|t| (t, session.dialect()));
            Reply::ViewSql { conn, path: path.clone(), result }
        }
        Job::Ddl { run, path, plan } => {
            if cfg.read_only {
                return (Reply::DdlDone { conn, run: *run, result: Err(DdlFail { applied: 0, failed: String::new(), error: t!("Connessione in sola lettura").into(), rolled_back: false }) }, None);
            }
            // no time limit for structure changes; "Annulla" still reaches the server
            // (a session ended by SQL Server's KILL is opened again by the next action)
            let (r, lost) = interruptible(session, ctl, cfg, *run, 0, |s| {
                if plan.admin {
                    // DROP DATABASE: from the connection's own database (or master), never inside it
                    let script = plan.stmts.join(";\n");
                    return Ok(s.admin(&script).map(|_| plan.stmts.len()).map_err(|e| DdlFail { applied: 0, failed: script.clone(), error: e, rolled_back: false }));
                }
                Ok(s.run_ddl(path, plan))
            });
            let result = r.unwrap_or_else(|e| Err(DdlFail { applied: 0, failed: String::new(), error: e, rolled_back: false }));
            return (Reply::DdlDone { conn, run: *run, result }, lost);
        }
    };
    (reply, None)
}

/// The error a reply carries, if any.
fn reply_error(r: &Reply) -> Option<&str> {
    match r {
        Reply::Children { result: Err(e), .. }
        | Reply::Results { result: Err(e), .. }
        | Reply::Described { result: Err(e), .. }
        | Reply::Meta { result: Err(e), .. }
        | Reply::Applied { result: Err(e), .. }
        | Reply::Stats { result: Err(e), .. }
        | Reply::Imported { result: Err(e), .. }
        | Reply::AdminDone { result: Err(e), .. }
        | Reply::Exported { result: Err(e) }
        | Reply::TableDef { result: Err(e), .. }
        | Reply::ViewSql { result: Err(e), .. }
        | Reply::PingFailed { error: e, .. } => Some(e.as_str()),
        Reply::DdlDone { result: Err(f), .. } => Some(f.error.as_str()),
        _ => None,
    }
}

/// The same reply with another error message (the server's text stays in the details).
fn with_error(r: Reply, msg: String) -> Reply {
    let m = |e: String| -> String { if has_details(&msg) { msg.clone() } else { with_details(&msg, &e) } };
    match r {
        Reply::Children { conn, path, result: Err(e) } => Reply::Children { conn, path, result: Err(m(e)) },
        Reply::Results { tab, run, result: Err(e), elapsed_ms } => Reply::Results { tab, run, result: Err(m(e)), elapsed_ms },
        Reply::Described { conn, path, result: Err(e) } => Reply::Described { conn, path, result: Err(m(e)) },
        Reply::Meta { tab, table, result: Err(e) } => Reply::Meta { tab, table, result: Err(m(e)) },
        Reply::Applied { tab, result: Err(e) } => Reply::Applied { tab, result: Err(m(e)) },
        Reply::Stats { conn, result: Err(e) } => Reply::Stats { conn, result: Err(m(e)) },
        Reply::Imported { conn, path, refresh, result: Err(e) } => Reply::Imported { conn, path, refresh, result: Err(m(e)) },
        Reply::AdminDone { conn, refresh, result: Err(e) } => Reply::AdminDone { conn, refresh, result: Err(m(e)) },
        Reply::Exported { result: Err(e) } => Reply::Exported { result: Err(m(e)) },
        Reply::PingFailed { conn, error } => Reply::PingFailed { conn, error: m(error) },
        Reply::TableDef { conn, purpose, path, result: Err(e) } => Reply::TableDef { conn, purpose, path, result: Err(m(e)) },
        Reply::ViewSql { conn, path, result: Err(e) } => Reply::ViewSql { conn, path, result: Err(m(e)) },
        Reply::DdlDone { conn, run, result: Err(f) } => Reply::DdlDone { conn, run, result: Err(DdlFail { error: m(f.error), ..f }) },
        other => other,
    }
}

/// Jobs that only read, so they can simply be done again on a new connection.
fn retry_safe(job: &Job, kind: DriverKind) -> bool {
    match job {
        Job::Children { .. } | Job::Describe { .. } | Job::Meta { .. } | Job::Stats | Job::Names | Job::Open { .. } | Job::Export { .. } | Job::Ping | Job::TableDef { .. } | Job::ViewSql { .. } => true,
        Job::Ddl { .. } => false,
        Job::Execute { text, .. } => {
            let f = if kind.is_mongo() { crate::guard::analyze_mongo(text) } else { crate::guard::analyze_sql(text) };
            !f.is_empty() && f.iter().all(|x| !x.risk.writes())
        }
        Job::Apply { .. } | Job::Docs { .. } | Job::Import { .. } | Job::Admin { .. } => false,
    }
}

/// The error says the connection to the server is gone (closed, reset, timed out), in the words
/// of every driver and system (Windows os errors 10053/10054 in any language), or it's Dbnova's
/// own message. The list holds also the words of Windows in Italian: it's the same whatever the
/// app's language.
pub fn is_conn_lost(e: &str) -> bool {
    let l = e.to_lowercase();
    const WORDS: &[&str] = &[
        "connection reset",
        "connection aborted",
        "connection closed",
        "connection was closed",
        "connessione interrotta", // i18n:ok, what Windows says
        "connection refused",
        "broken pipe",
        "unexpected eof",
        "unexpected end of file",
        "end of file",
        "timed out",
        "server selection timeout",
        "server has gone away",
        "lost connection",
        "closed the connection",
        "terminating connection",
        "connection to server",
        "connection is closed",
        "socket is not connected",
        "codecerror",
        "os error 10053",
        "os error 10054",
        "os error 10060",
        "os error 10061",
        "os error 104)",
        "os error 54)",
        "os error 32)",
        "os error 110)",
        "os error 111)",
        "os error 60)",
        "os error 61)",
    ];
    WORDS.iter().any(|w| l.contains(w)) || own::says(e, own::LOST) || own::says(e, own::TUNNEL_CLOSED)
}

/// The connection failed because the server's certificate isn't trusted: read it (without
/// logging in) so the person can decide. None for other errors, or when it can't be read.
fn cert_problem(cfg: &ConnectionConfig, error: &str) -> Option<tls::CertInfo> {
    if cfg.trust_server_cert || !tls::is_cert_error(error) {
        return None;
    }
    // through the SSH tunnel the certificate is read through a tunnel too (bytes as they are)
    let read = if cfg.uses_tunnel() && cfg.via.is_none() {
        ssh::open_for(cfg, true).map_err(|e| e.text).and_then(|t| {
            let mut through = cfg.clone();
            through.via = Some(t.local_addr());
            tls::probe(&through)
        })
    } else {
        tls::probe(cfg)
    };
    match read {
        Ok(c) => Some(c),
        Err(e) => {
            crate::applog::write(&format!("Certificato non leggibile per «{}»: {e}", cfg.name));
            // still the window, with what is known
            Some(tls::CertInfo { host: cfg.host.clone(), subject: tf!("(non leggibile: {errore})", errore = e), can_pin: false, ..Default::default() })
        }
    }
}

/// "Tenta di stabilire una connessione": opens and closes a session on a thread.
pub fn test_connection(cfg: ConnectionConfig, out: Sender<Reply>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let t = Instant::now();
        // with the SSH tunnel: the SSH server first, then the database through it
        let reply = match open_checked(&cfg) {
            Ok(mut s) => {
                // one line each
                let mut lines = vec![tf!("Connesso ({ms} ms)", ms = t.elapsed().as_millis()), tf!("Server: {versione}", versione = s.version())];
                if cfg.uses_tunnel() {
                    lines.insert(0, tf!("Tunnel SSH: collegato a {server}", server = cfg.ssh.label()));
                }
                if s.plain_fallback() {
                    lines.push(t!("Attenzione: il server non ha accettato la cifratura, la connessione è in chiaro.").into());
                }
                let message = lines.join("\n");
                Reply::TestResult { ok: true, message, cert: None, ssh_key: None, plain_ask: false }
            }
            Err(OpenError { text: e, ssh_key }) => {
                let cert = if ssh_key.is_none() { cert_problem(&cfg, &e) } else { None };
                crate::applog::write(&format!("Test di connessione non riuscito: {e}"));
                Reply::TestResult { ok: false, message: humanize(&cfg, &e, ErrWhen::Connect), cert, ssh_key, plain_ask: asks_plain(&e) }
            }
        };
        let _ = out.send(reply);
        ctx.request_repaint();
    });
}

// ---------------------------------------------------------------------------------------------
// SQL statement splitting.
// Defaults: delimiter ";", and a blank line also ends a statement.

pub fn split_sql(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut i = 0;
    let n = chars.len();
    let flush = |cur: &mut String, out: &mut Vec<String>| {
        let s = cur.trim();
        if !s.is_empty() && !is_only_comments(s) {
            out.push(s.to_string());
        }
        cur.clear();
    };
    while i < n {
        let c = chars[i];
        // comments
        if c == '-' && i + 1 < n && chars[i + 1] == '-' {
            while i < n && chars[i] != '\n' {
                cur.push(chars[i]);
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < n && chars[i + 1] == '*' {
            cur.push_str("/*");
            i += 2;
            while i < n && !(chars[i] == '*' && i + 1 < n && chars[i + 1] == '/') {
                cur.push(chars[i]);
                i += 1;
            }
            if i < n {
                cur.push_str("*/");
                i += 2;
            }
            continue;
        }
        // quoted strings / identifiers
        if c == '\'' || c == '"' || c == '`' {
            cur.push(c);
            i += 1;
            while i < n {
                cur.push(chars[i]);
                if chars[i] == c {
                    if i + 1 < n && chars[i + 1] == c {
                        cur.push(c);
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        // PostgreSQL dollar quoting: $$ ... $$ or $tag$ ... $tag$
        if c == '$' {
            let mut j = i + 1;
            while j < n && (chars[j].is_alphanumeric() || chars[j] == '_') {
                j += 1;
            }
            if j < n && chars[j] == '$' {
                let tag: String = chars[i..=j].iter().collect();
                cur.push_str(&tag);
                i = j + 1;
                let tag_chars: Vec<char> = tag.chars().collect();
                while i < n {
                    if chars[i..].starts_with(&tag_chars) {
                        cur.push_str(&tag);
                        i += tag_chars.len();
                        break;
                    }
                    cur.push(chars[i]);
                    i += 1;
                }
                continue;
            }
        }
        if c == ';' {
            flush(&mut cur, &mut out);
            i += 1;
            continue;
        }
        if c == '\n' {
            // blank line = statement end
            let mut j = i + 1;
            while j < n && (chars[j] == ' ' || chars[j] == '\t' || chars[j] == '\r') {
                j += 1;
            }
            if j < n && chars[j] == '\n' {
                flush(&mut cur, &mut out);
                i = j + 1;
                continue;
            }
        }
        cur.push(c);
        i += 1;
    }
    flush(&mut cur, &mut out);
    out
}

fn is_only_comments(s: &str) -> bool {
    s.lines().all(|l| {
        let t = l.trim();
        t.is_empty() || t.starts_with("--")
    }) && !s.contains("/*")
}

/// The statement around a character offset (blank lines or ";" separate statements).
pub fn statement_at(text: &str, char_pos: usize) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut pos = 0usize;
    let mut line_idx = 0usize;
    for (i, l) in lines.iter().enumerate() {
        let len = l.chars().count() + 1;
        if char_pos < pos + len {
            line_idx = i;
            break;
        }
        pos += len;
        line_idx = i;
    }
    let mut start = line_idx;
    while start > 0 && !lines[start - 1].trim().is_empty() {
        start -= 1;
    }
    let mut end = line_idx;
    while end + 1 < lines.len() && !lines[end + 1].trim().is_empty() {
        end += 1;
    }
    if lines[line_idx].trim().is_empty() {
        return String::new();
    }
    let block = lines[start..=end].join("\n");
    let parts = split_sql(&block);
    if parts.len() <= 1 {
        return parts.into_iter().next().unwrap_or_default();
    }
    // pick the part that contains the cursor line
    let cursor_in_block: usize = lines[start..line_idx].iter().map(|l| l.chars().count() + 1).sum::<usize>()
        + (char_pos.saturating_sub(pos)).min(lines[line_idx].chars().count());
    let mut acc = 0usize;
    for p in &parts {
        if let Some(found) = block[acc..].find(p.as_str()) {
            let s = block[..acc + found].chars().count();
            let e = s + p.chars().count();
            if cursor_in_block <= e + 1 {
                return p.clone();
            }
            acc += found + p.len();
        }
    }
    parts.last().cloned().unwrap_or_default()
}

/// The block of non-empty lines around a character offset.
pub fn block_at(text: &str, char_pos: usize) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut pos = 0usize;
    let mut idx = lines.len().saturating_sub(1);
    for (i, l) in lines.iter().enumerate() {
        let len = l.chars().count() + 1;
        if char_pos < pos + len {
            idx = i;
            break;
        }
        pos += len;
    }
    if lines.get(idx).map(|l| l.trim().is_empty()).unwrap_or(true) {
        // cursor on an empty line: take the block just above it
        while idx > 0 && lines[idx].trim().is_empty() {
            idx -= 1;
        }
        if lines[idx].trim().is_empty() {
            return String::new();
        }
    }
    let mut s = idx;
    while s > 0 && !lines[s - 1].trim().is_empty() {
        s -= 1;
    }
    let mut e = idx;
    while e + 1 < lines.len() && !lines[e + 1].trim().is_empty() {
        e += 1;
    }
    lines[s..=e].join("\n")
}

pub fn first_keyword(sql: &str) -> String {
    let mut s = sql.trim_start();
    loop {
        if s.starts_with("--") {
            s = s.split_once('\n').map(|x| x.1).unwrap_or("").trim_start();
        } else if s.starts_with("/*") {
            s = s.split_once("*/").map(|x| x.1).unwrap_or("").trim_start();
        } else {
            break;
        }
    }
    s.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_ascii_uppercase()
}

pub fn quote_ident(kind: DriverKind, name: &str) -> String {
    match kind {
        DriverKind::MySql => format!("`{}`", name.replace('`', "``")),
        DriverKind::SqlServer => format!("[{}]", name.replace(']', "]]")),
        _ => format!("\"{}\"", name.replace('"', "\"\"")),
    }
}

pub fn select_sql(kind: DriverKind, qualified: &str, filter: &str, max_rows: usize) -> String {
    let where_ = if filter.trim().is_empty() { String::new() } else { format!(" WHERE {}", filter.trim()) };
    match kind {
        DriverKind::SqlServer => format!("SELECT TOP {max_rows} * FROM {qualified}{where_}"),
        _ => format!("SELECT * FROM {qualified}{where_} LIMIT {max_rows}"),
    }
}

pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::from("0x");
    for b in bytes.iter().take(64) {
        s.push_str(&format!("{b:02X}"));
    }
    if bytes.len() > 64 {
        s.push('…');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{with_lang, Lang};

    /// The tree speaks the active language; what a folder is stays its code.
    #[test]
    fn tree_folders_are_known_by_code_not_by_name() {
        let tree = |l: Lang| {
            with_lang(l, || {
                let cfg = ConnectionConfig { file_path: ":memory:".into(), ..Default::default() };
                let mut s = sqlite::SqliteSession::open(&cfg).unwrap();
                s.execute("CREATE TABLE ordini (id INTEGER PRIMARY KEY)", 10).unwrap();
                let mut nodes = s.children(&[]).unwrap();
                nodes.extend(s.children(&[Seg::new(NodeKind::Folder, "tables")]).unwrap());
                nodes.extend(server_folders());
                nodes.push(NodeInfo::node(NodeKind::Table, "sessions", Label::Rows("1".into()), true));
                nodes.push(NodeInfo::node(NodeKind::Table, "Viste", Label::Rows("20".into()), true));
                nodes.iter().map(|n| (n.seg.clone(), n.label.text().to_string(), n.detail.text().to_string())).collect::<Vec<_>>()
            })
        };
        let (it, en) = (tree(Lang::It), tree(Lang::En));
        assert_eq!(it.iter().map(|n| &n.0).collect::<Vec<_>>(), en.iter().map(|n| &n.0).collect::<Vec<_>>());
        let label = |t: &[(Seg, String, String)], id: &str| t.iter().find(|n| n.0.kind == NodeKind::Folder && n.0.name == id).unwrap().1.clone();
        for (id, a, b) in [("tables", "Tabelle", "Tables"), ("views", "Viste", "Views"), ("databases", "Database", "Databases"), ("users", "Utenti", "Users"), ("sysinfo", "Informazioni di sistema", "System information")] {
            assert_eq!((label(&it, id).as_str(), label(&en, id).as_str()), (a, b));
        }
        // the server's own names never change, even when they look like one of ours
        let last = |t: &[(Seg, String, String)]| t[t.len() - 2..].iter().map(|n| (n.1.clone(), n.2.clone())).collect::<Vec<_>>();
        assert_eq!(last(&it), [("sessions".to_string(), "~1 riga".to_string()), ("Viste".into(), "~20 righe".into())]);
        assert_eq!(last(&en), [("sessions".to_string(), "~1 row".to_string()), ("Viste".into(), "~20 rows".into())]);
        // the queries behind the entries are the same
        for kind in [DriverKind::MySql, DriverKind::Postgres, DriverKind::SqlServer] {
            for id in ["sessions", "status", "privileges", "settings", "locks", "db_files"] {
                let sql = |l| with_lang(l, || info_sql(kind, id).map(|x| x.1));
                assert_eq!(sql(Lang::It), sql(Lang::En));
            }
        }
    }

    /// How long each driver takes to give up on a server that doesn't answer, with a 2 s limit.
    #[test]
    #[ignore]
    fn connection_test_gives_up_in_time() {
        for (kind, port) in [(DriverKind::Postgres, 5432u16), (DriverKind::MySql, 3306), (DriverKind::SqlServer, 1433), (DriverKind::MongoDb, 27017)] {
            for host in ["127.0.0.1", "10.255.255.1"] {
                let cfg = ConnectionConfig {
                    kind,
                    host: host.into(),
                    port: if host == "127.0.0.1" { 1 } else { port },
                    user: "u".into(),
                    password: "p".into(),
                    connect_timeout_ms: 2000,
                    ..Default::default()
                };
                let t = Instant::now();
                let r = open(&cfg).map(|_| ());
                println!("{kind:?} {host}: {:.1}s {:?}", t.elapsed().as_secs_f32(), r.err().map(|e| e.chars().take(80).collect::<String>()));
            }
        }
    }

    /// Runs `long` on a connection thread, presses "Annulla" after a second, and checks the query
    /// stops with an error and the same connection then answers `check`.
    pub(crate) fn cancel_roundtrip(cfg: ConnectionConfig, long: &str, check: &str) {
        let (tx, rx) = channel();
        let w = spawn_worker(cfg, tx, egui::Context::default());
        let wait = |what: &str| -> Reply {
            rx.recv_timeout(std::time::Duration::from_secs(30)).unwrap_or_else(|_| panic!("no reply: {what}"))
        };
        match wait("connect") {
            Reply::Connected { .. } => {}
            Reply::ConnectFailed { error, .. } => panic!("connect: {error}"),
            _ => panic!("unexpected reply"),
        }
        w.tx.send(Job::Execute { tab: 1, run: 7, text: long.into(), max_rows: 10, limit: 0 }).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1000));
        let t = Instant::now();
        w.control.cancel(7).expect("cancel request");
        match wait("cancelled query") {
            Reply::Results { run: 7, result, .. } => assert!(result.is_err(), "the query should have been stopped: {:?}", result.map(|r| r.iter().map(|x| (x.columns.clone(), x.rows.clone(), x.message.clone())).collect::<Vec<_>>())),
            _ => panic!("unexpected reply"),
        }
        assert!(t.elapsed().as_secs() < 10, "stopped quickly ({:?})", t.elapsed());
        w.tx.send(Job::Execute { tab: 1, run: 8, text: check.into(), max_rows: 10, limit: 0 }).unwrap();
        loop {
            match wait("next query") {
                Reply::Results { run: 8, result, .. } => {
                    let r = result.expect("the connection still works after cancelling");
                    assert!(!r.is_empty());
                    break;
                }
                // SQL Server reopens its session: other replies may come first
                _ => continue,
            }
        }
        // cancelling something already over is harmless
        assert!(w.control.cancel(8).is_ok());
    }

    #[test]
    fn cancel_stops_a_long_sqlite_query_and_keeps_the_connection() {
        let file = std::env::temp_dir().join(format!("dbnova-cancel-{}.sqlite", std::process::id()));
        let cfg = ConnectionConfig { kind: DriverKind::Sqlite, file_path: file.to_string_lossy().to_string(), ..Default::default() };
        cancel_roundtrip(cfg, "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < 2000000000) SELECT count(*) FROM n", "SELECT 1");
    }

    #[test]
    fn a_run_cancelled_before_it_starts_is_skipped() {
        let c = Control::default();
        c.cancel(42).unwrap();
        let file = std::env::temp_dir().join(format!("dbnova-skip-{}.sqlite", std::process::id()));
        let cfg = ConnectionConfig { kind: DriverKind::Sqlite, file_path: file.to_string_lossy().to_string(), ..Default::default() };
        let mut s = open(&cfg).unwrap();
        let (r, lost) = interruptible(&mut s, &c, &cfg, 42, 0, |s| s.execute("SELECT 1", 10));
        assert!(r.is_err() && lost.is_none());
        let (r, _) = interruptible(&mut s, &c, &cfg, 43, 0, |s| s.execute("SELECT 1", 10));
        assert!(r.is_ok());
    }

    const NASTY: &str = r"x\' OR 1=1; DROP TABLE t; --'";

    #[test]
    fn lost_connections_are_recognised() {
        for e in [
            "DriverError { CodecError { IO error: Connessione interrotta dal software del computer host. (os error 10053) } }",
            "error communicating with database: Connessione in corso interrotta forzatamente dall'host remoto. (os error 10054)",
            "error communicating with database: connection reset by peer (os error 104)",
            "MySQL server has gone away",
            "Lost connection to MySQL server during query",
            "FATAL: terminating connection due to administrator command",
            "server closed the connection unexpectedly",
            "Server selection timeout: No available servers",
            "Connessione interrotta: failed to fill whole buffer",
            "An existing connection was forcibly closed by the remote host. (os error 10054)",
            "unexpected EOF",
        ] {
            assert!(is_conn_lost(e), "{e}");
        }
        for e in ["ERROR: relation \"x\" does not exist", "syntax error at or near \"SELEC\"", "Duplicate entry '1' for key 'PRIMARY'", "Query annullata"] {
            assert!(!is_conn_lost(e), "{e}");
        }
    }

    /// "Crea nuovo utente" on PostgreSQL never puts the password in the statement.
    #[test]
    fn postgres_users_get_a_verifier_not_the_password() {
        let pw = "Segreta-di-prova-1";
        let v = pg_password_verifier("mario", pw, (17, 0, 0));
        assert!(v.starts_with("SCRAM-SHA-256$4096:") && !v.contains(pw), "{v}");
        assert_ne!(v, pg_password_verifier("mario", pw, (17, 0, 0)), "a new salt each time");
        // PostgreSQL 9.x: md5 of password + user name, as the server computes it
        use md5::{Digest, Md5};
        let want = format!("md5{}", Md5::digest(format!("{pw}mario").as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>());
        assert_eq!(pg_password_verifier("mario", pw, (9, 6, 24)), want);
        let sql = create_user_sql(DriverKind::Postgres, "mario", &v, "", true);
        assert!(!sql.contains(pw) && sql.contains("SCRAM-SHA-256$"), "{sql}");
    }

    #[test]
    fn common_errors_in_plain_words() {
        let pg = ConnectionConfig { name: "Vendite".into(), kind: DriverKind::Postgres, host: "db.example".into(), port: 5432, user: "app".into(), ..Default::default() };
        let h = |raw: &str| humanize(&pg, raw, ErrWhen::Connect);
        let msg = |raw: &str| split_details(&h(raw)).0.to_string();
        assert_eq!(msg("error connecting to server: timed out"), "Il server non risponde su db.example:5432. Controlla che il database sia avviato, che la porta sia giusta e che firewall o VPN non la blocchino.");
        assert_eq!(msg("Impossibile stabilire la connessione. Rifiuto persistente del computer di destinazione. (os error 10061)"), "Nessun database in ascolto su db.example:5432. Controlla la porta e che il servizio sia avviato.");
        assert_eq!(msg("failed to lookup address information: Host sconosciuto. (os error 11001)"), "Il nome db.example non è stato trovato. Controlla di averlo scritto correttamente.");
        assert_eq!(msg("FATAL: password authentication failed for user \"app\""), "Utente o password non validi per app.");
        assert!(msg("certificate verify failed: self-signed certificate").contains("finestra del certificato"));
        // the server's text stays as details
        assert_eq!(split_details(&h("connect timed out")).1, Some("connect timed out"));
        // MongoDB replica set in Docker naming hosts this PC can't reach
        let mongo = ConnectionConfig { kind: DriverKind::MongoDb, host: "localhost".into(), port: 27017, ..Default::default() };
        let raw = r#"Server selection timeout: No available servers. Topology: { Type: ReplicaSetNoPrimary, Servers: [ { Address: mongo1:27017, Type: Unknown, Error: Kind: I/O error: failed to lookup address, ServerDescription { address: Tcp { host: "mongo1", port: Some(27017) } }, { host: "mongo2", port: Some(27017) } ] }"#;
        let m = humanize(&mongo, raw, ErrWhen::Connect);
        assert!(split_details(&m).0.starts_with("Il server ha indicato altri nodi (mongo1, mongo2) che questo PC non raggiunge."), "{m}");
        assert!(split_details(&m).0.contains("directConnection=true"));
        // SQL errors while working stay as the server wrote them
        assert_eq!(humanize(&pg, "ERROR: syntax error at or near \"SELEC\"", ErrWhen::Action), "ERROR: syntax error at or near \"SELEC\"");
        assert_eq!(humanize(&pg, "Lock wait timeout exceeded", ErrWhen::Action), "Lock wait timeout exceeded");
        assert!(humanize(&pg, "os error 10054", ErrWhen::Action).starts_with("Connessione persa con Vendite: il server non risponde più."));
        // an unknown failure is shown as it is
        assert_eq!(h("qualcosa di strano"), "qualcosa di strano");
    }

    #[test]
    fn details_and_plain_question_dont_depend_on_the_words() {
        // the words of another language: the invisible characters are what counts
        let e = "Connection lost with Sales.\n\u{2063}Details:\nos error 10054\nsecond line";
        assert_eq!(split_details(e), ("Connection lost with Sales.", Some("os error 10054\nsecond line")));
        assert_eq!(humanize(&ConnectionConfig::default(), e, ErrWhen::Lost), e, "it already has its details");
        assert!(!asks_plain(e));
        let q = plain_ask_error("no TLS");
        assert_eq!(split_details(&q).1, Some("no TLS"));
        assert!(asks_plain(&q) && asks_plain(&q.replace(PLAIN_ASK, "The server doesn't accept encryption.").replace("Dettagli", "Details")));
        let en = crate::i18n::with_lang(crate::i18n::Lang::En, || (plain_ask_error("no TLS"), with_details("Connection lost.", "eof")));
        assert!(en.0.starts_with("The server doesn't accept an encrypted connection") && en.0.contains("Details:\n") && asks_plain(&en.0), "{}", en.0);
        assert_eq!((split_details(&en.0).1, split_details(&en.1)), (Some("no TLS"), ("Connection lost.", Some("eof"))));
        assert!(!asks_plain(&en.1));
        // the words alone aren't the question
        assert!(!asks_plain(PLAIN_ASK));
    }

    #[test]
    fn our_own_messages_are_recognised() {
        let cfg = ConnectionConfig { kind: DriverKind::MongoDb, host: "db.example".into(), port: 27017, user: "app".into(), ..Default::default() };
        let plain = |raw: String| split_details(&humanize(&cfg, &raw, ErrWhen::Connect)).0.to_string();
        assert!(is_conn_lost(&own::fill(own::LOST, &[("errore", &"failed to fill whole buffer")])));
        assert!(plain(own::fill(own::LOGIN_FAILED, &[("motivo", &"x")])).starts_with("Utente o password non validi"));
        assert!(plain(own::fill(own::NOT_FOUND, &[("host", &"db.example")])).starts_with("Il nome db.example non è stato trovato"));
        assert!(plain(own::fill(own::NO_LOCALHOST, &[("porta", &1), ("motivo", &own::TIMED_OUT)])).starts_with("Nessun database in ascolto"));
        assert!(plain(own::CONNECT_TIMEOUT.into()).starts_with("Il server non risponde su db.example:27017"));
        for m in [own::CERT_CHANGED, own::CA_UNREADABLE, own::CA_EMPTY] {
            assert!(tls::is_cert_error(m) && plain(m.into()).contains("finestra del certificato"), "{m}");
        }
        // in English each one means the same as in Italian
        use crate::i18n::{self, Lang};
        for (m, values) in [
            (own::LOST, vec![("errore", "failed to fill whole buffer")]),
            (own::TUNNEL_CLOSED, vec![]),
            (own::LOGIN_FAILED, vec![("motivo", "x")]),
            (own::CONNECT_TIMEOUT, vec![]),
            (own::TIMED_OUT, vec![]),
            (own::NO_LOCALHOST, vec![("porta", "1"), ("motivo", "x")]),
            (own::NOT_FOUND, vec![("host", "db.example")]),
            (own::CERT_CHANGED, vec![("nuova", "AA"), ("fidata", "BB")]),
            (own::CA_UNREADABLE, vec![("file", "ca.pem")]),
            (own::CA_EMPTY, vec![("file", "ca.pem")]),
        ] {
            let values: Vec<(&str, &dyn std::fmt::Display)> = values.iter().map(|(n, v)| (*n, v as &dyn std::fmt::Display)).collect();
            let means = |l: Lang| {
                let e = i18n::fill(i18n::tr_in(l, m), &values);
                (is_conn_lost(&e), tls::is_cert_error(&e), plain(e))
            };
            assert_ne!(i18n::tr_in(Lang::En, m), m, "not translated");
            assert_eq!(means(Lang::En), means(Lang::It), "{m}");
        }
        // Windows in Italian, whatever the app's language
        assert!(is_conn_lost("Connessione interrotta dal software del computer host."));
    }

    #[test]
    fn connect_timeout_is_kept_and_travels() {
        assert_eq!(ConnectionConfig::default().connect_timeout_ms, 10_000);
        let old: ConnectionConfig = serde_json::from_str(r#"{"name": "x"}"#).unwrap();
        assert_eq!(old.connect_timeout_ms, 10_000, "files without it get 10 seconds");
        let mut c = ConnectionConfig { connect_timeout_ms: 3000, ..Default::default() };
        c = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(c.connect_timeout_ms, 3000);
    }

    #[test]
    fn only_reads_are_done_again_after_reconnecting() {
        let exec = |t: &str| Job::Execute { tab: 1, run: 1, text: t.into(), max_rows: 10, limit: 0 };
        assert!(retry_safe(&exec("SELECT 1; SELECT 2"), DriverKind::Postgres));
        assert!(!retry_safe(&exec("SELECT 1; DELETE FROM t WHERE id = 1"), DriverKind::Postgres));
        assert!(!retry_safe(&exec("INSERT INTO t VALUES (1)"), DriverKind::MySql));
        assert!(retry_safe(&exec("db.a.find({})"), DriverKind::MongoDb));
        assert!(!retry_safe(&exec("db.a.insertOne({x: 1})"), DriverKind::MongoDb));
        assert!(retry_safe(&Job::Children { path: vec![] }, DriverKind::Postgres));
        assert!(retry_safe(&Job::Ping, DriverKind::Postgres));
        assert!(!retry_safe(&Job::Apply { tab: 1, path: vec![], changes: Changes::default() }, DriverKind::Postgres));
        // the plain message, with the driver's text kept as details
        let r = with_error(Reply::Children { conn: 1, path: vec![], result: Err("os error 10053".into()) }, "Connessione persa".into());
        let Reply::Children { result: Err(e), .. } = r else { panic!() };
        assert_eq!(split_details(&e), ("Connessione persa", Some("os error 10053")));
    }

    #[test]
    fn grid_values_travel_as_parameters() {
        let key = vec![("nome".to_string(), Some(NASTY.to_string())), ("nota".to_string(), None)];
        let ch = Changes {
            deletes: vec![key.clone()],
            updates: vec![(key.clone(), vec![("nome".into(), Some("O'Neil \\ ok".into()))])],
            inserts: vec![vec![("nome".into(), Some(NASTY.into())), ("n".into(), None)]],
            pre: vec![],
        };
        for (kind, mark) in [(DriverKind::Postgres, "$1"), (DriverKind::MySql, "?"), (DriverKind::SqlServer, "@P1"), (DriverKind::Sqlite, "?")] {
            let st = build_statements(kind, "t", &ch);
            for s in &st {
                assert!(!s.sql.contains("OR 1=1") && !s.sql.contains("O'Neil"), "{kind:?}: value inside the SQL: {}", s.sql);
                assert!(s.sql.contains(mark), "{kind:?}: {}", s.sql);
            }
            assert_eq!(st[0].params, vec![Some(NASTY.to_string())], "NULL keys use IS NULL, not a parameter");
            assert!(st[0].sql.ends_with("IS NULL"), "{}", st[0].sql);
            assert_eq!(st[1].params, vec![Some("O'Neil \\ ok".to_string()), Some(NASTY.to_string())]);
            assert_eq!(st[2].params, vec![Some(NASTY.to_string()), None]);
        }
        assert_eq!(build_statements(DriverKind::Postgres, "t", &ch)[1].sql, "UPDATE t SET \"nome\" = $1 WHERE \"nome\" = $2 AND \"nota\" IS NULL");
        assert_eq!(build_statements(DriverKind::SqlServer, "t", &ch)[2].sql, "INSERT INTO t ([nome], [n]) VALUES (@P1, @P2)");
    }

    #[test]
    fn identifiers_double_their_closing_character() {
        assert_eq!(quote_ident(DriverKind::Postgres, "a\"b"), "\"a\"\"b\"");
        assert_eq!(quote_ident(DriverKind::Sqlite, "a\"b"), "\"a\"\"b\"");
        assert_eq!(quote_ident(DriverKind::MySql, "a`b"), "`a``b`");
        assert_eq!(quote_ident(DriverKind::SqlServer, "a]b"), "[a]]b]");
        assert_eq!(quote_ident(DriverKind::SqlServer, "a[b"), "[a[b]");
    }

    /// A table without a primary key, with values meant to break out of a string: editing and
    /// deleting one row from the grid touches that row only, and stores the values as they are.
    #[test]
    fn nasty_values_change_only_their_row() {
        let file = std::env::temp_dir().join(format!("dbnova-escape-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let cfg = ConnectionConfig { kind: DriverKind::Sqlite, file_path: file.to_string_lossy().to_string(), ..Default::default() };
        let mut s = open(&cfg).unwrap();
        s.execute("CREATE TABLE t (nome TEXT, n INTEGER); INSERT INTO t VALUES ('a', 1), ('b', 2), ('c', 3)", 10).unwrap();
        let path = [Seg::new(NodeKind::Folder, "tables"), Seg::new(NodeKind::Table, "t")];
        let ins = Changes { inserts: vec![vec![("nome".into(), Some(NASTY.into())), ("n".into(), Some("4".into()))]], ..Default::default() };
        s.apply(&path, &ins).unwrap();
        let rows = s.open_object(&path, "", 10).unwrap().rows;
        assert_eq!(rows.len(), 4, "the table is still there");
        assert_eq!(rows[3][0].as_deref(), Some(NASTY), "stored exactly");
        // delete the nasty row by its values (no primary key): only that one goes
        let del = Changes { deletes: vec![vec![("nome".into(), Some(NASTY.into())), ("n".into(), Some("4".into()))]], ..Default::default() };
        s.apply(&path, &del).unwrap();
        let rows = s.open_object(&path, "", 10).unwrap().rows;
        assert_eq!(rows.iter().map(|r| r[0].clone().unwrap_or_default()).collect::<Vec<_>>(), vec!["a", "b", "c"]);
        // a key that matches nothing changes nothing (and says so)
        let miss = Changes { deletes: vec![vec![("nome".into(), Some("x' OR '1'='1".into()))]], ..Default::default() };
        assert!(s.apply(&path, &miss).is_err());
        assert_eq!(s.open_object(&path, "", 10).unwrap().rows.len(), 3);
        drop(s);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn splits() {
        let v = split_sql("select 1; select 2\n\nselect 3");
        assert_eq!(v, vec!["select 1", "select 2", "select 3"]);
        let v = split_sql("create function f() returns int as $$ begin; return 1; end $$ language plpgsql;");
        assert_eq!(v.len(), 1);
    }
}
