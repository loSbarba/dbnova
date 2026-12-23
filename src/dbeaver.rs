//! "Importa da DBeaver…": reads DBeaver's `data-sources*.json` files (one or more per project
//! of its workspace) and turns their connections and folders into Dbnova's.
//! Passwords are never read: DBeaver keeps them in `credentials-config.json`, encrypted, and
//! that file is left alone. A user name written in clear is taken; the rest is asked at the
//! first connection. Every field may be missing: what isn't there gets the driver's default.

use crate::i18n::{tr_in, Lang};
use crate::model::{self, ConnectionConfig, DriverKind, Store};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The DBeaver workspaces on this computer that exist: Windows %APPDATA%\DBeaverData\workspace6,
/// macOS ~/Library/DBeaverData/workspace6, Linux ~/.local/share/DBeaverData/workspace6 and the
/// Flatpak and Snap copies.
pub fn workspaces() -> Vec<PathBuf> {
    workspace_candidates().into_iter().filter(|p| p.is_dir()).collect()
}

/// Where DBeaver keeps its workspace on this system (whether or not it is there).
pub fn workspace_candidates() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    let home = dirs::home_dir();
    if cfg!(target_os = "windows") {
        if let Some(d) = dirs::config_dir() {
            v.push(d.join("DBeaverData").join("workspace6"));
        }
    } else if cfg!(target_os = "macos") {
        if let Some(h) = &home {
            v.push(h.join("Library").join("DBeaverData").join("workspace6"));
        }
    } else {
        if let Some(d) = dirs::data_dir() {
            v.push(d.join("DBeaverData").join("workspace6"));
        }
        if let Some(h) = &home {
            v.push(h.join(".local/share/DBeaverData/workspace6"));
            v.push(h.join(".var/app/io.dbeaver.DBeaverCommunity/data/DBeaverData/workspace6"));
            v.push(h.join("snap/dbeaver-ce/current/.local/share/DBeaverData/workspace6"));
        }
    }
    v.dedup();
    v
}

/// Every `data-sources*.json` in a workspace's projects: (project name, file).
pub fn files_in(workspace: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(workspace) else { return out };
    let mut projects: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect();
    projects.sort();
    for p in projects {
        let meta = p.join(".dbeaver");
        let Ok(rd) = std::fs::read_dir(&meta) else { continue };
        let mut files: Vec<PathBuf> = rd
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|f| f.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("data-sources") && n.ends_with(".json")))
            .collect();
        files.sort();
        let project = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        out.extend(files.into_iter().map(|f| (project.clone(), f)));
    }
    out
}

/// One connection found in a DBeaver file.
#[derive(Clone, Debug)]
pub struct Found {
    pub project: String,
    pub name: String,
    /// DBeaver's type, for the list ("PostgreSQL", "postgresql / postgres-jdbc")
    pub type_label: String,
    /// "host:port", or the file for SQLite
    pub place: String,
    /// the connection ready to add (None: a database Dbnova can't open yet)
    pub conn: Option<ConnectionConfig>,
    /// DBeaver's folder ("Produzione/Europa"), if any
    pub folder: Option<String>,
    /// to import (ticked)
    pub selected: bool,
    /// the connection already here with the same name or the same server, if any
    pub duplicate_of: Option<String>,
    /// for a duplicate: import it anyway (otherwise skipped)
    pub import_anyway: bool,
    /// what to check after importing it (SSH chain cut to one server, missing SSH user…)
    pub notes: Vec<Note>,
}

/// What to check in a connection after importing it.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    /// a chain of SSH servers: only the first was taken, in place of the last
    SshChain { servers: usize, first: String, main: String },
    SshUser,
    /// the key file DBeaver names (it can be empty)
    SshKeyFile(String),
}

