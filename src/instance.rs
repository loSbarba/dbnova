//! One Dbnova per data folder. Two copies on the same folder would overwrite each other's
//! connections.json, session.json, snippets.json and history.db, so a second start hands its
//! request (bring the window to the front, open these files) to the one already open and exits.
//!
//! The channel is named after the data folder actually used (DBNOVA_DATA_DIR included) and the
//! user, so a copy with another folder (preview, tests) starts on its own:
//! - Windows: a named pipe `\\.\pipe\dbnova-<key>`. The first instance is created with
//!   FILE_FLAG_FIRST_PIPE_INSTANCE (only one process can own the name), its DACL lets in only the
//!   user's SID, remote clients are refused, and each end checks the user of the process at the
//!   other end. The name disappears with the process, crash included.
//! - macOS / Linux: a Unix socket (mode 0600) in `$XDG_RUNTIME_DIR` or the user's temporary
//!   folder; the other end's user is checked (SO_PEERCRED / getpeereid). The socket file can be
//!   left behind by a crash: only the holder of the `flock` next to it (released by the system
//!   when a process ends, however it ends) removes it and listens.
//!
//! The request is one JSON line (`{"v":1,"files":[…]}`, absolute paths); the answer is `ok`, or
//! `closing` while the open instance is exiting (the new one then waits and starts itself).

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Largest request accepted (a list of file paths).
const MAX_REQUEST: u64 = 1 << 20;
/// How long a second start waits for an instance that is closing, or starting at the same moment.
const WAIT: Duration = Duration::from_secs(15);

/// What a start should do.
pub enum Start {
    /// This is the instance for the folder: it opens the window and listens.
    Primary(Instance),
    /// The instance already open has the request: this process exits.
    HandedOver,
    /// The channel can't be used (reason in the log): this process starts on its own.
    Alone,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
struct Msg {
    v: u32,
    #[serde(default)]
    files: Vec<PathBuf>,
}

struct Shared {
    closing: AtomicBool,
    ctx: Mutex<Option<egui::Context>>,
    tx: Mutex<Sender<Vec<PathBuf>>>,
}

impl Shared {
    fn deliver(&self, files: Vec<PathBuf>) {
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(files);
        }
        if let Some(ctx) = self.ctx.lock().ok().and_then(|c| c.clone()) {
            ctx.request_repaint();
        }
    }
}

/// The open instance's side: the requests of later starts.
pub struct Instance {
    rx: Receiver<Vec<PathBuf>>,
    shared: Arc<Shared>,
}

impl Instance {
    /// The window exists: requests wake it from now on (also those that came before).
    pub fn attach(&self, ctx: &egui::Context) {
        if let Ok(mut c) = self.shared.ctx.lock() {
            *c = Some(ctx.clone());
        }
        ctx.request_repaint();
    }

    /// The requests arrived since the last call: each one is "come to the front" plus the files
    /// to open (maybe none).
    pub fn take(&self) -> Vec<Vec<PathBuf>> {
        self.rx.try_iter().collect()
    }

    /// The app is exiting: later starts wait for this process to end and then start themselves.
    pub fn closing(&self) {
        self.shared.closing.store(true, Ordering::SeqCst);
    }
}

/// The channel's name for `dir` (the data folder) and the current user: the first 16 hex digits
/// of a SHA-256. Windows and macOS compare folder names regardless of case.
fn key(dir: &Path, user: &str) -> String {
    use sha2::{Digest, Sha256};
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf()));
    let mut text = dir.to_string_lossy().to_string();
    while text.len() > 1 && (text.ends_with('/') || text.ends_with('\\')) {
        text.pop();
    }
    if cfg!(any(target_os = "windows", target_os = "macos")) {
        text = text.to_lowercase();
    }
    let digest = Sha256::digest(format!("dbnova\0{user}\0{text}").as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Files to open from the command line: `.sql` and `.dbnova`, made absolute against this
/// process's working folder (the open instance has another one).
pub fn files_from_args(args: &[String]) -> Vec<PathBuf> {
    args.iter()
        .filter(|a| !a.starts_with('-'))
        .map(PathBuf::from)
        .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("sql") || e.eq_ignore_ascii_case("dbnova")))
        .map(|p| std::path::absolute(&p).unwrap_or(p))
        .collect()
}

