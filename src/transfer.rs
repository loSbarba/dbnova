//! Export and import of connections and folders: `.dbnova` files (JSON).
//!
//! Without passwords (the default) the file is readable JSON. With passwords the whole content
//! is encrypted (ChaCha20-Poly1305, key from the chosen password with PBKDF2-SHA256): without that
//! password the file doesn't open. Reading never trusts the file: anything damaged or from
//! another program gives a clear message, never a crash.

use crate::crypt;
use crate::model::{ConnectionConfig, Folder, Store, split_url_password, strip_url_secrets};
use crate::snippets::Snippet;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const FORMAT: &str = "dbnova-connessioni";
pub const VERSION: u32 = 1;
/// Bigger files are refused before reading them.
pub const MAX_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Plain {
    format: String,
    version: u32,
    app: String,
    with_passwords: bool,
    folders: Vec<Folder>,
    connections: Vec<ConnectionConfig>,
    /// Optional section (0.8.0): older versions ignore it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    snippets: Vec<Snippet>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Sealed {
    format: String,
    version: u32,
    app: String,
    encrypted: bool,
    kdf: String,
    rounds: u32,
    salt: String,
    data: String,
}

/// What a file holds, once opened.
#[derive(Debug, Clone)]
pub struct Bundle {
    pub folders: Vec<Folder>,
    pub connections: Vec<ConnectionConfig>,
    pub with_passwords: bool,
    pub snippets: Vec<Snippet>,
}

#[derive(Debug, PartialEq)]
pub enum ReadError {
    /// encrypted: ask the password and read again
    NeedsPassword,
    WrongPassword,
    /// not a Dbnova connections file, damaged, or from a newer version (the message says which)
    Invalid(String),
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReadError::NeedsPassword => write!(f, "Il file è protetto da una password"),
            ReadError::WrongPassword => write!(f, "Password errata, oppure il file è stato rovinato"),
            ReadError::Invalid(m) => write!(f, "{m}"),
        }
    }
}

/// Writes the file content. `conns` must already hold their passwords when `password` is given
/// (the file is then encrypted with it); without it no password goes in the file. `snippets`
/// go in their own section (none: no section).
pub fn export(folders: &[Folder], conns: &[ConnectionConfig], snippets: &[Snippet], password: Option<&str>, rounds: u32) -> Result<String, String> {
    let with_passwords = password.is_some();
    let connections: Vec<ConnectionConfig> = conns
        .iter()
        .map(|c| {
            let mut c = c.clone();
            // a password written in the address never goes out in clear
            let (url, in_url) = split_url_password(&c.url);
            c.url = url;
            if c.password.is_empty() {
                c.password = in_url.unwrap_or_default();
            }
            if with_passwords {
                c.save_password = !c.password.is_empty() || c.save_password;
            } else {
                c.password.clear();
                c.save_password = false;
                // nor any other secret written in the address (sslpassword, keys, tokens…)
                c.url = strip_url_secrets(&c.url);
            }
            c.sample = false;
            c
        })
        .collect();
    let plain = Plain { format: FORMAT.into(), version: VERSION, app: env!("CARGO_PKG_VERSION").into(), with_passwords, folders: folders.to_vec(), connections, snippets: snippets.to_vec() };
    let json = serde_json::to_string_pretty(&plain).map_err(|e| e.to_string())?;
    let Some(pw) = password else { return Ok(json) };
    let salt: [u8; 16] = crypt::random()?;
    let key = crypt::derive(pw, &salt, rounds);
    let data = crypt::seal(&key, json.as_bytes())?;
    let sealed = Sealed {
        format: FORMAT.into(),
        version: VERSION,
        app: env!("CARGO_PKG_VERSION").into(),
        encrypted: true,
        kdf: "pbkdf2-sha256".into(),
        rounds,
        salt: crypt::b64(&salt),
        data: crypt::b64(&data),
    };
    serde_json::to_string_pretty(&sealed).map_err(|e| e.to_string())
}

const NOT_OURS: &str = "Questo file non è un elenco di connessioni di Dbnova (oppure è rovinato).";

