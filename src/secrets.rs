//! Connection passwords, kept out of connections.json:
//! - Windows: Credential Manager; macOS: Keychain (the `keyring` crate, no system packages);
//! - other systems (Linux): `passwords.vault` in the app folder, encrypted (ChaCha20-Poly1305)
//!   with a random key kept in `passwords.key`. Both files are readable only by the user (0600).
//!   The key can be protected by a master password, asked once per session.
//!
//! Passwords are never written to the log or put in error messages.

use crate::crypt;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, PartialEq)]
pub enum SecretError {
    /// the password file is protected by a master password not given yet
    Locked,
    Failed(String),
}

impl std::fmt::Display for SecretError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SecretError::Locked => f.write_str(t!("le password sono protette dalla password principale")),
            SecretError::Failed(e) => write!(f, "{e}"),
        }
    }
}

/// Where the passwords are, in words.
/// (in Italian, for the log; where it's shown it goes through `i18n::tr`)
pub fn backend_label() -> &'static str {
    if cfg!(target_os = "windows") {
        tn!("Gestione credenziali di Windows")
    } else if cfg!(target_os = "macos") {
        tn!("Portachiavi di macOS")
    } else {
        tn!("file cifrato nella cartella dell'app")
    }
}

/// True where the encrypted file is used (and the master password option applies).
pub fn uses_file() -> bool {
    !cfg!(any(target_os = "windows", target_os = "macos"))
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod native {
    use super::SecretError;
    const SERVICE: &str = "Dbnova";

    fn entry(name: &str) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(SERVICE, name).map_err(|e| SecretError::Failed(e.to_string()))
    }
    pub fn get(name: &str) -> Result<Option<String>, SecretError> {
        match entry(name)?.get_password() {
            Ok(p) => Ok(Some(p)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(SecretError::Failed(e.to_string())),
        }
    }
    pub fn set(name: &str, password: &str) -> Result<(), SecretError> {
        entry(name)?.set_password(password).map_err(|e| SecretError::Failed(e.to_string()))
    }
    pub fn delete(name: &str) -> Result<(), SecretError> {
        match entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(SecretError::Failed(e.to_string())),
        }
    }
}

/// A connection's database password: "connessione-<id>" in the system's store, "<id>" in the file.
fn db_slot(id: u64) -> (String, String) {
    (format!("connessione-{id}"), id.to_string())
}

/// A connection's SSH password or key passphrase: "connessione-<id>-ssh", "<id>-ssh".
fn ssh_slot(id: u64) -> (String, String) {
    (format!("connessione-{id}-ssh"), format!("{id}-ssh"))
}

#[allow(unused_variables)] // one of the two names, depending on the system
fn get_slot((native_name, file_key): (String, String)) -> Result<Option<String>, SecretError> {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    return native::get(&native_name);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    return file_store().get_key(&file_key);
}

#[allow(unused_variables)] // one of the two names, depending on the system
fn set_slot((native_name, file_key): (String, String), password: &str) -> Result<(), SecretError> {
    // screenshot and demo runs leave the system's password store as it is
    if crate::model::look_only() {
        return Ok(());
    }
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    return native::set(&native_name, password);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    return file_store().set_key(&file_key, password);
}

#[allow(unused_variables)] // one of the two names, depending on the system
fn delete_slot((native_name, file_key): (String, String)) -> Result<(), SecretError> {
    if crate::model::look_only() {
        return Ok(());
    }
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    return native::delete(&native_name);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    return file_store().delete_key(&file_key);
}

pub fn get(id: u64) -> Result<Option<String>, SecretError> {
    get_slot(db_slot(id))
}

pub fn set(id: u64, password: &str) -> Result<(), SecretError> {
    set_slot(db_slot(id), password)
}

pub fn delete(id: u64) -> Result<(), SecretError> {
    delete_slot(db_slot(id))
}