/// Becomes the instance for `dir`, or hands `files` to the one already open.
pub fn start(dir: &Path, files: &[PathBuf]) -> Start {
    let Some(user) = sys::user_id() else {
        crate::applog::write("Istanza singola: utente corrente non leggibile, Dbnova parte senza controllo");
        return Start::Alone;
    };
    let key = key(dir, &user);
    let msg = Msg { v: 1, files: files.to_vec() };
    let line = match serde_json::to_string(&msg) {
        Ok(l) => l + "\n",
        Err(_) => serde_json::to_string(&Msg { v: 1, files: vec![] }).unwrap_or_default() + "\n",
    };
    let deadline = Instant::now() + WAIT;
    let mut waited = false;
    loop {
        match sys::send(&key, &user, line.as_bytes()) {
            Sent::Done => {
                crate::applog::write(&format!("Istanza singola: Dbnova è già aperto su questa cartella dati, gli passo la richiesta ({} file)", files.len()));
                return Start::HandedOver;
            }
            Sent::Closing | Sent::Busy => waited = true,
            Sent::NoServer => match sys::listen(&key, &user) {
                Ok(server) => {
                    if waited {
                        crate::applog::write("Istanza singola: l'istanza precedente si è chiusa, parto io");
                    }
                    let (tx, rx) = channel();
                    let shared = Arc::new(Shared { closing: AtomicBool::new(false), ctx: Mutex::new(None), tx: Mutex::new(tx) });
                    let s = shared.clone();
                    let spawned = std::thread::Builder::new().name("istanza".into()).spawn(move || server.serve(s));
                    if let Err(e) = spawned {
                        crate::applog::write(&format!("Istanza singola: thread non avviato ({e}), Dbnova parte senza controllo"));
                        return Start::Alone;
                    }
                    return Start::Primary(Instance { rx, shared });
                }
                // another start is taking the name right now
                Err(Listen::Taken) => waited = true,
                Err(Listen::Failed(e)) => {
                    crate::applog::write(&format!("Istanza singola: canale non disponibile ({e}), Dbnova parte senza controllo"));
                    return Start::Alone;
                }
            },
            Sent::Refused(e) => {
                crate::applog::write(&format!("Istanza singola: canale rifiutato ({e}), Dbnova parte senza controllo"));
                return Start::Alone;
            }
        }
        if Instant::now() >= deadline {
            crate::applog::write("Istanza singola: l'istanza aperta non risponde, Dbnova parte senza controllo");
            return Start::Alone;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

enum Sent {
    /// the open instance has the request
    Done,
    /// the open instance is exiting
    Closing,
    /// nobody listens on the name
    NoServer,
    /// someone listens but can't take it right now (retry)
    Busy,
    /// the name is someone else's (another user), or the channel failed
    Refused(String),
}

enum Listen {
    /// another process owns the name (or is taking it)
    Taken,
    Failed(String),
}

/// The client's side of one exchange, on an already open and checked connection.
fn exchange(mut conn: impl Read + Write, line: &[u8]) -> Sent {
    if let Err(e) = conn.write_all(line).and_then(|_| conn.flush()) {
        return Sent::Refused(format!("scrittura: {e}")); // i18n:ok (log)
    }
    let mut answer = String::new();
    match BufReader::new(conn.take(64)).read_line(&mut answer) {
        Ok(_) if answer.trim() == "ok" => Sent::Done,
        Ok(_) if answer.trim() == "closing" => Sent::Closing,
        Ok(_) => Sent::Refused(format!("risposta inattesa {:?}", answer.trim())),
        Err(e) => Sent::Refused(format!("lettura: {e}")), // i18n:ok (log)
    }
}

/// The server's side of one exchange: reads the request, answers, hands the files to the app.
fn answer(conn: impl Read + Write, shared: &Shared) {
    let mut reader = BufReader::new(conn.take(MAX_REQUEST));
    let mut line = String::new();
    // nothing written (e.g. a program that only lists the pipes): nothing to answer
    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
        return;
    }
    let mut conn = reader.into_inner().into_inner();
    let closing = shared.closing.load(Ordering::SeqCst);
    let msg = serde_json::from_str::<Msg>(line.trim());
    let reply: &[u8] = if closing {
        b"closing\n"
    } else if msg.is_ok() {
        b"ok\n"
    } else {
        b"error\n"
    };
    let _ = conn.write_all(reply).and_then(|_| conn.flush());
    match msg {
        Ok(m) if !closing => {
            // only absolute paths (a new start sends them so): the open instance has another
            // working folder
            let files: Vec<PathBuf> = m.files.into_iter().filter(|p| p.is_absolute()).collect();
            crate::applog::write(&format!("Istanza singola: richiesta da un nuovo avvio ({} file)", files.len()));
            shared.deliver(files);
        }
        Ok(_) => {}
        Err(_) => crate::applog::write("Istanza singola: richiesta non valida ignorata"),
    }
}

// ------------------------------------------------------------------------------------ Windows

#[cfg(target_os = "windows")]
mod sys {
    use super::{Listen, Sent, Shared, answer, exchange};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use std::sync::Arc;
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree};
    use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
    use windows_sys::Win32::Security::{GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, FlushFileBuffers, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT};
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
        PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};

    const ERROR_FILE_NOT_FOUND: i32 = 2;
    const ERROR_PIPE_BUSY: i32 = 231;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn pipe_name(key: &str) -> String {
        format!(r"\\.\pipe\dbnova-{key}")
    }

    /// The SID (S-1-5-21-…) of the user this process runs as.
    pub fn user_id() -> Option<String> {
        unsafe { sid_of(GetCurrentProcess()) }
    }

    unsafe fn sid_of(process: HANDLE) -> Option<String> {
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
                return None;
            }
            let mut len = 0u32;
            GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut len);
            let mut buf = vec![0u64; (len as usize).div_ceil(8) + 1];
            let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut len);
            CloseHandle(token);
            if ok == 0 {
                return None;
            }
            let user = &*(buf.as_ptr() as *const TOKEN_USER);
            let mut s: *mut u16 = std::ptr::null_mut();
            if ConvertSidToStringSidW(user.User.Sid, &mut s) == 0 || s.is_null() {
                return None;
            }
            let n = (0..).take_while(|&i| *s.add(i) != 0).count();
            let out = String::from_utf16_lossy(std::slice::from_raw_parts(s, n));
            LocalFree(s.cast());
            Some(out)
        }
    }

    /// The user of another process; None when the system doesn't say (e.g. one started as
    /// administrator): the pipe's DACL still lets in only this user.
    fn sid_of_pid(pid: u32) -> Option<String> {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let r = sid_of(h);
            CloseHandle(h);
            r
        }
    }

    pub fn send(key: &str, user: &str, line: &[u8]) -> Sent {
        let conn = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            // the open instance can't act as this process with the connection
            .security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
            .open(pipe_name(key));
        let conn = match conn {
            Ok(c) => c,
            Err(e) if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND) => return Sent::NoServer,
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => return Sent::Busy,
            Err(e) => return Sent::Refused(e.to_string()),
        };
        let mut pid = 0u32;
        if unsafe { GetNamedPipeServerProcessId(conn.as_raw_handle() as HANDLE, &mut pid) } == 0 {
            return Sent::Refused("processo del canale non leggibile".into()); // i18n:ok (log)
        }
        if sid_of_pid(pid).is_some_and(|s| s != user) {
            return Sent::Refused("il canale è di un altro utente".into()); // i18n:ok (log)
        }
        // the open instance may bring its window to the front (this process got the click)
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(pid) };
        exchange(conn, line)
    }

    /// A security descriptor that lets in only `user` (freed with the process).
    fn only_user(user: &str) -> Result<PSECURITY_DESCRIPTOR, String> {
        let sddl = wide(&format!("D:P(A;;GA;;;{user})"));
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut()) } == 0 {
            return Err(format!("descrittore di sicurezza non creato ({})", std::io::Error::last_os_error())); // i18n:ok (log)
        }
        Ok(sd)
    }

    fn create(name: &[u16], sd: PSECURITY_DESCRIPTOR, first: bool) -> Result<HANDLE, u32> {
        let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
        let open = PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
        let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        let h = unsafe { CreateNamedPipeW(name.as_ptr(), open, mode, PIPE_UNLIMITED_INSTANCES, 4096, 4096, 0, &sa) };
        if h == INVALID_HANDLE_VALUE { Err(unsafe { GetLastError() }) } else { Ok(h) }
    }

    pub struct Server {
        name: Vec<u16>,
        sd: usize,
        user: String,
        first: usize,
    }

    pub fn listen(key: &str, user: &str) -> Result<Server, Listen> {
        let name = wide(&pipe_name(key));
        let sd = only_user(user).map_err(Listen::Failed)?;
        match create(&name, sd, true) {
            Ok(h) => Ok(Server { name, sd: sd as usize, user: user.to_string(), first: h as usize }),
            Err(e) => {
                unsafe { LocalFree(sd) };
                if e == ERROR_ACCESS_DENIED { Err(Listen::Taken) } else { Err(Listen::Failed(std::io::Error::from_raw_os_error(e as i32).to_string())) }
            }
        }
    }

    impl Server {
        /// Waits for clients for as long as the process lives; there is always one instance of
        /// the pipe open, so the name never goes free in between.
        pub fn serve(self, shared: Arc<Shared>) {
            let sd = self.sd as PSECURITY_DESCRIPTOR;
            let mut h = self.first as HANDLE;
            loop {
                let ok = unsafe { ConnectNamedPipe(h, std::ptr::null_mut()) } != 0 || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
                // the next instance before this one is handled
                let next = loop {
                    match create(&self.name, sd, false) {
                        Ok(n) => break n,
                        Err(e) => {
                            crate::applog::write(&format!("Istanza singola: nuova istanza del canale non creata ({})", std::io::Error::from_raw_os_error(e as i32)));
                            std::thread::sleep(std::time::Duration::from_secs(1));
                        }
                    }
                };
                if ok {
                    let mut pid = 0u32;
                    let known = unsafe { GetNamedPipeClientProcessId(h, &mut pid) } != 0;
                    if known && sid_of_pid(pid).is_some_and(|s| s != self.user) {
                        crate::applog::write("Istanza singola: richiesta di un altro utente rifiutata");
                        unsafe { CloseHandle(h) };
                    } else {
                        let conn = unsafe { std::fs::File::from_raw_handle(h as _) };
                        let shared = shared.clone();
                        // one thread per request: a client that never writes holds only its own
                        let _ = std::thread::Builder::new().name("istanza-richiesta".into()).spawn(move || {
                            let raw = conn.as_raw_handle() as HANDLE;
                            answer(&conn, &shared);
                            // the answer reaches the client before the handle closes
                            unsafe { FlushFileBuffers(raw) };
                        });
                    }
                } else {
                    unsafe { CloseHandle(h) };
                }
                h = next;
            }
        }
    }
}