impl Note {
    /// In the language on screen, or in Italian for the log.
    pub fn text(&self, l: Lang) -> String {
        match self {
            Note::SshChain { servers, first, main } => tf_in!(
                l,
                "tunnel SSH con {n} server in catena: le catene di più server SSH non sono supportate, è stato importato solo il primo ({primo}) al posto di {server}. Controlla la connessione.",
                n = servers,
                primo = first,
                server = main,
            ),
            Note::SshUser => tr_in(l, tn!("utente SSH da indicare nella scheda SSH (DBeaver lo tiene tra le credenziali cifrate).")).into(),
            Note::SshKeyFile(f) if f.is_empty() => tr_in(l, tn!("file della chiave SSH da scegliere nella scheda SSH.")).into(),
            Note::SshKeyFile(f) => tf_in!(l, "file della chiave SSH da scegliere nella scheda SSH ({file}).", file = f),
        }
    }
}

/// What a file holds: its folders (path, parent path) and connections.
#[derive(Clone, Debug, Default)]
pub struct Parsed {
    pub folders: Vec<(String, Option<String>)>,
    pub found: Vec<Found>,
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").trim()
}

/// DBeaver's provider and driver ids → Dbnova's driver, when it is one Dbnova opens.
pub fn map_driver(provider: &str, driver: &str) -> Option<&'static str> {
    let (p, d) = (provider.to_ascii_lowercase(), driver.to_ascii_lowercase());
    Some(match (p.as_str(), d.as_str()) {
        (_, d) if d.contains("sqlite") => "sqlite",
        (_, d) if d.contains("mariadb") => "mariadb",
        (_, d) if d.contains("cockroach") => "cockroach",
        (_, d) if d.contains("redshift") => "redshift",
        (_, d) if d.contains("timescale") => "timescale",
        (_, d) if d.contains("greenplum") => "greenplum",
        (_, d) if d.contains("yugabyte") => "yugabyte",
        (_, d) if d.contains("tidb") => "tidb",
        (_, d) if d.contains("csv") => "csv",
        ("postgresql", _) | (_, "postgres-jdbc") => "postgres",
        ("mysql", _) => "mysql",
        ("mssql" | "sqlserver", _) => "sqlserver",
        (_, d) if d.starts_with("mssql") || d.contains("sqlserver") => "sqlserver",
        ("mongodb" | "mongo", _) => "mongodb",
        (_, d) if d.contains("mongo") => "mongodb",
        ("sqlite", _) => "sqlite",
        _ => return None,
    })
}

/// "jdbc:postgresql://h:5433/db?x" → (h, 5433, db); "jdbc:sqlserver://h:1433;databaseName=x"
/// → (h, 1433, x); "jdbc:sqlite:/path" → ("", 0, /path).
fn parse_jdbc(url: &str) -> (String, u16, String) {
    let u = url.trim().trim_start_matches("jdbc:");
    if let Some(rest) = u.strip_prefix("sqlite:") {
        return (String::new(), 0, rest.to_string());
    }
    let Some((_, after)) = u.split_once("://") else { return (String::new(), 0, String::new()) };
    let (hostport, mut tail) = match after.find(['/', ';', '?']) {
        Some(i) => (&after[..i], &after[i..]),
        None => (after, ""),
    };
    let hostport = hostport.rsplit('@').next().unwrap_or(hostport);
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(']') || hostport.starts_with('[') => (h.trim_matches(['[', ']']).to_string(), p.parse().unwrap_or(0)),
        _ => (hostport.to_string(), 0),
    };
    let mut db = String::new();
    if let Some(t) = tail.strip_prefix('/') {
        db = t.split(['?', ';', '/']).next().unwrap_or("").to_string();
        tail = "";
    }
    for part in tail.split([';', '&', '?']) {
        if let Some((k, v)) = part.split_once('=') {
            if k.eq_ignore_ascii_case("databaseName") || k.eq_ignore_ascii_case("database") {
                db = v.to_string();
            }
        }
    }
    (host, port, db)
}

/// A JSON value written as a boolean or as "true"/"false".
fn flag(v: Option<&Value>) -> Option<bool> {
    match v {
        Some(Value::Bool(b)) => Some(*b),
        Some(Value::String(s)) => s.trim().parse().ok(),
        _ => None,
    }
}

