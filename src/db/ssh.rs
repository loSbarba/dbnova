//! "Tunnel SSH": the database is reached through an SSH server, like `ssh -L`.
//!
//! The tunnel logs in to the SSH server (password, private key or SSH agent), then listens on
//! 127.0.0.1 on a free port: every connection opened there becomes a `direct-tcpip` channel to
//! the database's host and port, as the SSH server sees them. The driver connects to that local
//! port and keeps the database's real name for TLS (see `ConnectionConfig::via`).
//!
//! The server's key is checked before anything is sent (not even the user name): against the
//! fingerprint accepted in the connection, otherwise against the person's known_hosts (read
//! only, never written). An unknown key is asked to the person; a key different from the known
//! one stops the connection.
//!
//! MongoDB starts TLS at once, so through the tunnel TLS is done here (with the server's real
//! name) and the driver talks in clear to 127.0.0.1.

use super::{Canceller, Changes, DbResult, DdlFail, DocOp, NodeInfo, ResultSet, Seg, Session, Stats, TableMeta};
use crate::model::{ConnectionConfig, DriverKind, SshAuth, SshTunnel};
use russh::client;
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKey};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A keepalive every 15 s; after 3 without answer the tunnel is closed (the connection then
/// counts as dropped and is opened again).
pub const KEEPALIVE: Duration = Duration::from_secs(15);
pub const KEEPALIVE_MAX: usize = 3;

/// The SSH server's key, for the confirmation window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostKeyInfo {
    /// "host:22"
    pub host: String,
    /// "ssh-ed25519"
    pub key_type: String,
    /// "SHA256:…", as OpenSSH writes it
    pub fingerprint: String,
    /// None: never seen (the person decides). Some: different from the key known there.
    pub changed: Option<String>,
}

/// Why the tunnel couldn't be opened.
#[derive(Debug, Clone, PartialEq)]
pub enum SshError {
    /// no answer from the SSH server's address
    Unreachable(String),
    /// something answered, but the SSH negotiation failed
    Handshake(String),
    /// the server's key is unknown or changed: nothing was sent
    HostKey(HostKeyInfo),
    /// the server refused the login (the text says why)
    Auth(String),
    /// the private key file can't be used (the text says why, in plain words)
    Key(String),
    /// the tunnel's own setup (no local port…)
    Setup(String),
}

impl SshError {
    /// The message for the person, with the technical text as details.
    pub fn text(&self, t: &SshTunnel) -> String {
        let at = format!("{}:{}", t.host.trim(), t.port());
        let (message, raw) = match self {
            SshError::Unreachable(raw) => (
                tf!("Server SSH non raggiungibile su {indirizzo}: controlla indirizzo e porta, e che firewall o VPN non blocchino il collegamento.", indirizzo = at),
                raw.clone(),
            ),
            SshError::Handshake(raw) => {
                (tf!("Il collegamento SSH con {indirizzo} non è riuscito: forse a quella porta non risponde un server SSH.", indirizzo = at), raw.clone())
            }
            SshError::HostKey(i) => match &i.changed {
                Some(why) => (
                    tf!(
                        "Attenzione: la chiave del server SSH {indirizzo} è cambiata ({tipo}: {impronta}). Connessione bloccata, non è stato inviato niente: \
                         qualcuno potrebbe fingersi il server. Se il cambio è previsto, verifica la nuova impronta con chi gestisce il server.",
                        indirizzo = at,
                        tipo = i.key_type,
                        impronta = i.fingerprint,
                    ),
                    why.clone(),
                ),
                None => (
                    tf!(
                        "Chiave del server SSH {indirizzo} sconosciuta ({tipo}: {impronta}): confermala per collegarti.",
                        indirizzo = at,
                        tipo = i.key_type,
                        impronta = i.fingerprint,
                    ),
                    t!("chiave non presente in known_hosts").to_string(),
                ),
            },
            SshError::Auth(why) => {
                (tf!("Server SSH raggiungibile, ma l'accesso è stato rifiutato: {motivo}", motivo = why), tf!("autenticazione SSH come {utente}", utente = t.label()))
            }
            SshError::Key(why) => (why.clone(), tf!("file della chiave: {file}", file = t.key_path.trim())),
            SshError::Setup(raw) => (t!("Il tunnel SSH non si è avviato.").to_string(), raw.clone()),
        };
        super::with_details(&message, &raw)
    }
}

// ------------------------------------------------------------------------------- known_hosts

/// The person's known_hosts: %USERPROFILE%\.ssh\known_hosts on Windows, ~/.ssh/known_hosts elsewhere.
pub fn known_hosts_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    if let Some(p) = std::env::var_os("USERPROFILE").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p).join(".ssh").join("known_hosts"));
    }
    dirs::home_dir().map(|h| h.join(".ssh").join("known_hosts"))
}

/// What known_hosts says about a server's key.
#[derive(Debug, Clone, PartialEq)]
pub enum Known {
    /// the same key is recorded for this host
    Match,
    /// another key of the same type is recorded (line number, its fingerprint)
    Mismatch { line: usize, fingerprint: String },
    /// this key is marked @revoked (line number)
    Revoked { line: usize },
    /// nothing about this host (or only keys of other types)
    Unknown,
}

/// "SHA256:…" of a key, exactly as `ssh-keygen -l` writes it.
pub fn fingerprint(key: &PublicKey) -> String {
    key.fingerprint(HashAlg::Sha256).to_string()
}

pub fn key_type(key: &PublicKey) -> String {
    key.algorithm().as_str().to_string()
}

/// The name looked up in known_hosts: "host", or "[host]:port" when the port isn't 22.
fn lookup_name(host: &str, port: u16) -> String {
    let h = host.trim().trim_matches(['[', ']']).to_lowercase();
    if port == 22 { h } else { format!("[{h}]:{port}") }
}

/// `*` and `?` patterns of known_hosts (case-insensitive).
fn glob(pattern: &[u8], text: &[u8]) -> bool {
    match (pattern.first(), text.first()) {
        (None, None) => true,
        (Some(b'*'), _) => glob(&pattern[1..], text) || (!text.is_empty() && glob(pattern, &text[1..])),
        (Some(b'?'), Some(_)) => glob(&pattern[1..], &text[1..]),
        (Some(p), Some(t)) if p.eq_ignore_ascii_case(t) => glob(&pattern[1..], &text[1..]),
        _ => false,
    }
}

/// A hashed name: "|1|salt|hash", HMAC-SHA1 of the name with the salt (both base64).
fn hashed_match(entry: &str, name: &str) -> bool {
    use base64::Engine;
    use hmac::{Hmac, KeyInit, Mac};
    let mut parts = entry.trim_start_matches("|1|").split('|');
    let b64 = base64::engine::general_purpose::STANDARD;
    let (Some(Ok(salt)), Some(Ok(hash))) = (parts.next().map(|s| b64.decode(s)), parts.next().map(|s| b64.decode(s))) else { return false };
    let Ok(mac) = <Hmac<sha1::Sha1> as KeyInit>::new_from_slice(&salt) else { return false };
    mac.chain_update(name.as_bytes()).verify_slice(&hash).is_ok()
}

/// The host field of a line ("a,b,[c]:2222,!d,|1|…") covers `name`.
fn hosts_match(field: &str, name: &str) -> bool {
    let mut hit = false;
    for entry in field.split(',').filter(|e| !e.is_empty()) {
        if entry.starts_with("|1|") {
            hit |= hashed_match(entry, name);
        } else if let Some(neg) = entry.strip_prefix('!') {
            if glob(neg.as_bytes(), name.as_bytes()) {
                return false;
            }
        } else {
            hit |= glob(entry.as_bytes(), name.as_bytes());
        }
    }
    hit
}