/// Reads a file's content. Encrypted files need `password`.
pub fn read(text: &str, password: Option<&str>) -> Result<Bundle, ReadError> {
    let text = text.trim_start_matches('\u{feff}');
    let head: serde_json::Value = serde_json::from_str(text).map_err(|_| ReadError::Invalid(NOT_OURS.into()))?;
    if head.get("format").and_then(|f| f.as_str()) != Some(FORMAT) {
        return Err(ReadError::Invalid(NOT_OURS.into()));
    }
    let version = head.get("version").and_then(|v| v.as_u64()).unwrap_or(0);
    if version == 0 || version > VERSION as u64 {
        return Err(ReadError::Invalid(format!("Il file è stato creato da una versione più nuova di Dbnova ({}): aggiorna l'app per aprirlo.", head.get("app").and_then(|a| a.as_str()).unwrap_or("?"))));
    }
    let plain_text = if head.get("encrypted").and_then(|e| e.as_bool()) == Some(true) {
        let Some(pw) = password else { return Err(ReadError::NeedsPassword) };
        let s: Sealed = serde_json::from_value(head).map_err(|_| ReadError::Invalid(NOT_OURS.into()))?;
        if s.kdf != "pbkdf2-sha256" || s.rounds == 0 || s.rounds > 10_000_000 {
            return Err(ReadError::Invalid(NOT_OURS.into()));
        }
        let salt = crypt::unb64(&s.salt).map_err(|_| ReadError::Invalid(NOT_OURS.into()))?;
        let data = crypt::unb64(&s.data).map_err(|_| ReadError::Invalid(NOT_OURS.into()))?;
        let key = crypt::derive(pw, &salt, s.rounds);
        let plain = crypt::open(&key, &data).map_err(|_| ReadError::WrongPassword)?;
        String::from_utf8(plain).map_err(|_| ReadError::Invalid(NOT_OURS.into()))?
    } else {
        text.to_string()
    };
    let p: Plain = serde_json::from_str(&plain_text).map_err(|_| ReadError::Invalid(NOT_OURS.into()))?;
    let mut connections = p.connections;
    for c in connections.iter_mut() {
        if c.name.trim().is_empty() {
            c.name = "Connessione senza nome".into();
        }
        c.sample = false;
        if !p.with_passwords {
            c.password.clear();
            c.save_password = false;
        }
    }
    Ok(Bundle { folders: p.folders, connections, with_passwords: p.with_passwords, snippets: p.snippets })
}

/// What to do with a connection that already exists (same name and same server).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Conflict {
    Skip,
    Replace,
    Rename,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub conn: ConnectionConfig,
    pub selected: bool,
    /// the connection already there with the same name and server
    pub existing: Option<u64>,
    pub action: Conflict,
}

/// "Same server": the file for SQLite / CSV, the address (without password) in URL mode,
/// otherwise kind, host and port; through an SSH tunnel also the SSH server ("localhost" behind
/// two different SSH servers are two servers).
pub fn server_key(c: &ConnectionConfig) -> String {
    if c.kind.is_file() {
        return format!("file|{}", c.file_path.trim().to_lowercase());
    }
    let via = if c.uses_tunnel() { format!("|ssh|{}:{}", c.ssh.host.trim().to_lowercase(), c.ssh.port()) } else { String::new() };
    if c.use_url {
        return format!("url|{}{via}", split_url_password(&c.url).0.trim().to_lowercase());
    }
    format!("{:?}|{}|{}{via}", c.kind, c.host.trim().to_lowercase(), c.port)
}

/// One row per connection in the file, all selected; existing ones are skipped by default.
pub fn plan(store: &Store, b: &Bundle) -> Vec<Row> {
    b.connections
        .iter()
        .map(|c| {
            let existing = store
                .connections
                .iter()
                .find(|x| x.name.trim().eq_ignore_ascii_case(c.name.trim()) && server_key(x) == server_key(c))
                .map(|x| x.id);
            Row { conn: c.clone(), selected: true, existing, action: if existing.is_some() { Conflict::Skip } else { Conflict::Rename } }
        })
        .collect()
}