/// The SSH tunnel's password or passphrase of a connection.
pub fn get_ssh(id: u64) -> Result<Option<String>, SecretError> {
    get_slot(ssh_slot(id))
}

pub fn set_ssh(id: u64, secret: &str) -> Result<(), SecretError> {
    set_slot(ssh_slot(id), secret)
}

pub fn delete_ssh(id: u64) -> Result<(), SecretError> {
    delete_slot(ssh_slot(id))
}

/// The encrypted password file of this installation (used on Linux).
#[cfg_attr(any(target_os = "windows", target_os = "macos"), allow(dead_code))]
pub fn file_store() -> &'static FileStore {
    static STORE: OnceLock<FileStore> = OnceLock::new();
    STORE.get_or_init(|| FileStore::new(crate::model::app_dir(), crypt::PBKDF2_ROUNDS))
}

// ------------------------------------------------------------------------------- the file store

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct KeyFile {
    version: u32,
    /// "plain": the key itself; "password": the key encrypted with the master password
    mode: String,
    key: String,
    salt: String,
    rounds: u32,
    wrapped: String,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct DataFile {
    version: u32,
    data: String,
}

#[cfg_attr(any(target_os = "windows", target_os = "macos"), allow(dead_code))]
pub struct FileStore {
    dir: PathBuf,
    rounds: u32,
    /// the key, once read (or unlocked with the master password) in this session
    key: Mutex<Option<[u8; crypt::KEY_LEN]>>,
}

#[cfg_attr(any(target_os = "windows", target_os = "macos"), allow(dead_code))]
impl FileStore {
    pub fn new(dir: PathBuf, rounds: u32) -> FileStore {
        FileStore { dir, rounds, key: Mutex::new(None) }
    }
    fn key_path(&self) -> PathBuf {
        self.dir.join("passwords.key")
    }
    fn data_path(&self) -> PathBuf {
        self.dir.join("passwords.vault")
    }
    fn read_key_file(&self) -> Result<Option<KeyFile>, SecretError> {
        match std::fs::read_to_string(self.key_path()) {
            Ok(t) => serde_json::from_str(&t).map(Some).map_err(|_| SecretError::Failed(tf!("{file} non valido", file = "passwords.key"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(SecretError::Failed(format!("passwords.key: {e}"))),
        }
    }
    fn write_key_file(&self, k: &KeyFile) -> Result<(), SecretError> {
        let text = serde_json::to_string_pretty(k).map_err(|e| SecretError::Failed(e.to_string()))?;
        write_private(&self.key_path(), text.as_bytes()).map_err(|e| SecretError::Failed(format!("passwords.key: {e}")))
    }

    /// The key: from this session, from the key file, or a new random one on first use.
    fn key(&self) -> Result<[u8; crypt::KEY_LEN], SecretError> {
        if let Some(k) = *self.key.lock().unwrap_or_else(|e| e.into_inner()) {
            return Ok(k);
        }
        let key = match self.read_key_file()? {
            None => {
                let k: [u8; crypt::KEY_LEN] = crypt::random().map_err(SecretError::Failed)?;
                self.write_key_file(&KeyFile { version: 1, mode: "plain".into(), key: crypt::b64(&k), ..Default::default() })?;
                k
            }
            Some(f) if f.mode == "password" => return Err(SecretError::Locked),
            Some(f) => to_key(&crypt::unb64(&f.key).map_err(SecretError::Failed)?)?,
        };
        *self.key.lock().unwrap_or_else(|e| e.into_inner()) = Some(key);
        Ok(key)
    }

    pub fn has_master(&self) -> bool {
        matches!(self.read_key_file(), Ok(Some(f)) if f.mode == "password")
    }
    pub fn is_locked(&self) -> bool {
        self.key.lock().unwrap_or_else(|e| e.into_inner()).is_none() && self.has_master()
    }

    /// Opens the file for this session with the master password.
    pub fn unlock(&self, master: &str) -> Result<(), SecretError> {
        let Some(f) = self.read_key_file()? else { return self.key().map(|_| ()) };
        if f.mode != "password" {
            return self.key().map(|_| ());
        }
        let salt = crypt::unb64(&f.salt).map_err(SecretError::Failed)?;
        let kek = crypt::derive(master, &salt, f.rounds.max(1));
        let wrapped = crypt::unb64(&f.wrapped).map_err(SecretError::Failed)?;
        let key = crypt::open(&kek, &wrapped).map_err(|_| SecretError::Failed(t!("Password principale errata").into()))?;
        *self.key.lock().unwrap_or_else(|e| e.into_inner()) = Some(to_key(&key)?);
        Ok(())
    }

    /// Sets, changes (`Some`) or removes (`None`) the master password. The file must be open.
    pub fn set_master(&self, master: Option<&str>) -> Result<(), SecretError> {
        let key = self.key()?;
        let file = match master {
            None => KeyFile { version: 1, mode: "plain".into(), key: crypt::b64(&key), ..Default::default() },
            Some(m) => {
                let salt: [u8; 16] = crypt::random().map_err(SecretError::Failed)?;
                let kek = crypt::derive(m, &salt, self.rounds);
                let wrapped = crypt::seal(&kek, &key).map_err(SecretError::Failed)?;
                KeyFile { version: 1, mode: "password".into(), salt: crypt::b64(&salt), rounds: self.rounds, wrapped: crypt::b64(&wrapped), ..Default::default() }
            }
        };
        self.write_key_file(&file)
    }

    fn read_map(&self, key: &[u8; crypt::KEY_LEN]) -> Result<HashMap<String, String>, SecretError> {
        let text = match std::fs::read_to_string(self.data_path()) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
            Err(e) => return Err(SecretError::Failed(format!("passwords.vault: {e}"))),
        };
        let file: DataFile = serde_json::from_str(&text).map_err(|_| SecretError::Failed(tf!("{file} non valido", file = "passwords.vault")))?;
        let sealed = crypt::unb64(&file.data).map_err(SecretError::Failed)?;
        let plain = crypt::open(key, &sealed).map_err(|_| SecretError::Failed(t!("passwords.vault non si apre con la chiave di questa installazione").into()))?;
        serde_json::from_slice(&plain).map_err(|_| SecretError::Failed(tf!("{file} non valido", file = "passwords.vault")))
    }
    fn write_map(&self, key: &[u8; crypt::KEY_LEN], map: &HashMap<String, String>) -> Result<(), SecretError> {
        let plain = serde_json::to_vec(map).map_err(|e| SecretError::Failed(e.to_string()))?;
        let sealed = crypt::seal(key, &plain).map_err(SecretError::Failed)?;
        let text = serde_json::to_string(&DataFile { version: 1, data: crypt::b64(&sealed) }).map_err(|e| SecretError::Failed(e.to_string()))?;
        write_private(&self.data_path(), text.as_bytes()).map_err(|e| SecretError::Failed(format!("passwords.vault: {e}")))
    }

    pub fn get(&self, id: u64) -> Result<Option<String>, SecretError> {
        self.get_key(&id.to_string())
    }
    pub fn set(&self, id: u64, password: &str) -> Result<(), SecretError> {
        self.set_key(&id.to_string(), password)
    }
    pub fn delete(&self, id: u64) -> Result<(), SecretError> {
        self.delete_key(&id.to_string())
    }
    pub fn get_key(&self, k: &str) -> Result<Option<String>, SecretError> {
        let key = self.key()?;
        Ok(self.read_map(&key)?.get(k).cloned())
    }
    pub fn set_key(&self, k: &str, password: &str) -> Result<(), SecretError> {
        let key = self.key()?;
        let mut map = self.read_map(&key)?;
        map.insert(k.to_string(), password.to_string());
        self.write_map(&key, &map)
    }
    pub fn delete_key(&self, k: &str) -> Result<(), SecretError> {
        let key = self.key()?;
        let mut map = self.read_map(&key)?;
        if map.remove(k).is_some() {
            self.write_map(&key, &map)?;
        }
        Ok(())
    }
}

#[cfg_attr(any(target_os = "windows", target_os = "macos"), allow(dead_code))]
fn to_key(bytes: &[u8]) -> Result<[u8; crypt::KEY_LEN], SecretError> {
    bytes.try_into().map_err(|_| SecretError::Failed(t!("chiave non valida").into()))
}

/// Writes a file only the user can read (0600 on macOS/Linux), replacing it in one step: first
/// "<name>.tmp", then renamed over the old one (a crash mid-write can't leave half a file).
/// Used for the password files and for the app's own files (connections.json, session.json,
/// snippets.json). Screenshot and demo runs write nothing (`model::look_only`).
pub(crate) fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if crate::model::look_only() {
        return Ok(());
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut tmp_name = path.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(tag: &str) -> FileStore {
        let dir = std::env::temp_dir().join(format!("dbnova-secrets-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        FileStore::new(dir, 1000)
    }

    #[test]
    fn file_store_keeps_passwords_encrypted() {
        let s = temp_store("plain");
        assert_eq!(s.get(1).unwrap(), None);
        s.set(1, "pa$$word-di-prova").unwrap();
        s.set(2, "altra").unwrap();
        assert_eq!(s.get(1).unwrap().as_deref(), Some("pa$$word-di-prova"));
        // nothing readable on disk
        let disk = std::fs::read_to_string(s.data_path()).unwrap();
        assert!(!disk.contains("pa$$word") && !disk.contains("altra"), "{disk}");
        // a new session (same installation) reads them back
        let again = FileStore::new(s.dir.clone(), 1000);
        assert_eq!(again.get(2).unwrap().as_deref(), Some("altra"));
        again.delete(2).unwrap();
        assert_eq!(again.get(2).unwrap(), None);
        // another installation's key can't open it
        let other = temp_store("other");
        std::fs::create_dir_all(&other.dir).unwrap();
        std::fs::copy(s.data_path(), other.data_path()).unwrap();
        assert!(matches!(other.get(1), Err(SecretError::Failed(_))));
        let _ = std::fs::remove_dir_all(&s.dir);
        let _ = std::fs::remove_dir_all(&other.dir);
    }

    #[test]
    fn master_password_locks_the_file() {
        let s = temp_store("master");
        s.set(7, "segreta").unwrap();
        s.set_master(Some("principale")).unwrap();
        let kf: KeyFile = serde_json::from_str(&std::fs::read_to_string(s.key_path()).unwrap()).unwrap();
        assert!(kf.mode == "password" && kf.key.is_empty() && !kf.wrapped.is_empty(), "the key is only stored encrypted");
        // next session: locked until the master password is given
        let next = FileStore::new(s.dir.clone(), 1000);
        assert!(next.is_locked());
        assert_eq!(next.get(7), Err(SecretError::Locked));
        assert!(next.unlock("sbagliata").is_err());
        next.unlock("principale").unwrap();
        assert_eq!(next.get(7).unwrap().as_deref(), Some("segreta"));
        // removing it goes back to the plain key
        next.set_master(None).unwrap();
        let free = FileStore::new(s.dir.clone(), 1000);
        assert!(!free.is_locked());
        assert_eq!(free.get(7).unwrap().as_deref(), Some("segreta"));
        let _ = std::fs::remove_dir_all(&s.dir);
    }

    /// The real store of this system (Windows: Credential Manager), with a test-only id.
    #[test]
    #[ignore]
    fn system_store_round_trip() {
        let id = 9_000_000_000_000 + std::process::id() as u64;
        set(id, "prova-dbnova").unwrap();
        assert_eq!(get(id).unwrap().as_deref(), Some("prova-dbnova"));
        delete(id).unwrap();
        assert_eq!(get(id).unwrap(), None);
    }
}