/// Looks for `key` of host:port in the text of a known_hosts file. Hashed names (`|1|…`),
/// non-standard ports (`[host]:port`), patterns, `!` negations, `@revoked` and comments are
/// understood; `@cert-authority` lines and damaged lines are skipped.
pub fn check_known_hosts(text: &str, host: &str, port: u16, key: &PublicKey) -> Known {
    let name = lookup_name(host, port);
    let (mut matched, mut mismatch) = (false, None);
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut f = line.split_whitespace();
        let mut first = f.next().unwrap_or("");
        let marker = first.starts_with('@').then(|| first.to_string());
        if marker.is_some() {
            first = f.next().unwrap_or("");
        }
        let (Some(_kind), Some(b64)) = (f.next(), f.next()) else { continue };
        if !hosts_match(first, &name) {
            continue;
        }
        let Ok(recorded) = russh::keys::parse_public_key_base64(b64) else { continue };
        match marker.as_deref() {
            Some("@revoked") => {
                if recorded.key_data() == key.key_data() {
                    return Known::Revoked { line: i + 1 };
                }
            }
            Some(_) => {}
            None if recorded.key_data() == key.key_data() => matched = true,
            None if recorded.algorithm() == key.algorithm() && mismatch.is_none() => mismatch = Some((i + 1, fingerprint(&recorded))),
            None => {}
        }
    }
    match (matched, mismatch) {
        (true, _) => Known::Match,
        (false, Some((line, fingerprint))) => Known::Mismatch { line, fingerprint },
        _ => Known::Unknown,
    }
}

/// The decision about a server key: Ok(true) trusted, Ok(false) unknown (ask), Err(why) changed.
/// The fingerprint saved in the connection comes first; known_hosts only when there is none.
pub fn judge_key(saved: Option<&str>, known_hosts: Option<(&Path, &str)>, host: &str, port: u16, key: &PublicKey) -> Result<bool, String> {
    let fp = fingerprint(key);
    if let Some(s) = saved.map(str::trim).filter(|s| !s.is_empty()) {
        return if s == fp { Ok(true) } else { Err(tf!("la connessione aveva accettato {impronta}", impronta = s)) };
    }
    let Some((path, text)) = known_hosts else { return Ok(false) };
    match check_known_hosts(text, host, port, key) {
        Known::Match => Ok(true),
        Known::Unknown => Ok(false),
        Known::Revoked { line } => Err(tf!("la chiave è segnata come revocata in {file} (riga {riga})", file = path.display(), riga = line)),
        Known::Mismatch { line, fingerprint } => {
            Err(tf!("{file} (riga {riga}) registra un'altra chiave dello stesso tipo: {impronta}", file = path.display(), riga = line, impronta = fingerprint))
        }
    }
}

// ------------------------------------------------------------------------------- keys

/// The key file is protected by a passphrase (OpenSSH or PEM format). False when it can't be read.
pub fn key_needs_passphrase(path: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(expand_home(path)) else { return false };
    key_text_encrypted(&text)
}

fn key_text_encrypted(text: &str) -> bool {
    if text.contains("BEGIN OPENSSH PRIVATE KEY") {
        return russh::keys::ssh_key::PrivateKey::from_openssh(text).map(|k| k.is_encrypted()).unwrap_or(false);
    }
    text.contains("ENCRYPTED")
}

/// "~/.ssh/id_ed25519" → the home folder.
pub fn expand_home(path: &str) -> PathBuf {
    let p = path.trim();
    match p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")) {
        Some(rest) => dirs::home_dir().map(|h| h.join(rest)).unwrap_or_else(|| PathBuf::from(p)),
        None => PathBuf::from(p),
    }
}

/// Reads a private key: OpenSSH or PEM (PKCS#1, PKCS#8, also encrypted). PuTTY files get a
/// message saying how to convert them.
pub fn load_key(path: &str, passphrase: &str) -> Result<russh::keys::PrivateKey, SshError> {
    if path.trim().is_empty() {
        return Err(SshError::Key(t!("Manca il file della chiave privata: sceglilo nella scheda SSH.").into()));
    }
    let file = expand_home(path);
    let text = std::fs::read_to_string(&file).map_err(|e| SshError::Key(tf!("File della chiave non leggibile ({file}): {errore}", file = file.display(), errore = e)))?;
    if text.starts_with("PuTTY-User-Key-File") {
        return Err(SshError::Key(
            t!("Le chiavi PuTTY (.ppk) non si leggono direttamente: in PuTTYgen scegli Conversions > Export OpenSSH key, oppure carica la chiave in Pageant e usa «Agente SSH».").into(),
        ));
    }
    let encrypted = key_text_encrypted(&text);
    if encrypted && passphrase.is_empty() {
        return Err(SshError::Key(t!("La chiave privata è protetta da una passphrase: scrivila nella scheda SSH.").into()));
    }
    russh::keys::decode_secret_key(&text, (!passphrase.is_empty()).then_some(passphrase)).map_err(|e| {
        if encrypted {
            SshError::Key(tf!("Passphrase della chiave privata non corretta ({errore}).", errore = e))
        } else {
            SshError::Key(tf!("Il file non contiene una chiave privata leggibile (formati OpenSSH o PEM): {errore}", errore = e))
        }
    })
}

// ------------------------------------------------------------------------------- tunnel

/// What the tunnel puts between the local port and the channel.
#[derive(Clone)]
pub enum Wrap {
    /// bytes as they are (the driver does its own TLS, if any)
    Plain,
    /// TLS to the server with its real name (MongoDB); the driver talks in clear to 127.0.0.1
    Tls { config: Arc<rustls::ClientConfig>, name: rustls::pki_types::ServerName<'static> },
    /// MySQL: the protocol's SSL request, then TLS with the real name, done here
    /// (`mysql_tls::bridge`); the driver talks in clear to 127.0.0.1
    MySqlTls(super::mysql_tls::Setup),
}

/// Why a connection through the tunnel didn't reach the database.
#[derive(Debug, Clone, PartialEq)]
pub enum ForwardError {
    /// the SSH server didn't open the channel (database unreachable from there, or forwarding forbidden)
    Refused(String),
    /// TLS to the database failed (MongoDB and MySQL through the tunnel)
    Tls(String),
}

struct Checker {
    saved: Option<String>,
    known_hosts: Option<PathBuf>,
    host: String,
    port: u16,
    /// the server key, when it wasn't trusted
    seen: Arc<Mutex<Option<HostKeyInfo>>>,
}

impl client::Handler for Checker {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &russh::keys::PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let key: PublicKey = match key {
            russh::keys::PublicKeyOrCertificate::PublicKey { key, .. } => key.clone(),
            russh::keys::PublicKeyOrCertificate::Certificate(c) => PublicKey::new(c.public_key().clone(), ""),
        };
        let text = self.known_hosts.as_ref().and_then(|p| std::fs::read_to_string(p).ok());
        let known = self.known_hosts.as_deref().zip(text.as_deref());
        let verdict = judge_key(self.saved.as_deref(), known, &self.host, self.port, &key);
        let info = |changed| HostKeyInfo { host: format!("{}:{}", self.host, self.port), key_type: key_type(&key), fingerprint: fingerprint(&key), changed };
        match verdict {
            Ok(true) => Ok(true),
            Ok(false) => {
                *self.seen.lock().unwrap() = Some(info(None));
                Ok(false)
            }
            Err(why) => {
                crate::applog::write(&format!("SSH {}:{}: chiave del server cambiata ({}), connessione bloccata: {why}", self.host, self.port, fingerprint(&key)));
                *self.seen.lock().unwrap() = Some(info(Some(why)));
                Ok(false)
            }
        }
    }
}

/// An open tunnel. Dropping it closes the SSH connection and the local port.
pub struct Tunnel {
    rt: Option<tokio::runtime::Runtime>,
    handle: Arc<client::Handle<Checker>>,
    local: SocketAddr,
    last_error: Arc<Mutex<Option<ForwardError>>>,
    target: (String, u16),
    /// a connection went on without TLS ("Se disponibile" with a MySQL server without TLS)
    plain: Arc<std::sync::atomic::AtomicBool>,
}