// -------------------------------------------------------------------------------- macOS / Linux

#[cfg(unix)]
mod sys {
    use super::{Listen, Sent, Shared, answer, exchange};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Duration;

    pub fn user_id() -> Option<String> {
        Some(unsafe { libc::geteuid() }.to_string())
    }

    fn me() -> u32 {
        unsafe { libc::geteuid() }
    }

    /// Linux: the session's private folder ($XDG_RUNTIME_DIR, only this user's); otherwise (and
    /// on macOS, where it is already per user) the temporary folder.
    fn folder() -> PathBuf {
        #[cfg(target_os = "linux")]
        if let Some(d) = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()).map(PathBuf::from) {
            if std::fs::metadata(&d).is_ok_and(|m| m.is_dir() && m.uid() == me()) {
                return d;
            }
        }
        std::env::temp_dir()
    }

    fn paths(key: &str) -> (PathBuf, PathBuf) {
        let d = folder();
        (d.join(format!("dbnova-{key}.sock")), d.join(format!("dbnova-{key}.lock")))
    }

    /// The user at the other end of a Unix socket.
    fn peer_uid(s: &impl AsRawFd) -> Option<u32> {
        #[cfg(target_os = "linux")]
        unsafe {
            let mut c: libc::ucred = std::mem::zeroed();
            let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
            if libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&mut c as *mut libc::ucred).cast(), &mut len) == 0 {
                return Some(c.uid);
            }
            None
        }
        #[cfg(not(target_os = "linux"))]
        unsafe {
            let (mut uid, mut gid) = (0, 0);
            if libc::getpeereid(s.as_raw_fd(), &mut uid, &mut gid) == 0 {
                return Some(uid);
            }
            None
        }
    }

    pub fn send(key: &str, _user: &str, line: &[u8]) -> Sent {
        let (sock, _) = paths(key);
        let conn = match UnixStream::connect(&sock) {
            Ok(c) => c,
            // no file, or a file left by an instance that has ended
            Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused) => return Sent::NoServer,
            Err(e) => return Sent::Refused(e.to_string()),
        };
        if peer_uid(&conn) != Some(me()) {
            return Sent::Refused("il canale è di un altro utente".into()); // i18n:ok (log)
        }
        let _ = conn.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = conn.set_write_timeout(Some(Duration::from_secs(5)));
        exchange(conn, line)
    }

    pub struct Server {
        listener: UnixListener,
        /// held (and locked) for as long as the process lives
        _lock: std::fs::File,
    }

    pub fn listen(key: &str, _user: &str) -> Result<Server, Listen> {
        let (sock, lock) = paths(key);
        if sock.as_os_str().len() > 100 {
            return Err(Listen::Failed(format!("percorso del socket troppo lungo ({})", sock.display()))); // i18n:ok (log)
        }
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&lock)
            .map_err(|e| Listen::Failed(format!("{}: {e}", lock.display())))?;
        if file.metadata().map(|m| m.uid()).ok() != Some(me()) {
            return Err(Listen::Failed(format!("{} è di un altro utente", lock.display()))); // i18n:ok (log)
        }
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let e = std::io::Error::last_os_error();
            return if e.kind() == std::io::ErrorKind::WouldBlock { Err(Listen::Taken) } else { Err(Listen::Failed(format!("flock: {e}"))) };
        }
        // with the lock, a socket file still there belongs to an instance that has ended
        if let Ok(m) = std::fs::symlink_metadata(&sock) {
            if !(m.file_type().is_socket() && m.uid() == me()) {
                return Err(Listen::Failed(format!("{} non è un socket di Dbnova", sock.display()))); // i18n:ok (log)
            }
            std::fs::remove_file(&sock).map_err(|e| Listen::Failed(format!("{}: {e}", sock.display())))?;
        }
        let listener = UnixListener::bind(&sock).map_err(|e| Listen::Failed(format!("{}: {e}", sock.display())))?;
        let _ = std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o600));
        Ok(Server { listener, _lock: file })
    }

    impl Server {
        pub fn serve(self, shared: Arc<Shared>) {
            for conn in self.listener.incoming() {
                let Ok(conn) = conn else { continue };
                if peer_uid(&conn) != Some(me()) {
                    crate::applog::write("Istanza singola: richiesta di un altro utente rifiutata");
                    continue;
                }
                let _ = conn.set_read_timeout(Some(Duration::from_secs(5)));
                let _ = conn.set_write_timeout(Some(Duration::from_secs(5)));
                let shared = shared.clone();
                let _ = std::thread::Builder::new().name("istanza-richiesta".into()).spawn(move || answer(&conn, &shared));
            }
        }
    }
}