#[derive(Debug, Default, PartialEq)]
pub struct Summary {
    pub added: usize,
    pub replaced: usize,
    pub skipped: usize,
}

/// The file's folder `fid` in the store: an existing folder with the same name in the same place,
/// or a new one (its parents first).
fn map_folder(store: &mut Store, b: &Bundle, fid: u64, done: &mut HashMap<u64, Option<u64>>, depth: usize) -> Option<u64> {
    if let Some(m) = done.get(&fid) {
        return *m;
    }
    let f = b.folders.iter().find(|f| f.id == fid)?;
    let parent = match f.parent {
        Some(pid) if depth < 64 && pid != fid => map_folder(store, b, pid, done, depth + 1),
        _ => None,
    };
    let name = if f.name.trim().is_empty() { "Cartella importata".to_string() } else { f.name.trim().to_string() };
    let found = store.folders.iter().find(|x| x.parent == parent && x.name.eq_ignore_ascii_case(&name)).map(|x| x.id);
    let id = found.unwrap_or_else(|| store.new_folder(&name, parent));
    done.insert(fid, Some(id));
    Some(id)
}

fn free_name(store: &Store, name: &str) -> String {
    let taken = |n: &str| store.connections.iter().any(|c| c.name.eq_ignore_ascii_case(n));
    let mut candidate = format!("{name} (importata)");
    let mut i = 2;
    while taken(&candidate) {
        candidate = format!("{name} (importata {i})");
        i += 1;
    }
    candidate
}