impl Tunnel {
    /// Logs in to the SSH server of `t` and forwards a local port to `target` (host, port as
    /// the SSH server sees them). `known_hosts`: the file to check unknown keys against.
    pub fn open(t: &SshTunnel, target: (String, u16), wrap: Wrap, timeout: Duration, known_hosts: Option<PathBuf>) -> Result<Tunnel, SshError> {
        let host = t.host.trim().trim_matches(['[', ']']).to_string();
        if host.is_empty() {
            return Err(SshError::Setup(t!("manca l'indirizzo del server SSH").into()));
        }
        let port = t.port();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("dbnova-ssh")
            .enable_all()
            .build()
            .map_err(|e| SshError::Setup(e.to_string()))?;
        let addr = super::net::connect_addr(&host, port, timeout).map_err(SshError::Unreachable)?;
        let seen = Arc::new(Mutex::new(None));
        let checker = Checker { saved: t.host_key.clone(), known_hosts, host: host.clone(), port, seen: seen.clone() };
        let config = Arc::new(client::Config {
            keepalive_interval: Some(KEEPALIVE),
            keepalive_max: KEEPALIVE_MAX,
            nodelay: true,
            ..Default::default()
        });
        let handle = rt.block_on(async {
            let tcp = tokio::time::timeout(timeout, tokio::net::TcpStream::connect(addr))
                .await
                .map_err(|_| SshError::Unreachable(format!("{addr}: {}", crate::i18n::tr(super::own::TIMED_OUT))))?
                .map_err(|e| SshError::Unreachable(format!("{addr}: {e}")))?;
            tcp.set_nodelay(true).ok();
            let mut h = match tokio::time::timeout(timeout, client::connect_stream(config, tcp, checker)).await {
                Err(_) => return Err(SshError::Handshake(t!("il server non ha completato la negoziazione SSH in tempo").into())),
                Ok(Err(e)) => {
                    if let Some(info) = seen.lock().unwrap().take() {
                        return Err(SshError::HostKey(info));
                    }
                    return Err(SshError::Handshake(e.to_string()));
                }
                Ok(Ok(h)) => h,
            };
            match tokio::time::timeout(timeout, authenticate(&mut h, t)).await {
                Err(_) => Err(SshError::Auth(t!("il server non ha risposto all'accesso in tempo").into())),
                Ok(r) => r.map(|_| h),
            }
        })?;
        let listener = rt
            .block_on(tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)))
            .map_err(|e| SshError::Setup(tf!("porta locale non disponibile: {errore}", errore = e)))?;
        let local = listener.local_addr().map_err(|e| SshError::Setup(e.to_string()))?;
        let handle = Arc::new(handle);
        let last_error = Arc::new(Mutex::new(None));
        let plain = Arc::new(std::sync::atomic::AtomicBool::new(false));
        rt.spawn(accept_loop(listener, handle.clone(), target.clone(), wrap, last_error.clone(), plain.clone()));
        crate::applog::write(&format!("Tunnel SSH {} aperto: 127.0.0.1:{} → {}:{}", t.label(), local.port(), target.0, target.1));
        Ok(Tunnel { rt: Some(rt), handle, local, last_error, target, plain })
    }

    /// A connection through the tunnel went on without TLS (MySQL, "Se disponibile").
    pub fn went_plain(&self) -> bool {
        self.plain.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The local address the driver connects to (127.0.0.1:port).
    pub fn local_addr(&self) -> SocketAddr {
        self.local
    }

    /// The SSH connection is still up.
    pub fn is_alive(&self) -> bool {
        !self.handle.is_closed()
    }

    /// The last connection through the tunnel that didn't reach the database (taken once).
    pub fn take_error(&self) -> Option<ForwardError> {
        self.last_error.lock().unwrap().take()
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        let Some(rt) = self.rt.take() else { return };
        // a polite goodbye when possible (never from inside another runtime)
        if tokio::runtime::Handle::try_current().is_err() {
            let h = self.handle.clone();
            rt.block_on(async {
                let _ = tokio::time::timeout(Duration::from_millis(300), h.disconnect(russh::Disconnect::ByApplication, "", "")).await;
            });
        }
        rt.shutdown_background();
    }
}

/// Logs in with the method of `t`.
async fn authenticate(h: &mut client::Handle<Checker>, t: &SshTunnel) -> Result<(), SshError> {
    let user = t.user.trim();
    if user.is_empty() {
        return Err(SshError::Auth(t!("manca il nome utente SSH.").into()));
    }
    // `key`: with the private key, otherwise with the password
    let refused = |r: russh::client::AuthResult, key: bool| -> Result<(), SshError> {
        match r {
            russh::client::AuthResult::Success => Ok(()),
            russh::client::AuthResult::Failure { remaining_methods, .. } => {
                let methods: Vec<String> = remaining_methods.iter().map(|m| method_name(*m)).collect();
                let methods = methods.join(", ");
                Err(SshError::Auth(match (key, methods.is_empty()) {
                    (false, true) => tf!("password SSH non accettata per l'utente {utente}.", utente = user),
                    (false, false) => tf!("password SSH non accettata per l'utente {utente} (il server accetta: {metodi}).", utente = user, metodi = methods),
                    (true, true) => tf!("chiave privata non accettata per l'utente {utente}.", utente = user),
                    (true, false) => tf!("chiave privata non accettata per l'utente {utente} (il server accetta: {metodi}).", utente = user, metodi = methods),
                }))
            }
        }
    };
    let net = |e: russh::Error| SshError::Handshake(e.to_string());
    match t.auth {
        SshAuth::Password => {
            let r = h.authenticate_password(user, t.secret.clone()).await.map_err(net)?;
            refused(r, false)
        }
        SshAuth::Key => {
            let key = load_key(&t.key_path, &t.secret)?;
            let hash = if key.algorithm().is_rsa() { h.best_supported_rsa_hash().await.ok().flatten().flatten() } else { None };
            let r = h.authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash)).await.map_err(net)?;
            refused(r, true)
        }
        SshAuth::Agent => agent_login(h, user).await,
    }
}

fn method_name(m: russh::MethodKind) -> String {
    let s: &str = (&m).into();
    match s {
        "password" => "password".into(),
        "publickey" => t!("chiave").into(),
        "keyboard-interactive" => "keyboard-interactive".into(),
        other => other.into(),
    }
}

type Agent = russh::keys::agent::client::AgentClient<Box<dyn russh::keys::agent::client::AgentStream + Send + Unpin + 'static>>;

/// The agents to ask: OpenSSH's and Pageant on Windows, SSH_AUTH_SOCK elsewhere.
/// The notes about them only go in the log.
async fn agents() -> (Vec<(&'static str, Agent)>, Vec<String>) {
    let (mut found, mut missing) = (Vec::new(), Vec::new());
    #[cfg(target_os = "windows")]
    {
        use russh::keys::agent::client::AgentClient;
        match AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent").await {
            Ok(a) => found.push(("agente OpenSSH", a.dynamic())),
            Err(e) => missing.push(format!("agente OpenSSH: {e}")),
        }
        match AgentClient::connect_pageant().await {
            Ok(a) => found.push(("Pageant", a.dynamic())),
            Err(e) => missing.push(format!("Pageant: {e}")),
        }
    }
    #[cfg(unix)]
    {
        use russh::keys::agent::client::AgentClient;
        match AgentClient::connect_env().await {
            Ok(a) => found.push(("ssh-agent", a.dynamic())),
            Err(e) => missing.push(format!("ssh-agent (SSH_AUTH_SOCK): {e}")),
        }
    }
    (found, missing)
}