#[cfg(not(any(target_os = "windows", unix)))]
mod sys {
    use super::{Listen, Sent, Shared};
    use std::sync::Arc;
    pub fn user_id() -> Option<String> {
        None
    }
    pub fn send(_: &str, _: &str, _: &[u8]) -> Sent {
        Sent::NoServer
    }
    pub struct Server;
    pub fn listen(_: &str, _: &str) -> Result<Server, Listen> {
        Err(Listen::Failed("sistema non supportato".into())) // i18n:ok (log)
    }
    impl Server {
        pub fn serve(self, _: Arc<Shared>) {}
    }
}

/// The open instance's window to the front (Windows: also when minimized). Called on the
/// window's thread, by `App::logic`.
#[cfg(target_os = "windows")]
pub fn raise_window(frame: &eframe::Frame) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow};
    let Ok(h) = frame.window_handle() else { return false };
    let RawWindowHandle::Win32(w) = h.as_raw() else { return false };
    let hwnd = w.hwnd.get() as windows_sys::Win32::Foundation::HWND;
    unsafe {
        ShowWindow(hwnd, if IsIconic(hwnd) != 0 { SW_RESTORE } else { SW_SHOW });
        SetForegroundWindow(hwnd);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("dbnova-istanza-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_key_follows_folder_and_user() {
        let a = temp("chiave-a");
        let b = temp("chiave-b");
        assert_eq!(key(&a, "u1"), key(&a, "u1"));
        assert_eq!(key(&a, "u1").len(), 16);
        assert_ne!(key(&a, "u1"), key(&b, "u1"), "another data folder: another instance");
        assert_ne!(key(&a, "u1"), key(&a, "u2"), "another user: another name");
        // the same folder written another way
        let mut slash = a.clone().into_os_string();
        slash.push(std::path::MAIN_SEPARATOR_STR);
        assert_eq!(key(Path::new(&slash), "u1"), key(&a, "u1"));
        assert_eq!(key(&a.join("..").join(a.file_name().unwrap()), "u1"), key(&a, "u1"));
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        assert_eq!(key(Path::new(&a.to_string_lossy().to_uppercase()), "u1"), key(&a, "u1"));
    }

    #[test]
    fn files_from_the_command_line() {
        let args = ["--demo".to_string(), "x".into(), "script.SQL".into(), "team.dbnova".into(), "note.txt".into(), "-name".into()];
        let files = files_from_args(&args);
        assert_eq!(files.len(), 2);
        assert!(files.iter().all(|f| f.is_absolute()));
        assert!(files[0].ends_with("script.SQL") && files[1].ends_with("team.dbnova"));
    }

    #[test]
    fn a_second_start_hands_over_its_files() {
        let dir = temp("consegna");
        let Start::Primary(inst) = start(&dir, &[]) else { panic!("the first start owns the folder") };
        let f = dir.join("prova.sql");
        assert!(matches!(start(&dir, std::slice::from_ref(&f)), Start::HandedOver));
        assert!(matches!(start(&dir, &[]), Start::HandedOver));
        let mut got = Vec::new();
        for _ in 0..50 {
            got.extend(inst.take());
            if got.len() == 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(got, vec![vec![f], vec![]]);
        // another data folder: an instance of its own
        let other = temp("consegna-altra");
        assert!(matches!(start(&other, &[]), Start::Primary(_)));
    }

    #[test]
    fn a_closing_instance_is_not_handed_anything() {
        let dir = temp("chiusura");
        let Start::Primary(inst) = start(&dir, &[]) else { panic!() };
        inst.closing();
        let user = sys::user_id().unwrap();
        let line = serde_json::to_string(&Msg { v: 1, files: vec![] }).unwrap() + "\n";
        assert!(matches!(sys::send(&key(&dir, &user), &user, line.as_bytes()), Sent::Closing));
        assert!(inst.take().is_empty());
    }

    #[test]
    fn a_bad_request_is_ignored() {
        let dir = temp("richiesta-errata");
        let Start::Primary(inst) = start(&dir, &[]) else { panic!() };
        let user = sys::user_id().unwrap();
        assert!(matches!(sys::send(&key(&dir, &user), &user, b"{non json\n"), Sent::Refused(_)));
        // relative paths are dropped
        let line = r#"{"v":1,"files":["relativo.sql"]}"#.to_string() + "\n";
        assert!(matches!(sys::send(&key(&dir, &user), &user, line.as_bytes()), Sent::Done));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(inst.take(), vec![Vec::<PathBuf>::new()]);
    }

    /// Run by the tests below as another process: takes the folder in DBNOVA_TEST_INSTANCE, says
    /// so, and then either ends abruptly (as in a crash) or waits to be killed.
    #[test]
    #[ignore]
    fn instance_helper() {
        let Ok(dir) = std::env::var("DBNOVA_TEST_INSTANCE") else { return };
        match start(Path::new(&dir), &[]) {
            Start::Primary(inst) => {
                println!("ESITO=PRIMA");
                let _ = std::io::stdout().flush();
                if std::env::var("DBNOVA_TEST_INSTANCE_WAIT").is_ok() {
                    // stays open until the parent kills it; what it receives goes on stdout
                    loop {
                        for files in inst.take() {
                            println!("RICEVUTO={}", files.len());
                            let _ = std::io::stdout().flush();
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                }
                // no clean-up at all, as when the program crashes
                std::process::exit(0);
            }
            Start::HandedOver => println!("ESITO=CONSEGNATO"),
            Start::Alone => println!("ESITO=SOLO"),
        }
    }

    fn helper(dir: &Path, wait: bool) -> std::process::Command {
        let mut c = std::process::Command::new(std::env::current_exe().unwrap());
        c.args(["--exact", "instance::tests::instance_helper", "--ignored", "--nocapture", "--test-threads=1"]).env("DBNOVA_TEST_INSTANCE", dir);
        if wait {
            c.env("DBNOVA_TEST_INSTANCE_WAIT", "1");
        }
        c
    }

    #[test]
    fn another_process_hands_over_to_the_open_one() {
        let dir = temp("processi");
        let Start::Primary(inst) = start(&dir, &[]) else { panic!() };
        let out = helper(&dir, false).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("ESITO=CONSEGNATO"), "another process: {text}");
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(inst.take().len(), 1);
    }

    #[test]
    fn nothing_is_left_hanging_by_a_crash() {
        let dir = temp("crash");
        // a process that takes the folder and ends without any clean-up
        let out = helper(&dir, false).output().unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("ESITO=PRIMA"));
        let t = Instant::now();
        assert!(matches!(start(&dir, &[]), Start::Primary(_)), "after a crash the folder is free again");
        assert!(t.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn a_killed_instance_frees_the_folder() {
        let dir = temp("ucciso");
        let mut child = helper(&dir, true).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        while !line.contains("ESITO=") {
            line.clear();
            if out.read_line(&mut line).unwrap() == 0 {
                break;
            }
        }
        assert!(line.contains("ESITO=PRIMA"), "{line}");
        // the open one is another process: this start hands over to it
        assert!(matches!(start(&dir, &[dir.join("a.sql")]), Start::HandedOver));
        line.clear();
        while !line.contains("RICEVUTO=") {
            line.clear();
            if out.read_line(&mut line).unwrap() == 0 {
                break;
            }
        }
        assert!(line.contains("RICEVUTO=1"), "{line}");
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(matches!(start(&dir, &[]), Start::Primary(_)), "the killed instance left nothing behind");
    }
}