/// A JSON value written as a number or as text.
fn number(v: Option<&Value>) -> u64 {
    match v {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// DBeaver's SSH tunnel (`configuration.handlers.ssh_tunnel`, older files: `handlers` beside
/// `configuration`): server, port, user (when written in clear: usually DBeaver keeps it in its
/// encrypted credentials) and how it logs in. No password, no key content. A chain of jump
/// servers can't be done here: the first server of the chain is taken, with a note.
fn ssh_tunnel(c: &Value, cfgv: &Value) -> Option<(model::SshTunnel, Vec<Note>)> {
    let h = cfgv.get("handlers").and_then(|h| h.get("ssh_tunnel")).or_else(|| c.get("handlers").and_then(|h| h.get("ssh_tunnel")))?;
    if flag(h.get("enabled")) != Some(true) {
        return None;
    }
    let props = h.get("properties").cloned().unwrap_or(Value::Null);
    let auth = |t: &str| match t.to_ascii_uppercase().as_str() {
        "PUBLIC_KEY" => model::SshAuth::Key,
        "AGENT" => model::SshAuth::Agent,
        _ => model::SshAuth::Password,
    };
    let main_user = match s(&props, "user") {
        "" => s(h, "user"),
        u => u,
    };
    let mut t = model::SshTunnel {
        enabled: true,
        host: s(&props, "host").trim().to_string(),
        port: number(props.get("port")).clamp(0, 65535) as u16,
        user: main_user.trim().to_string(),
        auth: auth(s(&props, "authType")),
        key_path: s(&props, "keyPath").trim().to_string(),
        ..Default::default()
    };
    let mut notes = Vec::new();
    // jump servers: jumpServer.count, jumpServer0.host, .port, .name (the user), .authType, .enabled
    let count = number(props.get("jumpServer.count")).min(32);
    let jumps: Vec<usize> = (0..count as usize)
        .filter(|i| flag(props.get(format!("jumpServer{i}.enabled").as_str())) != Some(false) && !s(&props, &format!("jumpServer{i}.host")).trim().is_empty())
        .collect();
    if let Some(&first) = jumps.first() {
        let main = t.label();
        let j = |k: &str| s(&props, &format!("jumpServer{first}.{k}")).trim().to_string();
        t.host = j("host");
        t.port = number(props.get(format!("jumpServer{first}.port").as_str())).clamp(0, 65535) as u16;
        t.user = j("name");
        t.auth = auth(&j("authType"));
        t.key_path = j("keyPath");
        notes.push(Note::SshChain { servers: jumps.len() + 1, first: t.label(), main });
    }
    if t.port == 0 {
        t.port = 22;
    }
    if t.user.is_empty() {
        notes.push(Note::SshUser);
    }
    if t.auth == model::SshAuth::Key && (t.key_path.is_empty() || t.key_path.contains("${")) {
        notes.push(Note::SshKeyFile(t.key_path.clone()));
    }
    Some((t, notes))
}

/// Reads one data-sources file. Damaged or foreign files give a message, never a crash.
pub fn parse(text: &str, project: &str) -> Result<Parsed, String> {
    let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| t!("Il file non è un elenco di connessioni di DBeaver (data-sources.json) oppure è rovinato.").to_string())?;
    let Some(conns) = root.get("connections").and_then(|c| c.as_object()) else {
        return Err(t!("Il file non contiene connessioni di DBeaver.").into());
    };
    let mut out = Parsed::default();
    if let Some(f) = root.get("folders").and_then(|f| f.as_object()) {
        for (path, v) in f {
            let parent = v.get("parent").and_then(|p| p.as_str()).filter(|p| !p.is_empty()).map(|p| p.to_string());
            out.folders.push((path.clone(), parent));
        }
    }
    for (id, c) in conns {
        let cfgv = c.get("configuration").cloned().unwrap_or(Value::Null);
        let provider = s(c, "provider");
        let driver = s(c, "driver");
        let name = match s(c, "name") {
            "" => id.clone(),
            n => n.to_string(),
        };
        let mut host = s(&cfgv, "host").to_string();
        let mut port: u16 = match cfgv.get("port") {
            Some(Value::String(p)) => p.trim().parse().unwrap_or(0),
            Some(Value::Number(n)) => n.as_u64().unwrap_or(0) as u16,
            _ => 0,
        };
        let mut database = s(&cfgv, "database").to_string();
        let url = s(&cfgv, "url");
        if (host.is_empty() || database.is_empty()) && !url.is_empty() {
            let (h, p, d) = parse_jdbc(url);
            if host.is_empty() {
                host = h;
            }
            if port == 0 {
                port = p;
            }
            if database.is_empty() {
                database = d;
            }
        }
        let user = s(&cfgv, "user").to_string();
        let mapped = map_driver(provider, driver);
        let type_label = match mapped {
            Some(m) => model::driver(m).name.to_string(),
            None if !driver.is_empty() => format!("{provider} / {driver}"),
            None => provider.to_string(),
        };
        let mut notes = Vec::new();
        let tunnel = ssh_tunnel(c, &cfgv);
        let conn = mapped.map(|m| {
            let mut x = ConnectionConfig::for_driver(model::driver(m));
            x.name = name.clone();
            if x.kind.is_file() {
                x.file_path = if database.is_empty() { s(&cfgv, "url").trim_start_matches("jdbc:sqlite:").to_string() } else { database.clone() };
            } else {
                if !host.is_empty() {
                    x.host = host.clone();
                }
                if port != 0 {
                    x.port = port;
                }
                if !database.is_empty() || x.kind == DriverKind::MongoDb {
                    x.database = database.clone();
                }
                // the user name only when DBeaver wrote it in clear; else it is asked
                x.user = user.clone();
                x.ask_login = user.is_empty();
                // no password from DBeaver: asked at the first connection, then offered for saving
                x.save_password = false;
            }
            x.environment = match s(&cfgv, "type") {
                "prod" => "prod".into(),
                "test" | "dev" => "dev".into(),
                _ => String::new(),
            };
            x.read_only = c.get("read-only").and_then(|r| r.as_bool()).unwrap_or(false);
            if let Some((t, n)) = tunnel.clone().filter(|_| !x.kind.is_file()) {
                x.ssh = t;
                notes = n;
            }
            x
        });
        let place = if conn.as_ref().is_some_and(|c| c.kind.is_file()) {
            conn.as_ref().map(|c| c.file_path.clone()).unwrap_or_default()
        } else if host.is_empty() {
            url.to_string()
        } else if port != 0 {
            format!("{host}:{port}")
        } else {
            host.clone()
        };
        let folder = c.get("folder").and_then(|f| f.as_str()).filter(|f| !f.is_empty()).map(|f| f.to_string());
        out.found.push(Found {
            project: project.to_string(),
            name,
            type_label,
            place,
            selected: conn.is_some(),
            conn,
            folder,
            duplicate_of: None,
            import_anyway: false,
            notes,
        });
    }
    out.found.sort_by_key(|f| f.name.to_lowercase());
    Ok(out)
}

/// Marks the connections that look already imported: same name, or same kind, server and database.
pub fn mark_duplicates(store: &Store, found: &mut [Found]) {
    for f in found.iter_mut() {
        let Some(c) = &f.conn else { continue };
        let dup = store.connections.iter().find(|x| {
            x.name.trim().eq_ignore_ascii_case(c.name.trim())
                || (x.kind == c.kind && crate::transfer::server_key(x) == crate::transfer::server_key(c) && x.database.eq_ignore_ascii_case(&c.database))
        });
        f.duplicate_of = dup.map(|x| x.name.clone());
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Summary {
    pub imported: usize,
    pub skipped: usize,
    pub unsupported: usize,
    /// the imported connections that need a look, with what to check
    pub notes: Vec<(String, Note)>,
}

impl Summary {
    /// "12 importate, 2 saltate, 1 non supportata"
    pub fn text(&self, l: Lang) -> String {
        [
            if self.imported == 1 { tf_in!(l, "{n} importata", n = 1) } else { tf_in!(l, "{n} importate", n = self.imported) },
            if self.skipped == 1 { tf_in!(l, "{n} saltata", n = 1) } else { tf_in!(l, "{n} saltate", n = self.skipped) },
            if self.unsupported == 1 { tf_in!(l, "{n} non supportata", n = 1) } else { tf_in!(l, "{n} non supportate", n = self.unsupported) },
        ]
        .join(", ")
    }

    /// "«name»: what to check", one line each.
    pub fn note_lines(&self, l: Lang) -> Vec<String> {
        self.notes.iter().map(|(name, n)| tf_in!(l, "«{nome}»: {nota}", nome = name, nota = n.text(l))).collect()
    }
}

/// The folder at DBeaver `path` in the store (made with its parents when missing).
fn folder_for(store: &mut Store, folders: &[(String, Option<String>)], path: &str, depth: usize) -> Option<u64> {
    if depth > 32 {
        return None;
    }
    // DBeaver names a folder by its whole path ("A/B"); its parent is given, or before the last "/"
    let parent_path = folders
        .iter()
        .find(|f| f.0 == path)
        .and_then(|f| f.1.clone())
        .or_else(|| path.rsplit_once('/').map(|(p, _)| p.to_string()));
    let parent = parent_path.filter(|p| p != path).and_then(|p| folder_for(store, folders, &p, depth + 1));
    let name = path.rsplit('/').next().unwrap_or(path).trim();
    let name = if name.is_empty() { t!("Cartella importata") } else { name };
    let found = store.folders.iter().find(|x| x.parent == parent && x.name.eq_ignore_ascii_case(name)).map(|x| x.id);
    Some(found.unwrap_or_else(|| store.new_folder(name, parent)))
}

/// Adds the ticked connections (duplicates only when asked), with their folders.
pub fn apply(store: &mut Store, parsed: &[(String, Parsed)]) -> (Summary, Vec<u64>) {
    let mut sum = Summary::default();
    let mut ids = Vec::new();
    for (_, p) in parsed {
        for f in &p.found {
            let Some(c) = &f.conn else {
                sum.unsupported += 1;
                continue;
            };
            if !f.selected || (f.duplicate_of.is_some() && !f.import_anyway) {
                sum.skipped += 1;
                continue;
            }
            let mut c = c.clone();
            c.id = store.next_id.max(1);
            store.next_id = c.id + 1;
            c.folder = f.folder.as_deref().and_then(|path| folder_for(store, &p.folders, path, 0));
            ids.push(c.id);
            for n in &f.notes {
                sum.notes.push((c.name.clone(), n.clone()));
            }
            store.connections.push(c);
            sum.imported += 1;
        }
    }
    (sum, ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "folders": { "Produzione": {}, "Produzione/Europa": { "parent": "Produzione" } },
      "connections": {
        "postgres-jdbc-1": {
          "provider": "postgresql", "driver": "postgres-jdbc", "name": "Ordini EU", "save-password": true,
          "folder": "Produzione/Europa", "read-only": true,
          "configuration": { "host": "ordini.example", "port": "5433", "database": "ordini", "url": "jdbc:postgresql://ordini.example:5433/ordini",
                             "type": "prod", "auth-model": "native", "user": "app" }
        },
        "mysql8-2": { "provider": "mysql", "driver": "mysql8", "name": "Clienti",
          "configuration": { "host": "clienti.example", "port": "3306", "type": "dev" } },
        "mssql-3": { "provider": "sqlserver", "driver": "mssql_jdbc_ms_new", "name": "Contabilità",
          "configuration": { "url": "jdbc:sqlserver://conta.example:1444;databaseName=conti", "type": "test" } },
        "sqlite-4": { "provider": "generic", "driver": "sqlite_jdbc", "name": "Locale",
          "configuration": { "url": "jdbc:sqlite:C:/dati/locale.db" } },
        "oracle-5": { "provider": "oracle", "driver": "oracle_thin", "name": "Vecchio ERP",
          "configuration": { "host": "erp.example", "port": "1521" } },
        "empty-6": {}
      }
    }"#;

    fn by_name<'a>(p: &'a Parsed, n: &str) -> &'a Found {
        p.found.iter().find(|f| f.name == n).unwrap_or_else(|| panic!("{n} missing"))
    }

    #[test]
    fn reads_connections_types_and_folders() {
        let p = parse(SAMPLE, "General").unwrap();
        assert_eq!(p.found.len(), 6);
        let pg = by_name(&p, "Ordini EU");
        let c = pg.conn.as_ref().unwrap();
        assert_eq!((c.kind, c.host.as_str(), c.port, c.database.as_str(), c.user.as_str()), (DriverKind::Postgres, "ordini.example", 5433, "ordini", "app"));
        assert!(c.is_production() && c.read_only);
        assert!(!c.save_password && c.password.is_empty(), "no password is ever read");
        assert!(c.needs_password_prompt());
        assert_eq!(pg.folder.as_deref(), Some("Produzione/Europa"));
        let my = by_name(&p, "Clienti").conn.clone().unwrap();
        assert_eq!((my.kind, my.port, my.environment.as_str()), (DriverKind::MySql, 3306, "dev"));
        assert!(my.user.is_empty() && my.ask_login && my.needs_password_prompt(), "no user in clear: both are asked");
        let ms = by_name(&p, "Contabilità").conn.clone().unwrap();
        assert_eq!((ms.kind, ms.host.as_str(), ms.port, ms.database.as_str()), (DriverKind::SqlServer, "conta.example", 1444, "conti"));
        let lite = by_name(&p, "Locale").conn.clone().unwrap();
        assert_eq!((lite.kind, lite.file_path.as_str()), (DriverKind::Sqlite, "C:/dati/locale.db"));
        assert!(!lite.needs_password_prompt());
        let ora = by_name(&p, "Vecchio ERP");
        assert!(ora.conn.is_none() && !ora.selected, "not supported: listed but not ticked");
        assert_eq!(ora.place, "erp.example:1521");
        // a connection with nothing in it still gets a name, and doesn't stop the others
        assert!(by_name(&p, "empty-6").conn.is_none());
    }

    #[test]
    fn damaged_or_foreign_files_give_a_message() {
        for bad in ["", "{", "[]", r#"{"format": "dbnova-connessioni"}"#, r#"{"connections": 3}"#] {
            assert!(parse(bad, "x").is_err(), "{bad:?}");
        }
        assert!(parse(r#"{"connections": {}}"#, "x").unwrap().found.is_empty());
    }

    #[test]
    fn imports_ticked_ones_with_folders_and_skips_duplicates() {
        let mut store = Store { next_id: 10, ..Default::default() };
        store.connections.push(ConnectionConfig { id: 1, name: "clienti".into(), kind: DriverKind::MySql, host: "altro".into(), ..Default::default() });
        let mut p = parse(SAMPLE, "General").unwrap();
        mark_duplicates(&store, &mut p.found);
        assert_eq!(by_name(&p, "Clienti").duplicate_of.as_deref(), Some("clienti"));
        let (s, ids) = apply(&mut store, &[("f".into(), p.clone())]);
        assert_eq!(s, Summary { imported: 3, skipped: 1, unsupported: 2, notes: vec![] });
        assert_eq!(s.text(Lang::It), "3 importate, 1 saltata, 2 non supportate");
        assert_eq!(s.text(Lang::En), "3 imported, 1 skipped, 2 not supported");
        assert_eq!(ids.len(), 3);
        let pg = store.connections.iter().find(|c| c.name == "Ordini EU").unwrap();
        assert_eq!(store.folder_path(pg.folder.unwrap()), "Produzione / Europa");
        // importing the duplicate anyway, and the same folders are reused
        let folders = store.folders.len();
        for f in p.found.iter_mut() {
            f.selected = f.name == "Clienti" || f.name == "Ordini EU";
            f.import_anyway = true;
        }
        let (s, _) = apply(&mut store, &[("f".into(), p)]);
        assert_eq!(s.imported, 2);
        assert_eq!(store.folders.len(), folders);
    }

    #[test]
    fn ssh_tunnels_are_imported_without_secrets() {
        let text = r#"{ "connections": {
          "pg-ssh": { "provider": "postgresql", "driver": "postgres-jdbc", "name": "Via bastion",
            "configuration": { "host": "localhost", "port": "5432", "database": "app",
              "handlers": { "ssh_tunnel": { "type": "TUNNEL", "enabled": true, "save-password": true,
                "properties": { "host": "bastion.example", "port": 2222, "authType": "PUBLIC_KEY",
                  "keyPath": "C:/Users/utente/.ssh/id_ed25519", "implementation": "sshj" } } } } },
          "my-ssh": { "provider": "mysql", "driver": "mysql8", "name": "Con utente",
            "configuration": { "host": "10.0.0.5", "port": "3306",
              "handlers": { "ssh_tunnel": { "enabled": "true",
                "properties": { "host": "gw.example", "port": "22", "user": "ops", "authType": "AGENT" } } } } },
          "pg-off": { "provider": "postgresql", "driver": "postgres-jdbc", "name": "Tunnel spento",
            "configuration": { "host": "db", "handlers": { "ssh_tunnel": { "enabled": false, "properties": { "host": "x" } } } } },
          "pg-jump": { "provider": "postgresql", "driver": "postgres-jdbc", "name": "Catena",
            "configuration": { "host": "db.internal", "port": "5432",
              "handlers": { "ssh_tunnel": { "type": "TUNNEL", "enabled": true,
                "properties": { "jumpServer.count": 1, "jumpServer0.host": "jump.example.com", "jumpServer0.port": 22,
                  "jumpServer0.name": "jumpuser", "jumpServer0.authType": "PASSWORD", "jumpServer0.enabled": true,
                  "host": "db.internal.example.com", "port": 22, "authType": "PUBLIC_KEY", "keyPath": "${project.path}/Keys/id_rsa" } } } } }
        } }"#;
        let p = parse(text, "General").unwrap();
        let c = by_name(&p, "Via bastion").conn.clone().unwrap();
        assert!(c.ssh.enabled && c.uses_tunnel());
        assert_eq!((c.ssh.host.as_str(), c.ssh.port, c.ssh.auth), ("bastion.example", 2222, crate::model::SshAuth::Key));
        assert_eq!(c.ssh.key_path, "C:/Users/utente/.ssh/id_ed25519");
        assert!(c.ssh.secret.is_empty() && c.ssh.host_key.is_none(), "no secrets, the key is confirmed at the first connection");
        assert!(by_name(&p, "Via bastion").notes.contains(&Note::SshUser), "user missing: noted");
        let c = by_name(&p, "Con utente").conn.clone().unwrap();
        assert_eq!((c.ssh.host.as_str(), c.ssh.port, c.ssh.user.as_str(), c.ssh.auth), ("gw.example", 22, "ops", crate::model::SshAuth::Agent));
        assert!(by_name(&p, "Con utente").notes.is_empty());
        assert!(!by_name(&p, "Tunnel spento").conn.as_ref().unwrap().ssh.enabled);
        // a chain: the first server only, and a note for the summary
        let f = by_name(&p, "Catena");
        let c = f.conn.clone().unwrap();
        assert_eq!((c.ssh.host.as_str(), c.ssh.user.as_str(), c.ssh.auth), ("jump.example.com", "jumpuser", crate::model::SshAuth::Password));
        assert!(f.notes.iter().map(|n| n.text(Lang::It)).any(|n| n.contains("catene di più server SSH non sono supportate") && n.contains("db.internal.example.com")), "{:?}", f.notes);
        let mut store = Store { no_save: true, ..Default::default() };
        let parsed = vec![("data-sources.json".to_string(), p)];
        let (sum, _) = apply(&mut store, &parsed);
        assert!(sum.note_lines(Lang::It).iter().any(|n| n.starts_with("«Catena»: ") && n.contains("Controlla la connessione")), "{:?}", sum.notes);
        // the same server through different SSH servers isn't a duplicate
        let mut a = store.connections[0].clone();
        a.ssh.host = "altro-bastion.example".into();
        assert_ne!(crate::transfer::server_key(&a), crate::transfer::server_key(&store.connections[0]));
    }

    #[test]
    fn jdbc_addresses() {
        assert_eq!(parse_jdbc("jdbc:postgresql://h:5433/db?ssl=true"), ("h".into(), 5433, "db".into()));
        assert_eq!(parse_jdbc("jdbc:mysql://u@h/db"), ("h".into(), 0, "db".into()));
        assert_eq!(parse_jdbc("jdbc:sqlserver://h;databaseName=x"), ("h".into(), 0, "x".into()));
        assert_eq!(parse_jdbc("jdbc:sqlite:/tmp/a.db"), (String::new(), 0, "/tmp/a.db".into()));
        assert_eq!(parse_jdbc("niente"), (String::new(), 0, String::new()));
    }
}