async fn agent_login(h: &mut client::Handle<Checker>, user: &str) -> Result<(), SshError> {
    let (agents, missing) = agents().await;
    let mut tried = 0usize;
    let mut notes = missing;
    for (name, mut agent) in agents {
        let ids = match agent.request_identities().await {
            Ok(ids) => ids,
            Err(e) => {
                notes.push(format!("{name}: {e}"));
                continue;
            }
        };
        if ids.is_empty() {
            notes.push(format!("{name}: nessuna chiave caricata")); // i18n:ok (log)
        }
        for id in ids {
            tried += 1;
            let key = id.public_key().into_owned();
            let hash = if key.algorithm().is_rsa() { h.best_supported_rsa_hash().await.ok().flatten().flatten() } else { None };
            match h.authenticate_publickey_with(user, key, hash, &mut agent).await {
                Ok(r) if r.success() => return Ok(()),
                Ok(_) => {}
                Err(e) => notes.push(format!("{name}: {e}")),
            }
        }
    }
    let why = if tried == 0 {
        if cfg!(target_os = "windows") {
            t!("nessuna chiave disponibile: avvia il servizio «OpenSSH Authentication Agent» (ssh-add) oppure Pageant con la chiave caricata.")
        } else {
            t!("nessuna chiave disponibile: avvia ssh-agent (SSH_AUTH_SOCK) e aggiungi la chiave con ssh-add.")
        }
        .to_string()
    } else if tried == 1 {
        tf!("l'unica chiave dell'agente non è accettata per l'utente {utente}.", utente = user)
    } else {
        tf!("nessuna delle {n} chiavi dell'agente è accettata per l'utente {utente}.", n = tried, utente = user)
    };
    if !notes.is_empty() {
        crate::applog::write(&format!("SSH, agente: {}", notes.join("; ")));
    }
    Err(SshError::Auth(why))
}

async fn accept_loop(
    listener: tokio::net::TcpListener,
    handle: Arc<client::Handle<Checker>>,
    target: (String, u16),
    wrap: Wrap,
    last: Arc<Mutex<Option<ForwardError>>>,
    plain: Arc<std::sync::atomic::AtomicBool>,
) {
    loop {
        let Ok((mut sock, peer)) = listener.accept().await else {
            if handle.is_closed() {
                return;
            }
            continue;
        };
        if handle.is_closed() {
            // the SSH connection is gone: the driver sees the connection closed
            return;
        }
        let (h, target, wrap, last, plain) = (handle.clone(), target.clone(), wrap.clone(), last.clone(), plain.clone());
        let server = listener.local_addr().ok();
        tokio::spawn(async move {
            // only Dbnova's own connections go through the SSH login: another program (or another
            // user on the same computer) reaching this port is turned away
            if let Some(server) = server {
                match tokio::task::spawn_blocking(move || super::net::peer_is_this_process(peer, server)).await.ok().flatten() {
                    Some(true) => {}
                    Some(false) => {
                        crate::applog::write(&format!("Tunnel SSH: connessione alla porta locale {} da un altro programma ({peer}), rifiutata", server.port()));
                        return;
                    }
                    None => {
                        static ONCE: std::sync::Once = std::sync::Once::new();
                        ONCE.call_once(|| crate::applog::write("Tunnel SSH: il sistema non dice quale programma apre le connessioni alla porta locale: accettate come con ssh -L"));
                    }
                }
            }
            sock.set_nodelay(true).ok();
            let channel = match h.channel_open_direct_tcpip(target.0.clone(), target.1 as u32, "127.0.0.1", peer.port() as u32).await {
                Ok(c) => c,
                Err(e) => {
                    *last.lock().unwrap() = Some(ForwardError::Refused(e.to_string()));
                    return;
                }
            };
            let mut remote = channel.into_stream();
            match wrap {
                Wrap::Plain => {
                    let _ = tokio::io::copy_bidirectional(&mut sock, &mut remote).await;
                }
                Wrap::Tls { config, name } => match tokio_rustls::TlsConnector::from(config).connect(name, remote).await {
                    Ok(mut tls) => {
                        let _ = tokio::io::copy_bidirectional(&mut sock, &mut tls).await;
                    }
                    Err(e) => *last.lock().unwrap() = Some(ForwardError::Tls(format!("TLS: {e}"))),
                },
                // the error is recorded before `sock` closes, so the driver's error can be explained
                Wrap::MySqlTls(setup) => {
                    if let Err(e) = super::mysql_tls::bridge(&mut sock, remote, setup, &plain).await {
                        *last.lock().unwrap() = Some(ForwardError::Tls(e));
                    }
                }
            }
        });
    }
}

// ------------------------------------------------------------------------------- connections

/// Where the database is, as the SSH server reaches it, and what the tunnel adds: for MongoDB
/// and MySQL the TLS of the connection, with the real name (unless `plain`, used to read the
/// certificate).
fn target_of(cfg: &ConnectionConfig, plain: bool) -> Result<((String, u16), Wrap), String> {
    if cfg.kind.is_mongo() {
        let t = super::mongo::target_from(cfg)?;
        if t.srv || t.hosts.len() > 1 || !t.replica_set.is_empty() {
            return Err(t!("Con il tunnel SSH MongoDB si collega a un solo server: indica un solo host, senza mongodb+srv:// e senza replicaSet.").into());
        }
        let (host, port) = t.hosts.first().cloned().ok_or(t!("Nessun server indicato"))?;
        let wrap = if !plain && (t.tls || t.pin.is_some()) {
            Wrap::Tls { config: Arc::new(super::tls::rustls_config(t.pin.as_deref(), t.allow_invalid, &t.ca_file)?), name: super::tls::server_name(&host)? }
        } else {
            Wrap::Plain
        };
        return Ok(((host, port), wrap));
    }
    let (host, port) = super::tls::endpoint(cfg)?;
    // MySQL: its driver can only check the name it connects to (127.0.0.1), so the tunnel does
    // the TLS with the real name, on the same connection that carries the login
    if cfg.kind == DriverKind::MySql && !plain && cfg.ssl_mode != "disable" {
        let setup = super::mysql_tls::Setup {
            connector: tokio_native_tls::TlsConnector::from(super::tls::native_connector(cfg)?),
            name: host.trim_matches(['[', ']']).to_string(),
            required: cfg.ssl_mode == "require",
        };
        return Ok(((host, port), Wrap::MySqlTls(setup)));
    }
    Ok(((host, port), Wrap::Plain))
}

/// Opens the tunnel of a connection, to its database.
pub fn open_for(cfg: &ConnectionConfig, plain: bool) -> Result<Tunnel, super::OpenError> {
    let ((host, port), wrap) = target_of(cfg, plain).map_err(super::OpenError::text)?;
    let timeout = Duration::from_millis(cfg.connect_timeout_ms.clamp(1000, 60_000));
    Tunnel::open(&cfg.ssh, (host, port), wrap, timeout, known_hosts_path()).map_err(|e| {
        // no secrets in these texts: addresses, user name, fingerprints, the server's answers
        crate::applog::write(&format!("Tunnel SSH di «{}» ({}) non aperto: {e:?}", cfg.name, cfg.ssh.label()));
        let ssh_key = match &e {
            SshError::HostKey(i) => Some(i.clone()),
            _ => None,
        };
        super::OpenError { text: e.text(&cfg.ssh), ssh_key }
    })
}

impl Tunnel {
    /// The driver couldn't connect through the tunnel: the SSH part worked, so the message says
    /// where it stopped (the SSH server couldn't reach the database, TLS, or the database itself).
    pub fn explain(&self, raw: String) -> String {
        let (h, p) = &self.target;
        let at = format!("{h}:{p}");
        match self.take_error() {
            Some(ForwardError::Refused(why)) if why.contains("AdministrativelyProhibited") => super::with_details(
                &tf!("Server SSH raggiungibile, ma non permette di inoltrare la connessione verso {indirizzo} (inoltro delle porte disattivato, AllowTcpForwarding).", indirizzo = at),
                &format!("{why}\n{raw}"),
            ),
            Some(ForwardError::Refused(why)) => super::with_details(
                &tf!(
                    "Server SSH raggiungibile, ma il database non risponde da lì: il server SSH non riesce a collegarsi a {indirizzo}. Controlla indirizzo e porta del database come li vede il server SSH.",
                    indirizzo = at
                ),
                &format!("{why}\n{raw}"),
            ),
            // a certificate problem (MongoDB, MySQL), or MySQL without TLS: the same words as without the tunnel
            Some(ForwardError::Tls(why)) => format!("{why}\n{raw}"),
            None if super::is_conn_lost(&raw) => super::with_details(&tf!("Server SSH raggiungibile, ma il database non risponde da lì ({indirizzo}).", indirizzo = at), &raw),
            None => raw,
        }
    }
}