/// Adds the selected rows to the store (new ids, folders recreated by name). `put_password` is
/// called for each connection that arrives with its password (to put it in the password store).
/// Returns what happened and the ids of the connections added or replaced.
pub fn apply(store: &mut Store, b: &Bundle, rows: &[Row], mut put_password: impl FnMut(&ConnectionConfig)) -> (Summary, Vec<u64>) {
    let mut s = Summary::default();
    let mut ids = Vec::new();
    let mut folders: HashMap<u64, Option<u64>> = HashMap::new();
    for r in rows {
        if !r.selected || (r.existing.is_some() && r.action == Conflict::Skip) {
            s.skipped += 1;
            continue;
        }
        let mut c = r.conn.clone();
        c.folder = c.folder.and_then(|f| map_folder(store, b, f, &mut folders, 0));
        if !b.with_passwords || c.password.is_empty() {
            c.password.clear();
            // asked at the first connection, unless it doesn't log in at all
            c.save_password = !c.has_login();
        }
        match (r.existing, r.action) {
            (Some(old), Conflict::Replace) => {
                c.id = old;
                if let Some(x) = store.connections.iter_mut().find(|x| x.id == old) {
                    *x = c.clone();
                }
                s.replaced += 1;
            }
            _ => {
                if r.existing.is_some() {
                    c.name = free_name(store, &c.name);
                }
                c.id = store.next_id.max(1);
                store.next_id = c.id + 1;
                store.connections.push(c.clone());
                s.added += 1;
            }
        }
        if !c.password.is_empty() {
            put_password(&c);
        }
        ids.push(c.id);
    }
    (s, ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::DriverKind;

    fn sample() -> (Vec<Folder>, Vec<ConnectionConfig>) {
        let folders = vec![Folder { id: 50, name: "Produzione".into(), parent: None, open: true }, Folder { id: 51, name: "Europa".into(), parent: Some(50), open: false }];
        let conns = vec![
            ConnectionConfig { id: 7, name: "Ordini".into(), kind: DriverKind::Postgres, host: "db1".into(), port: 5432, user: "app".into(), password: "Segreta1".into(), folder: Some(51), ..Default::default() },
            ConnectionConfig { id: 8, name: "Catalogo".into(), kind: DriverKind::MongoDb, use_url: true, url: "mongodb://u:InUrl@h/".into(), ..Default::default() },
            ConnectionConfig { id: 9, name: "Locale".into(), kind: DriverKind::Sqlite, file_path: "C:/dati/a.sqlite".into(), ..Default::default() },
        ];
        (folders, conns)
    }

    #[test]
    fn without_passwords_nothing_secret_leaves() {
        let (f, c) = sample();
        let text = export(&f, &c, &[], None, 1000).unwrap();
        assert!(!text.contains("Segreta1") && !text.contains("InUrl"), "{text}");
        let b = read(&text, None).unwrap();
        assert!(!b.with_passwords);
        assert_eq!(b.connections.len(), 3);
        assert_eq!(b.connections[1].url, "mongodb://u@h/");
        assert!(b.connections.iter().all(|c| c.password.is_empty()));
    }

    /// PostgreSQL addresses carry passwords also as ?password=… and in key=value strings, and the
    /// key's passphrase as sslpassword: none of them leaves without "Includi le password".
    #[test]
    fn without_passwords_no_password_in_addresses_either() {
        let url = |id, u: &str| ConnectionConfig { id, name: format!("c{id}"), kind: DriverKind::Postgres, use_url: true, url: u.into(), ..Default::default() };
        let conns = vec![
            url(1, "postgresql://app@db.example.test/x?password=Uno-1&sslmode=require&sslpassword=Chiave-1"), // controllo-pubblico:ok
            url(2, "host=db.example.test user=app password='Due 2' sslpassword=Chiave-2 dbname=x"), // controllo-pubblico:ok
            url(3, "postgresql://db.example.test/x?user=app&PassWord=Tre-3#frammento"), // controllo-pubblico:ok
            url(4, "Server=db.example.test;User Id=sa;Password=Quattro-4;Encrypt=true"), // controllo-pubblico:ok
        ];
        let text = export(&[], &conns, &[], None, 1000).unwrap();
        for s in ["Uno-1", "Due 2", "Tre-3", "Quattro-4", "Chiave-1", "Chiave-2"] {
            assert!(!text.contains(s), "{s} in {text}");
        }
        let b = read(&text, None).unwrap();
        assert_eq!(b.connections[0].url, "postgresql://app@db.example.test/x?sslmode=require");
        assert_eq!(b.connections[1].url, "host=db.example.test user=app dbname=x");
        assert_eq!(b.connections[2].url, "postgresql://db.example.test/x?user=app#frammento");
        // with the passwords (an encrypted file) the password travels apart, the address keeps
        // the rest
        let text = export(&[], &conns, &[], Some("pw-del-file"), 1000).unwrap();
        let b = read(&text, Some("pw-del-file")).unwrap();
        assert_eq!(b.connections[1].password, "Due 2");
        assert_eq!(b.connections[1].url, "host=db.example.test user=app sslpassword=Chiave-2 dbname=x"); // controllo-pubblico:ok
    }

    #[test]
    fn with_passwords_the_file_needs_its_password() {
        let (f, c) = sample();
        let text = export(&f, &c, &[], Some("password-del-file"), 1000).unwrap();
        assert!(!text.contains("Segreta1") && !text.contains("Ordini") && !text.contains("Produzione"), "everything is encrypted");
        assert_eq!(read(&text, None).unwrap_err(), ReadError::NeedsPassword);
        assert_eq!(read(&text, Some("sbagliata")).unwrap_err(), ReadError::WrongPassword);
        let b = read(&text, Some("password-del-file")).unwrap();
        assert!(b.with_passwords);
        assert_eq!(b.connections[0].password, "Segreta1");
        assert_eq!(b.connections[1].password, "InUrl", "the address password travels in the encrypted part");
        // a changed byte: refused, not misread
        let mut s: serde_json::Value = serde_json::from_str(&text).unwrap();
        let mut data = crypt::unb64(s["data"].as_str().unwrap()).unwrap();
        data[20] ^= 1;
        s["data"] = crypt::b64(&data).into();
        assert_eq!(read(&s.to_string(), Some("password-del-file")).unwrap_err(), ReadError::WrongPassword);
    }

    #[test]
    fn ssh_tunnel_travels_without_its_secret() {
        let (f, mut c) = sample();
        c[0].ssh = crate::model::SshTunnel {
            enabled: true,
            host: "bastion.example".into(),
            port: 2222,
            user: "ops".into(),
            auth: crate::model::SshAuth::Key,
            key_path: "C:/chiavi/id_ed25519".into(),
            host_key: Some("SHA256:lMtNsaCFv29lgVcES5yuo9xP9nN1x7bUkY0Q1E9Pubc".into()),
            host_key_type: "ssh-ed25519".into(),
            secret: "Passphrase-SSH-9".into(),
            ..Default::default()
        };
        // plain file
        let text = export(&f, &c, &[], None, 1000).unwrap();
        assert!(!text.contains("Passphrase-SSH-9"), "{text}");
        let b = read(&text, None).unwrap();
        let t = &b.connections[0].ssh;
        assert!(t.enabled && t.secret.is_empty());
        assert_eq!((t.host.as_str(), t.port, t.user.as_str(), t.auth, t.key_path.as_str()), ("bastion.example", 2222, "ops", crate::model::SshAuth::Key, "C:/chiavi/id_ed25519"));
        assert_eq!(t.host_key.as_deref(), Some("SHA256:lMtNsaCFv29lgVcES5yuo9xP9nN1x7bUkY0Q1E9Pubc"), "the accepted server key travels (it isn't a secret)");
        // password-protected file: the database password travels, the SSH secret doesn't
        let text = export(&f, &c, &[], Some("password-del-file"), 1000).unwrap();
        let s: serde_json::Value = serde_json::from_str(&text).unwrap();
        let salt = crypt::unb64(s["salt"].as_str().unwrap()).unwrap();
        let key = crypt::derive("password-del-file", &salt, 1000);
        let inside = String::from_utf8(crypt::open(&key, &crypt::unb64(s["data"].as_str().unwrap()).unwrap()).unwrap()).unwrap();
        assert!(inside.contains("Segreta1") && inside.contains("bastion.example"));
        assert!(!inside.contains("Passphrase-SSH-9"), "never the SSH secret, not even encrypted");
        assert!(read(&text, Some("password-del-file")).unwrap().connections[0].ssh.secret.is_empty());
    }

    #[test]
    fn other_files_give_a_message_not_a_crash() {
        for bad in ["", "ciao", "{", "[1,2,3]", r#"{"a":1}"#, r#"{"format":"dbnova-connessioni","version":1,"connections":"x"}"#, "\u{0}\u{1}\u{2}"] {
            assert!(matches!(read(bad, None), Err(ReadError::Invalid(_))), "{bad:?}");
        }
        assert!(read(r#"{"format":"dbnova-connessioni","version":9,"app":"9.0.0"}"#, None).unwrap_err().to_string().contains("più nuova"));
        let sealed_garbage = r#"{"format":"dbnova-connessioni","version":1,"encrypted":true,"kdf":"pbkdf2-sha256","rounds":1000,"salt":"!!","data":"??"}"#;
        assert!(matches!(read(sealed_garbage, Some("x")), Err(ReadError::Invalid(_))));
    }

    #[test]
    fn import_asks_about_duplicates_and_rebuilds_folders() {
        let (f, c) = sample();
        let b = read(&export(&f, &c, &[], Some("pw-file-123"), 1000).unwrap(), Some("pw-file-123")).unwrap();
        let mut store = Store { next_id: 100, ..Default::default() };
        // already there: same name and server as "Ordini"
        store.connections.push(ConnectionConfig { id: 1, name: "ordini".into(), kind: DriverKind::Postgres, host: "DB1".into(), port: 5432, ..Default::default() });
        let mut rows = plan(&store, &b);
        assert_eq!(rows[0].existing, Some(1));
        assert_eq!(rows[0].action, Conflict::Skip);
        assert_eq!(rows[1].existing, None);
        rows[0].action = Conflict::Rename;
        rows[2].selected = false;
        let mut stored = Vec::new();
        let (s, ids) = apply(&mut store, &b, &rows, |c| stored.push((c.id, c.password.clone())));
        assert_eq!(s, Summary { added: 2, replaced: 0, skipped: 1 });
        assert_eq!(ids.len(), 2);
        let renamed = store.connections.iter().find(|x| x.name == "Ordini (importata)").expect("renamed copy");
        assert_eq!(store.folder_path(renamed.folder.unwrap()), "Produzione / Europa");
        assert!(stored.iter().any(|(_, pw)| pw == "Segreta1"));
        // replacing keeps the old id; importing again reuses the same folders
        let mut rows = plan(&store, &b);
        rows[0].action = Conflict::Replace;
        let before = store.folders.len();
        let (s, _) = apply(&mut store, &b, &rows[..1], |_| {});
        assert_eq!(s.replaced, 1);
        assert_eq!(store.folders.len(), before);
        assert_eq!(store.connections.iter().find(|x| x.id == 1).unwrap().host, "db1");
    }

    /// A file written by 0.5.x (no environment, colour or time limit) opens as before.
    #[test]
    fn files_from_older_versions_still_open() {
        let old = r#"{
          "format": "dbnova-connessioni", "version": 1, "app": "0.5.1", "with_passwords": false,
          "folders": [{"id": 3, "name": "Clienti", "parent": null, "open": true}],
          "connections": [{"id": 5, "name": "Ordini", "driver_id": "postgres", "kind": "Postgres", "host": "db1", "port": 5432,
                           "user": "app", "read_only": true, "folder": 3}]
        }"#;
        let b = read(old, None).unwrap();
        let c = &b.connections[0];
        assert_eq!((c.name.as_str(), c.host.as_str(), c.port, c.user.as_str()), ("Ordini", "db1", 5432, "app"));
        assert!(c.read_only);
        assert_eq!(c.folder, Some(3));
        assert_eq!(c.environment, "");
        assert_eq!(c.color, None);
        assert_eq!(c.environment_name(), None);
    }

    /// Environment, colour and read-only travel in the file.
    #[test]
    fn new_settings_travel_in_the_file() {
        let (f, mut c) = sample();
        c[0].environment = "prod".into();
        c[0].read_only = true;
        c[1].color = Some([10, 20, 30]);
        c[0].query_timeout_secs = Some(30);
        let b = read(&export(&f, &c, &[], None, 1000).unwrap(), None).unwrap();
        assert_eq!(b.connections[0].query_timeout_secs, Some(30));
        assert_eq!(b.connections[1].query_timeout_secs, None, "no limit of its own: the general one");
        assert_eq!(b.connections[0].environment, "prod");
        assert!(b.connections[0].is_production() && b.connections[0].read_only);
        assert_eq!(b.connections[1].color, Some([10, 20, 30]));
        assert_eq!(b.connections[1].env_rgb(), Some([10, 20, 30]));
        assert_eq!(b.connections[2].env_rgb(), None);
        // a personalised environment's label travels too; files without it read as "CUSTOM"
        assert_eq!(b.connections[1].env_badge(), Some(("CUSTOM".to_string(), [10, 20, 30])));
        c[1].env_label = "Demo".into();
        let b = read(&export(&f, &c, &[], None, 1000).unwrap(), None).unwrap();
        assert_eq!(b.connections[1].env_label, "Demo");
        assert_eq!(b.connections[1].env_badge(), Some(("DEMO".to_string(), [10, 20, 30])));
        assert_eq!(b.connections[0].env_badge(), Some(("PROD".to_string(), [220, 38, 38])));
        assert_eq!(b.connections[2].env_badge(), None);
    }

    /// The labels of every environment, and the text cut at 8 characters.
    #[test]
    fn snippets_travel_in_their_own_section() {
        let (f, c) = sample();
        // no snippets: no section (the file is the same as before 0.8.0)
        let text = export(&f, &c, &[], None, 1000).unwrap();
        assert!(!text.contains("snippets"));
        assert!(read(&text, None).unwrap().snippets.is_empty());
        let mine = Snippet { id: 9, name: "Ordini".into(), abbrev: "ord".into(), text: "SELECT * FROM ordini".into(), scope: "sql".into(), ..Default::default() };
        let text = export(&f, &[], std::slice::from_ref(&mine), None, 1000).unwrap();
        let b = read(&text, None).unwrap();
        assert_eq!(b.snippets, vec![mine.clone()]);
        assert!(b.connections.is_empty());
        // also inside an encrypted file
        let text = export(&f, &c, std::slice::from_ref(&mine), Some("parola-lunga"), 1000).unwrap();
        assert!(!text.contains("ordini"));
        assert_eq!(read(&text, Some("parola-lunga")).unwrap().snippets, vec![mine]);
    }

    #[test]
    fn environment_labels() {
        let mut c = ConnectionConfig::default();
        assert_eq!(c.env_badge(), None);
        for (env, text) in [("prod", "PROD"), ("staging", "STAGING"), ("dev", "TEST")] {
            c.environment = env.into();
            assert_eq!(c.env_badge().map(|b| b.0), Some(text.to_string()));
        }
        c.environment = String::new();
        c.color = Some([1, 2, 3]);
        c.env_label = "  collaudo esterno ".into();
        assert_eq!(c.env_badge(), Some(("COLLAUDO".to_string(), [1, 2, 3])));
    }

    /// Settings files from before 0.6.0 keep the protections on.
    #[test]
    fn old_settings_keep_confirmations_on() {
        let s: Store = serde_json::from_str(r#"{"connections": [], "dark": true, "max_rows": 200}"#).unwrap();
        assert!(s.confirm_risky);
        assert!(s.restore_tabs);
        // files from before 0.8.4 keep looking for updates at start, like new installations
        assert!(s.check_updates);
        assert!(Store::default().check_updates);
        let off: Store = serde_json::from_str(r#"{"check_updates": false}"#).unwrap();
        assert!(!off.check_updates);
        assert!(serde_json::to_string(&off).unwrap().contains(r#""check_updates":false"#));
        assert_eq!(s.query_timeout_secs, 0);
        assert!(s.dark);
        assert!(Store::default().confirm_risky);
        // the theme: whoever had chosen light or dark keeps it; new installations follow the system
        let mut s = s;
        s.fix_theme();
        assert_eq!(s.theme, "scuro");
        let mut light: Store = serde_json::from_str(r#"{"dark": false}"#).unwrap();
        light.fix_theme();
        assert_eq!(light.theme, "chiaro");
        let mut auto: Store = serde_json::from_str(r#"{"dark": true, "theme": "auto"}"#).unwrap();
        auto.fix_theme();
        assert_eq!(auto.theme, "auto");
        assert_eq!(Store::default().theme, "auto");
    }

    /// "Pannello valore": closed in new installations and in settings files without the field
    /// (older versions); once opened it is saved and read back open.
    #[test]
    fn value_panel_starts_closed_and_is_remembered() {
        assert!(!Store::default().show_value_panel);
        let old: Store = serde_json::from_str(r#"{"connections": [], "dark": true, "max_rows": 200}"#).unwrap();
        assert!(!old.show_value_panel);
        let open = Store { show_value_panel: true, ..Store::default() };
        let back: Store = serde_json::from_str(&serde_json::to_string(&open).unwrap()).unwrap();
        assert!(back.show_value_panel);
    }

    #[test]
    fn imported_without_password_asks_at_first_connection() {
        let (f, c) = sample();
        let b = read(&export(&f, &c, &[], None, 1000).unwrap(), None).unwrap();
        let mut store = Store { next_id: 1, ..Default::default() };
        let rows = plan(&store, &b);
        apply(&mut store, &b, &rows, |_| panic!("no passwords to store"));
        let pg = store.connections.iter().find(|x| x.name == "Ordini").unwrap();
        assert!(pg.needs_password_prompt());
        let lite = store.connections.iter().find(|x| x.name == "Locale").unwrap();
        assert!(!lite.needs_password_prompt(), "a file database has no password");
    }
}