/// A session through the SSH tunnel: the driver's session, and the tunnel kept open with it.
/// Fields drop in order: the database connection first, then the tunnel.
pub struct Tunneled {
    pub inner: Box<dyn Session>,
    pub tunnel: Tunnel,
}

impl Tunneled {
    /// A closed tunnel reads as a lost connection, so it is opened again (tunnel included).
    fn alive(&self) -> DbResult<()> {
        if self.tunnel.is_alive() { Ok(()) } else { Err(crate::i18n::tr(super::own::TUNNEL_CLOSED).into()) }
    }
}

impl Session for Tunneled {
    fn version(&mut self) -> String {
        self.inner.version()
    }
    fn canceller(&mut self) -> Option<Canceller> {
        self.inner.canceller()
    }
    fn needs_reopen(&self) -> bool {
        self.inner.needs_reopen()
    }
    fn set_time_limit(&mut self, secs: u64) {
        self.inner.set_time_limit(secs)
    }
    fn plain_fallback(&self) -> bool {
        self.inner.plain_fallback() || self.tunnel.went_plain()
    }
    fn ping(&mut self) -> DbResult<()> {
        self.alive()?;
        self.inner.ping()
    }
    fn dialect(&mut self) -> super::ddl::Dialect {
        self.inner.dialect()
    }
    fn table_def(&mut self, path: &[Seg]) -> DbResult<super::ddl::TableDef> {
        self.inner.table_def(path)
    }
    fn view_sql(&mut self, path: &[Seg]) -> DbResult<String> {
        self.inner.view_sql(path)
    }
    fn enter(&mut self, path: &[Seg]) -> DbResult<()> {
        self.inner.enter(path)
    }
    fn ddl_check(&mut self) -> DbResult<()> {
        self.inner.ddl_check()
    }
    fn run_ddl(&mut self, path: &[Seg], plan: &super::ddl::DdlPlan) -> Result<usize, DdlFail> {
        self.inner.run_ddl(path, plan)
    }
    fn children(&mut self, path: &[Seg]) -> DbResult<Vec<NodeInfo>> {
        self.inner.children(path)
    }
    fn execute(&mut self, text: &str, max_rows: usize) -> DbResult<Vec<ResultSet>> {
        self.inner.execute(text, max_rows)
    }
    fn open_object(&mut self, path: &[Seg], filter: &str, max_rows: usize) -> DbResult<ResultSet> {
        self.inner.open_object(path, filter, max_rows)
    }
    fn describe(&mut self, path: &[Seg]) -> DbResult<Vec<(String, String)>> {
        self.inner.describe(path)
    }
    fn kind(&self) -> DriverKind {
        self.inner.kind()
    }
    fn table_meta(&mut self, path: &[Seg]) -> DbResult<TableMeta> {
        self.inner.table_meta(path)
    }
    fn qualified(&self, path: &[Seg]) -> Option<String> {
        self.inner.qualified(path)
    }
    fn exec_affected(&mut self, sql: &str) -> DbResult<u64> {
        self.inner.exec_affected(sql)
    }
    fn exec_params(&mut self, sql: &str, params: &[Option<String>]) -> DbResult<u64> {
        self.inner.exec_params(sql, params)
    }
    fn tx_words(&self) -> (&'static str, &'static str, &'static str) {
        self.inner.tx_words()
    }
    fn apply(&mut self, path: &[Seg], ch: &Changes) -> DbResult<String> {
        self.inner.apply(path, ch)
    }
    fn admin(&mut self, sql: &str) -> DbResult<String> {
        self.inner.admin(sql)
    }
    fn import(&mut self, path: &[Seg], data: &super::import::ImportData, create: bool) -> DbResult<String> {
        self.inner.import(path, data, create)
    }
    fn stats(&mut self) -> DbResult<Stats> {
        self.inner.stats()
    }
    fn write_docs(&mut self, path: &[Seg], ops: &[DocOp]) -> DbResult<String> {
        self.inner.write_docs(path, ops)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use russh::server::{self, Auth, Msg, Server as _, Session};
    use russh::Channel;
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};

    // Keys generated only for these tests (server keys A and B, a client key with a passphrase):
    // they protect nothing and must never be used elsewhere.
    pub const HOST_A: &str = concat!("-----BEGIN OPENSSH PRIVATE KEY-----\n", // controllo-pubblico:ok
"b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW
QyNTUxOQAAACBLgm5FAeC2KBG7DWvAnnVC+iDoJ5fHamfHaHY3nWg+YwAAAIho1NzdaNTc
3QAAAAtzc2gtZWQyNTUxOQAAACBLgm5FAeC2KBG7DWvAnnVC+iDoJ5fHamfHaHY3nWg+Yw
AAAEDzh5WFAxoCX6fz4Jp22hmPW0PKplIOWrJbbPMl9wu5NUuCbkUB4LYoEbsNa8CedUL6
IOgnl8dqZ8dodjedaD5jAAAAAAECAwQF
-----END OPENSSH PRIVATE KEY-----
");
    pub const HOST_A_PUB: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIEuCbkUB4LYoEbsNa8CedUL6IOgnl8dqZ8dodjedaD5j";
    /// `ssh-keygen -lf` of HOST_A
    pub const HOST_A_FP: &str = "SHA256:lMtNsaCFv29lgVcES5yuo9xP9nN1x7bUkY0Q1E9Pubc";
    pub const HOST_B: &str = concat!("-----BEGIN OPENSSH PRIVATE KEY-----\n", // controllo-pubblico:ok
"b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW
QyNTUxOQAAACB4d8ReLB/tSjHwFgFUpORddzxnFPWeRAW9/v88bxOahQAAAIhoZRIcaGUS
HAAAAAtzc2gtZWQyNTUxOQAAACB4d8ReLB/tSjHwFgFUpORddzxnFPWeRAW9/v88bxOahQ
AAAEDFgcbCFmbUYpKB11GDsvATWIxGzXidah4yNIm+vDS+7Hh3xF4sH+1KMfAWAVSk5F13
PGcU9Z5EBb3+/zxvE5qFAAAAAAECAwQF
-----END OPENSSH PRIVATE KEY-----
");
    pub const HOST_B_PUB: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIHh3xF4sH+1KMfAWAVSk5F13PGcU9Z5EBb3+/zxvE5qF";
    /// a client key protected by the passphrase "prova-passphrase"
    pub const CLIENT_KEY: &str = concat!("-----BEGIN OPENSSH PRIVATE KEY-----\n", // controllo-pubblico:ok
"b3BlbnNzaC1rZXktdjEAAAAACmFlczI1Ni1jdHIAAAAGYmNyeXB0AAAAGAAAABAuDoZyNa
Ohr7iCkXuh6kNFAAAAGAAAAAEAAAAzAAAAC3NzaC1lZDI1NTE5AAAAIIs3pEPw4la5sW7Q
iCA5whG76E9lrvrn8qEaFeoaZMkMAAAAkNUjF4xV1dBI+nHdv/Aud5A3vrR4J8HLVBUVdJ
C2z062wkiiwleksjPcwgVZWrnkOTdSX7vFNPtSv+V8uK7eYya6LtJXyjLorU3x4cSNUvCj
tzM4QLHgzQXomNmLrUEBdmKDsud256stTf548WHvepO/MeFNau+d+EAdkgJ+0kzDCshrgY
h0Kcl/Lu/G5gXCvA==
-----END OPENSSH PRIVATE KEY-----
");
    pub const CLIENT_PUB: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIIs3pEPw4la5sW7QiCA5whG76E9lrvrn8qEaFeoaZMkM";
    pub const USER: &str = "tunnel";
    pub const PASSWORD: &str = "Ssh-di-prova!";

    fn pubkey(b64: &str) -> PublicKey {
        russh::keys::parse_public_key_base64(b64).unwrap()
    }

    /// A small SSH server for the tests: password and key login, `direct-tcpip` forwarding.
    /// Counts the login attempts it receives.
    #[derive(Clone)]
    pub struct TestServer {
        pub logins: Arc<AtomicUsize>,
        /// refuse forwarding (like AllowTcpForwarding no)
        pub no_forward: bool,
    }

    impl server::Server for TestServer {
        type Handler = Self;
        fn new_client(&mut self, _: Option<SocketAddr>) -> Self {
            self.clone()
        }
    }

    impl server::Handler for TestServer {
        type Error = russh::Error;
        async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
            self.logins.fetch_add(1, Ordering::SeqCst);
            Ok(if user == USER && password == PASSWORD { Auth::Accept } else { Auth::reject() })
        }
        async fn auth_publickey(&mut self, user: &str, key: russh::server::VerifiedPublicKey<'_>) -> Result<Auth, Self::Error> {
            self.logins.fetch_add(1, Ordering::SeqCst);
            Ok(if user == USER && key.public_key.key_data() == pubkey(CLIENT_PUB).key_data() { Auth::Accept } else { Auth::reject() })
        }
        async fn auth_publickey_offered(&mut self, user: &str, key: russh::server::PublicKeyOffer<'_>) -> Result<Auth, Self::Error> {
            Ok(if user == USER && key.public_key.key_data() == pubkey(CLIENT_PUB).key_data() { Auth::Accept } else { Auth::reject() })
        }
        async fn channel_open_direct_tcpip(
            &mut self,
            channel: Channel<Msg>,
            host: &str,
            port: u32,
            _: &str,
            _: u32,
            reply: russh::server::ChannelOpenHandle,
            _: &mut Session,
        ) -> Result<(), Self::Error> {
            if self.no_forward {
                reply.reject(russh::ChannelOpenFailure::AdministrativelyProhibited).await;
                return Ok(());
            }
            // test names (*.example.test) are this computer, as a DNS of the network would say
            let host = if host.ends_with(".example.test") { "127.0.0.1" } else { host };
            match tokio::net::TcpStream::connect((host.to_string(), port as u16)).await {
                Ok(mut tcp) => {
                    reply.accept().await;
                    tokio::spawn(async move {
                        let mut s = channel.into_stream();
                        let _ = tokio::io::copy_bidirectional(&mut tcp, &mut s).await;
                    });
                }
                Err(_) => reply.reject(russh::ChannelOpenFailure::ConnectFailed).await,
            }
            Ok(())
        }
    }

    /// Starts the test server with `host_key` on a free port, on its own thread.
    /// Returns the port, the login counter and a stopper.
    pub fn start_server(host_key: &str, no_forward: bool) -> (u16, Arc<AtomicUsize>, tokio::sync::oneshot::Sender<()>) {
        let key = russh::keys::decode_secret_key(host_key, None).unwrap();
        let logins = Arc::new(AtomicUsize::new(0));
        let mut server = TestServer { logins: logins.clone(), no_forward };
        let config = Arc::new(server::Config {
            keys: vec![key],
            auth_rejection_time: Duration::from_millis(10),
            auth_rejection_time_initial: Some(Duration::from_millis(0)),
            ..Default::default()
        });
        let (port_tx, port_rx) = std::sync::mpsc::channel();
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
            rt.block_on(async move {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                port_tx.send(listener.local_addr().unwrap().port()).unwrap();
                tokio::select! {
                    _ = server.run_on_socket(config, &listener) => {}
                    _ = stop_rx => {}
                }
            });
            rt.shutdown_background();
        });
        (port_rx.recv().unwrap(), logins, stop_tx)
    }

    /// A "database" that answers every line with "ok: <line>".
    pub fn echo_server() -> u16 {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { continue };
                std::thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    while let Ok(n) = s.read(&mut buf) {
                        if n == 0 {
                            break;
                        }
                        let mut out = b"ok: ".to_vec();
                        out.extend_from_slice(&buf[..n]);
                        if s.write_all(&out).is_err() {
                            break;
                        }
                    }
                });
            }
        });
        port
    }

    pub fn tunnel_cfg(port: u16) -> SshTunnel {
        SshTunnel { enabled: true, host: "127.0.0.1".into(), port, user: USER.into(), secret: PASSWORD.into(), host_key: Some(HOST_A_FP.into()), ..Default::default() }
    }

    fn roundtrip(addr: SocketAddr, text: &str) -> String {
        let mut s = std::net::TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(text.as_bytes()).unwrap();
        let mut buf = [0u8; 256];
        let n = s.read(&mut buf).unwrap();
        String::from_utf8_lossy(&buf[..n]).to_string()
    }

    const T: Duration = Duration::from_secs(10);

    #[test]
    fn fingerprints_are_written_like_openssh() {
        let k = pubkey(HOST_A_PUB);
        assert_eq!(fingerprint(&k), HOST_A_FP);
        assert_eq!(key_type(&k), "ssh-ed25519");
    }

    #[test]
    fn known_hosts_reads_plain_hashed_and_port_lines() {
        let (a, b) = (pubkey(HOST_A_PUB), pubkey(HOST_B_PUB));
        // hashed lines written by `ssh-keygen -H`: the first is "localhost", the second "[localhost]:2222"
        let hashed = format!(
            "# comment\n\
             |1|hv3PgUh6SHekZHSvK9aiIJWJ1ZY=|FdAGHM1bxioIv5cZiI02//rq0qg= ssh-ed25519 {HOST_A_PUB}\n\
             |1|EOrjPrynd3u4UZip5Oe6qgD5NZs=|gCYihvO1nKp1v5pspxA9VKVPF3Q= ssh-ed25519 {HOST_B_PUB}\n"
        );
        assert_eq!(check_known_hosts(&hashed, "localhost", 22, &a), Known::Match);
        assert_eq!(check_known_hosts(&hashed, "LocalHost", 22, &a), Known::Match, "names are lowercased");
        assert_eq!(check_known_hosts(&hashed, "localhost", 2222, &b), Known::Match);
        assert!(matches!(check_known_hosts(&hashed, "localhost", 2222, &a), Known::Mismatch { line: 3, .. }), "port 2222 has key B");
        assert!(matches!(check_known_hosts(&hashed, "localhost", 22, &b), Known::Mismatch { line: 2, .. }));
        assert_eq!(check_known_hosts(&hashed, "localhost", 2200, &a), Known::Unknown, "another port is another host");
        assert_eq!(check_known_hosts(&hashed, "otherhost", 22, &a), Known::Unknown);

        let plain = format!(
            "db.example,10.0.0.5 ssh-ed25519 {HOST_A_PUB}\n\
             [jump.example]:2222\tssh-ed25519   {HOST_B_PUB} comment here\n\
             *.lan,!bad.lan ssh-ed25519 {HOST_A_PUB}\n\
             damaged line\n\
             @cert-authority *.example ssh-ed25519 {HOST_B_PUB}\n\
             @revoked revoked.example ssh-ed25519 {HOST_A_PUB}\n\
             revoked.example ssh-ed25519 {HOST_A_PUB}\n"
        );
        assert_eq!(check_known_hosts(&plain, "db.example", 22, &a), Known::Match);
        assert_eq!(check_known_hosts(&plain, "10.0.0.5", 22, &a), Known::Match);
        assert_eq!(check_known_hosts(&plain, "jump.example", 2222, &b), Known::Match);
        assert_eq!(check_known_hosts(&plain, "jump.example", 22, &b), Known::Unknown, "only recorded with port 2222");
        assert_eq!(check_known_hosts(&plain, "[jump.example]", 2222, &b), Known::Match, "brackets in the name are ignored");
        assert!(matches!(check_known_hosts(&plain, "db.example", 22, &b), Known::Mismatch { line: 1, .. }));
        assert_eq!(check_known_hosts(&plain, "nas.lan", 22, &a), Known::Match, "pattern");
        assert_eq!(check_known_hosts(&plain, "bad.lan", 22, &a), Known::Unknown, "negated");
        assert_eq!(check_known_hosts(&plain, "x.example", 22, &b), Known::Unknown, "@cert-authority isn't a host key");
        assert_eq!(check_known_hosts(&plain, "revoked.example", 22, &a), Known::Revoked { line: 6 });
    }

    #[test]
    fn saved_fingerprint_comes_before_known_hosts() {
        let (a, b) = (pubkey(HOST_A_PUB), pubkey(HOST_B_PUB));
        let kh = format!("db.example ssh-ed25519 {HOST_B_PUB}\n");
        let p = Path::new("known_hosts");
        assert_eq!(judge_key(Some(HOST_A_FP), Some((p, &kh)), "db.example", 22, &a), Ok(true));
        assert!(judge_key(Some(HOST_A_FP), None, "db.example", 22, &b).is_err(), "changed against the saved one");
        assert_eq!(judge_key(None, Some((p, &kh)), "db.example", 22, &b), Ok(true));
        assert!(judge_key(None, Some((p, &kh)), "db.example", 22, &a).unwrap_err().contains("riga 1"));
        assert_eq!(judge_key(None, None, "db.example", 22, &a), Ok(false), "unknown: asked");
        assert_eq!(judge_key(Some(""), Some((p, "")), "db.example", 22, &a), Ok(false));
    }

    #[test]
    fn keys_files_are_read_or_explained() {
        let dir = std::env::temp_dir().join(format!("dbnova-ssh-keys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let enc = dir.join("id_ed25519");
        std::fs::write(&enc, CLIENT_KEY).unwrap();
        let ppk = dir.join("key.ppk");
        std::fs::write(&ppk, "PuTTY-User-Key-File-3: ssh-ed25519\n").unwrap();
        let p = enc.to_string_lossy().to_string();
        assert!(key_needs_passphrase(&p));
        assert!(!key_needs_passphrase(&dir.join("missing").to_string_lossy()));
        assert!(matches!(load_key(&p, ""), Err(SshError::Key(m)) if m.contains("passphrase")));
        assert!(matches!(load_key(&p, "sbagliata"), Err(SshError::Key(m)) if m.contains("non corretta")));
        assert_eq!(load_key(&p, "prova-passphrase").unwrap().public_key().key_data(), pubkey(CLIENT_PUB).key_data());
        assert!(matches!(load_key(&ppk.to_string_lossy(), ""), Err(SshError::Key(m)) if m.contains("PuTTYgen")));
        assert!(matches!(load_key("", ""), Err(SshError::Key(_))));
        let host = dir.join("host");
        std::fs::write(&host, HOST_A).unwrap();
        assert!(!key_needs_passphrase(&host.to_string_lossy()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn forwards_a_local_port_through_ssh() {
        let (port, _logins, _stop) = start_server(HOST_A, false);
        let db = echo_server();
        // password
        let t = Tunnel::open(&tunnel_cfg(port), ("127.0.0.1".into(), db), Wrap::Plain, T, None).unwrap();
        let addr = t.local_addr();
        assert!(addr.ip().is_loopback() && addr.port() != 0 && addr.port() != db);
        assert_eq!(roundtrip(addr, "SELECT 1"), "ok: SELECT 1");
        assert_eq!(roundtrip(addr, "seconda"), "ok: seconda", "every connection gets its channel");
        assert!(t.is_alive());
        drop(t);
        assert!(std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(500)).map(|mut s| {
            s.set_read_timeout(Some(Duration::from_millis(500))).ok();
            let _ = s.write_all(b"x");
            let mut b = [0u8; 8];
            matches!(s.read(&mut b), Ok(0) | Err(_))
        }).unwrap_or(true), "closed with the tunnel");

        // private key with passphrase
        let dir = std::env::temp_dir().join(format!("dbnova-ssh-fw-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let key = dir.join("id_ed25519");
        std::fs::write(&key, CLIENT_KEY).unwrap();
        let cfg = SshTunnel { auth: SshAuth::Key, key_path: key.to_string_lossy().into(), secret: "prova-passphrase".into(), ..tunnel_cfg(port) };
        let t = Tunnel::open(&cfg, ("127.0.0.1".into(), db), Wrap::Plain, T, None).unwrap();
        assert_eq!(roundtrip(t.local_addr(), "chiave"), "ok: chiave");
        let _ = std::fs::remove_dir_all(&dir);

        // wrong password
        let bad = SshTunnel { secret: "sbagliata".into(), ..tunnel_cfg(port) };
        assert!(matches!(Tunnel::open(&bad, ("127.0.0.1".into(), db), Wrap::Plain, T, None), Err(SshError::Auth(_))));
    }

    #[test]
    fn database_unreachable_from_the_ssh_server_is_told_apart() {
        let (port, _l, _s) = start_server(HOST_A, false);
        let closed = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let t = Tunnel::open(&tunnel_cfg(port), ("127.0.0.1".into(), closed), Wrap::Plain, T, None).unwrap();
        let mut s = std::net::TcpStream::connect(t.local_addr()).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut b = [0u8; 8];
        assert!(matches!(s.read(&mut b), Ok(0) | Err(_)), "the driver sees a closed connection");
        std::thread::sleep(Duration::from_millis(100));
        assert!(matches!(t.take_error(), Some(ForwardError::Refused(_))));

        let (port, _l, _s) = start_server(HOST_A, true);
        let t = Tunnel::open(&tunnel_cfg(port), ("127.0.0.1".into(), echo_server()), Wrap::Plain, T, None).unwrap();
        let mut s = std::net::TcpStream::connect(t.local_addr()).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        assert!(matches!(s.read(&mut b), Ok(0) | Err(_)));
        std::thread::sleep(Duration::from_millis(100));
        assert!(matches!(t.take_error(), Some(ForwardError::Refused(_))), "forwarding forbidden");

        // nothing listening where the SSH server should be
        let mut cfg = tunnel_cfg(closed);
        cfg.host = "127.0.0.1".into();
        assert!(matches!(Tunnel::open(&cfg, ("127.0.0.1".into(), 1), Wrap::Plain, Duration::from_secs(3), None), Err(SshError::Unreachable(_))));
    }

    #[test]
    fn changed_server_key_is_refused_before_logging_in() {
        // the server now shows key B, the connection accepted key A
        let (port, logins, _stop) = start_server(HOST_B, false);
        let r = Tunnel::open(&tunnel_cfg(port), ("127.0.0.1".into(), 1), Wrap::Plain, T, None);
        let Err(SshError::HostKey(info)) = r else { panic!("expected a host key error") };
        assert!(info.changed.is_some());
        assert_eq!(info.fingerprint, fingerprint(&pubkey(HOST_B_PUB)));
        assert_eq!(info.key_type, "ssh-ed25519");
        assert_eq!(logins.load(Ordering::SeqCst), 0, "no password sent");
        let text = SshError::HostKey(info).text(&tunnel_cfg(port));
        assert!(text.contains("è cambiata") && !text.contains(PASSWORD));

        // the same through known_hosts, with a non-standard port
        let dir = std::env::temp_dir().join(format!("dbnova-ssh-kh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let kh = dir.join("known_hosts");
        std::fs::write(&kh, format!("[127.0.0.1]:{port} ssh-ed25519 {HOST_A_PUB}\n")).unwrap();
        let unsaved = SshTunnel { host_key: None, ..tunnel_cfg(port) };
        let r = Tunnel::open(&unsaved, ("127.0.0.1".into(), 1), Wrap::Plain, T, Some(kh.clone()));
        assert!(matches!(r, Err(SshError::HostKey(HostKeyInfo { changed: Some(_), .. }))));
        assert_eq!(logins.load(Ordering::SeqCst), 0);

        // unknown: asked, with fingerprint and type
        std::fs::write(&kh, "").unwrap();
        let r = Tunnel::open(&unsaved, ("127.0.0.1".into(), 1), Wrap::Plain, T, Some(kh.clone()));
        let Err(SshError::HostKey(info)) = r else { panic!("expected an unknown key") };
        assert!(info.changed.is_none());
        assert_eq!(info.fingerprint, fingerprint(&pubkey(HOST_B_PUB)));

        // known_hosts with the right key (hashed form of 127.0.0.1 is not needed: plain)
        std::fs::write(&kh, format!("[127.0.0.1]:{port} ssh-ed25519 {HOST_B_PUB}\n")).unwrap();
        let db = echo_server();
        let t = Tunnel::open(&unsaved, ("127.0.0.1".into(), db), Wrap::Plain, T, Some(kh)).unwrap();
        assert_eq!(roundtrip(t.local_addr(), "ok"), "ok: ok");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stopped_ssh_server_closes_the_tunnel() {
        let (port, _l, stop) = start_server(HOST_A, false);
        let db = echo_server();
        let t = Tunnel::open(&tunnel_cfg(port), ("127.0.0.1".into(), db), Wrap::Plain, T, None).unwrap();
        assert_eq!(roundtrip(t.local_addr(), "a"), "ok: a");
        let _ = stop.send(());
        // the server's runtime is shut down: its sockets close
        let start = std::time::Instant::now();
        while t.is_alive() && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!t.is_alive(), "the SSH connection is seen as closed");
    }

    /// A database connection through the test SSH server (PostgreSQL settings).
    fn pg_through(port: u16, db_port: u16) -> ConnectionConfig {
        ConnectionConfig {
            name: "prova".into(),
            kind: DriverKind::Postgres,
            driver_id: "postgres".into(),
            host: "127.0.0.1".into(),
            port: db_port,
            user: "postgres".into(),
            ssl_mode: "disable".into(),
            connect_timeout_ms: 5000,
            ssh: tunnel_cfg(port),
            ..Default::default()
        }
    }

    #[test]
    fn connection_errors_say_which_step_failed() {
        let (port, _l, _s) = start_server(HOST_A, false);
        let closed = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        // SSH works, the database isn't there
        let e = super::super::open_checked(&pg_through(port, closed)).err().unwrap();
        assert!(e.text.starts_with("Server SSH raggiungibile, ma il database non risponde da lì"), "{}", e.text);
        assert!(e.ssh_key.is_none());
        // forwarding forbidden by the SSH server
        let (port2, _l2, _s2) = start_server(HOST_A, true);
        let e = super::super::open_checked(&pg_through(port2, closed)).err().unwrap();
        assert!(e.text.contains("AllowTcpForwarding"), "{}", e.text);
        // no SSH server
        let e = super::super::open_checked(&pg_through(closed, closed)).err().unwrap();
        assert!(e.text.starts_with("Server SSH non raggiungibile"), "{}", e.text);
        // wrong SSH password: the database isn't even tried
        let mut c = pg_through(port, closed);
        c.ssh.secret = "sbagliata".into();
        let e = super::super::open_checked(&c).err().unwrap();
        assert!(e.text.starts_with("Server SSH raggiungibile, ma l'accesso è stato rifiutato"), "{}", e.text);
        assert!(!e.text.contains("sbagliata"), "never the password in the message");
        // changed server key: the window gets it
        let mut c = pg_through(port, closed);
        c.ssh.host_key = Some(fingerprint(&pubkey(HOST_B_PUB)));
        let e = super::super::open_checked(&c).err().unwrap();
        let info = e.ssh_key.expect("the key goes to the window");
        assert_eq!(info.fingerprint, HOST_A_FP);
        assert!(info.changed.is_some());
        // the plain-words layer leaves these messages as they are
        let h = super::super::humanize(&c, &e.text, super::super::ErrWhen::Connect);
        assert_eq!(h, e.text);
    }

    /// The smallest session, to see what the tunnel adds.
    struct Dummy;
    impl super::Session for Dummy {
        fn version(&mut self) -> String {
            "prova".into()
        }
        fn ping(&mut self) -> DbResult<()> {
            Ok(())
        }
        fn children(&mut self, _: &[Seg]) -> DbResult<Vec<NodeInfo>> {
            Ok(vec![])
        }
        fn execute(&mut self, _: &str, _: usize) -> DbResult<Vec<ResultSet>> {
            Ok(vec![])
        }
        fn open_object(&mut self, _: &[Seg], _: &str, _: usize) -> DbResult<ResultSet> {
            Err("no".into())
        }
        fn kind(&self) -> DriverKind {
            DriverKind::Postgres
        }
    }

    #[test]
    fn a_closed_tunnel_reads_as_a_lost_connection() {
        let (port, _l, stop) = start_server(HOST_A, false);
        let tunnel = Tunnel::open(&tunnel_cfg(port), ("127.0.0.1".into(), echo_server()), Wrap::Plain, T, None).unwrap();
        let mut s = Tunneled { inner: Box::new(Dummy), tunnel };
        assert!(super::Session::ping(&mut s).is_ok());
        let _ = stop.send(());
        let start = std::time::Instant::now();
        while s.tunnel.is_alive() && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let e = super::Session::ping(&mut s).unwrap_err();
        assert!(super::super::is_conn_lost(&e), "the worker opens it again (tunnel included): {e}");
    }

    /// Helper run as a separate process by `other_programs_cannot_use_the_tunnel`: connects to
    /// the address in DBNOVA_TEST_CONNECT, says something and reports what came back.
    #[test]
    #[ignore]
    fn peer_helper() {
        let Ok(addr) = std::env::var("DBNOVA_TEST_CONNECT") else { return };
        let mut s = std::net::TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let _ = s.write_all(b"ciao");
        let mut b = [0u8; 64];
        let n = s.read(&mut b).unwrap_or(0);
        println!("ESITO={}", if n == 0 { "CHIUSO" } else { "RISPOSTA" });
    }

    /// The tunnel's local port only serves this process: another program connecting to it gets
    /// the connection closed, nothing goes through the SSH login; this process still works.
    #[test]
    fn other_programs_cannot_use_the_tunnel() {
        let (port, _logins, _stop) = start_server(HOST_A, false);
        let t = Tunnel::open(&tunnel_cfg(port), ("127.0.0.1".into(), echo_server()), Wrap::Plain, T, None).unwrap();
        assert_eq!(roundtrip(t.local_addr(), "ciao"), "ok: ciao", "this process");
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "db::ssh::tests::peer_helper", "--ignored", "--nocapture", "--test-threads=1"])
            .env("DBNOVA_TEST_CONNECT", t.local_addr().to_string())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("ESITO=CHIUSO"), "another process: {text}");
        assert_eq!(roundtrip(t.local_addr(), "ancora"), "ok: ancora", "this process, afterwards");
    }

    #[test]
    fn this_process_is_recognised() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let server = l.local_addr().unwrap();
        let c = std::net::TcpStream::connect(server).unwrap();
        let (_s, peer) = l.accept().unwrap();
        assert_eq!(peer, c.local_addr().unwrap());
        assert_eq!(super::super::net::peer_is_this_process(peer, server), Some(true));
        // an address no socket of this process has
        let other = std::net::SocketAddr::from(([127, 0, 0, 1], 1));
        assert_ne!(super::super::net::peer_is_this_process(other, server), Some(true));
    }

    #[test]
    fn mongodb_tls_is_done_by_the_tunnel_with_the_real_name() {
        let (port, _l, _s) = start_server(HOST_A, false);
        let der = super::super::tls::tests::sample_cert();
        let wrap = |pin: String| Wrap::Tls {
            config: Arc::new(super::super::tls::rustls_config(Some(&pin), false, "").unwrap()),
            name: super::super::tls::server_name("db.example.test").unwrap(),
        };
        // the accepted certificate: TLS done, nothing to report
        let db = super::super::tls::tests::tls_server(false);
        let t = Tunnel::open(&tunnel_cfg(port), ("127.0.0.1".into(), db), wrap(super::super::tls::fingerprint(&der)), T, None).unwrap();
        let mut s = std::net::TcpStream::connect(t.local_addr()).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut b = [0u8; 8];
        let _ = s.read(&mut b);
        assert_eq!(t.take_error(), None);
        // another certificate: a certificate error, in the words the certificate window knows
        let db = super::super::tls::tests::tls_server(false);
        let t = Tunnel::open(&tunnel_cfg(port), ("127.0.0.1".into(), db), wrap(super::super::tls::fingerprint(b"altro")), T, None).unwrap();
        let mut s = std::net::TcpStream::connect(t.local_addr()).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let _ = s.read(&mut b);
        std::thread::sleep(Duration::from_millis(100));
        let Some(ForwardError::Tls(e)) = t.take_error() else { panic!("expected a TLS error") };
        assert!(super::super::tls::is_cert_error(&t.explain(e.clone())), "{e}");
    }
}
