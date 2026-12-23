//! Log file: `dbnova.log` in the data folder (Windows `%APPDATA%\dbnova`, macOS
//! `~/Library/Application Support/dbnova`, Linux `~/.local/share/dbnova`), or in DBNOVA_DATA_DIR
//! when it's set. Tests write to `dbnova-test-log` in the temp folder.
//!
//! It holds what helps understand a problem on someone else's computer: version, system,
//! graphics backend, crashes (panics with their location), a window that can't open, and the
//! update check. Never passwords, connection strings or database contents: every line also goes
//! through `redact`, which hides credentials written in addresses (`user:pass@`) and `password=`.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

/// Above this size the log is cut at start…
const MAX_BYTES: u64 = 1024 * 1024;
/// …keeping only its last part.
const KEEP_BYTES: usize = 200 * 1024;

static LOCK: Mutex<()> = Mutex::new(());

pub fn dir() -> PathBuf {
    // tests never write to the person's log
    if cfg!(test) {
        return std::env::temp_dir().join("dbnova-test-log");
    }
    // DBNOVA_DATA_DIR: the same separate folder as settings and passwords (tests, portable copies)
    match std::env::var_os("DBNOVA_DATA_DIR").filter(|v| !v.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("dbnova"),
    }
}

pub fn path() -> PathBuf {
    dir().join("dbnova.log")
}

/// Hides credentials: `scheme://user:pass@host` → `scheme://***@host`, `password=x` →
/// `password=***` (also `Pwd=`, `sslpassword=`, `token=`, `secret=`, `apikey=`, `passphrase=`…,
/// and the JSON form `"password": "x"`), `Bearer x` → `Bearer ***`.
pub fn redact(s: &str) -> String {
    redact_bearer(&redact_pairs(&redact_uris(s)))
}

/// `scheme://user:pass@host…` → `scheme://***@host…` (the user is hidden too).
fn redact_uris(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("://") {
        out.push_str(&rest[..i + 3]);
        rest = &rest[i + 3..];
        let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`')).unwrap_or(rest.len());
        let part = &rest[..end];
        if let Some(at) = part.rfind('@') {
            // an '@' after the first '/' is part of a path (https://host/a@b), unless what comes
            // before that '/' looks like user:password (a password with '/' in it)
            let slash = part.find('/');
            let credentials = match slash {
                Some(sl) => at < sl || part[..sl].contains(':'),
                None => true,
            };
            if credentials {
                out.push_str("***");
                rest = &rest[at..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Names of settings whose value is a secret (compared without case, as part of the key:
/// `sslpassword`, `access_token`, `client_secret` are caught too).
pub(crate) fn secret_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    matches!(k.as_str(), "pass" | "pw" | "key")
        || ["password", "passwd", "pwd", "passphrase", "token", "secret", "apikey", "api_key", "api-key", "accesskey", "access_key", "accountkey", "privatekey", "private_key", "credential"]
            .iter()
            .any(|w| k.contains(w))
}

/// `key=value` (ADO, libpq, URL query) and `"key": "value"` (JSON) with a secret key.
pub(crate) fn redact_pairs(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut copied = 0;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'=' || c == b':' {
            // the key in front: spaces and one closing quote may stand between
            let mut k_end = i;
            while k_end > 0 && b[k_end - 1] == b' ' {
                k_end -= 1;
            }
            let quoted = k_end > 0 && matches!(b[k_end - 1], b'"' | b'\'');
            if quoted {
                k_end -= 1;
            }
            let mut k_start = k_end;
            while k_start > 0 && (b[k_start - 1].is_ascii_alphanumeric() || matches!(b[k_start - 1], b'_' | b'-')) {
                k_start -= 1;
            }
            // `key: value` without quotes is ordinary text ("Password: 2 spostate"), not a setting
            if k_start < k_end && (c == b'=' || quoted) && secret_key(&s[k_start..k_end]) {
                let mut v = i + 1;
                while v < b.len() && b[v] == b' ' {
                    v += 1;
                }
                let (vs, ve) = if v < b.len() && matches!(b[v], b'"' | b'\'') {
                    let q = b[v];
                    let mut e = v + 1;
                    while e < b.len() && b[e] != q {
                        e += if b[e] == b'\\' { 2 } else { 1 };
                    }
                    (v + 1, e.min(b.len()))
                } else {
                    let mut e = v;
                    while e < b.len() && !matches!(b[e], b';' | b' ' | b'&' | b',' | b'\n' | b'\r' | b'\t' | b'}' | b')' | b']' | b'"' | b'\'') {
                        e += 1;
                    }
                    (v, e)
                };
                if ve > vs {
                    out.push_str(&s[copied..vs]);
                    out.push_str("***");
                    copied = ve;
                    i = ve;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.push_str(&s[copied..]);
    out
}

/// `Bearer abc…` (HTTP authorisation) → `Bearer ***`.
fn redact_bearer(s: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut copied = 0;
    let mut from = 0;
    while let Some(n) = lower[from..].find("bearer ") {
        let start = from + n + "bearer ".len();
        let left_ok = from + n == 0 || !lower.as_bytes()[from + n - 1].is_ascii_alphanumeric();
        let end = s[start..].find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';')).map(|e| start + e).unwrap_or(s.len());
        if left_ok && end > start {
            out.push_str(&s[copied..start]);
            out.push_str("***");
            copied = end;
        }
        from = start;
    }
    out.push_str(&s[copied..]);
    out
}

/// A crash message may quote program data between backticks (a piece of a query in a string
/// slicing error): that part is left out. Short names of code (`Option::unwrap()`, `None`) stay.
fn hide_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut parts = s.split('`');
    if let Some(first) = parts.next() {
        out.push_str(first);
    }
    let mut inside = true;
    for part in parts {
        out.push('`');
        let data = inside && (part.chars().any(char::is_whitespace) || part.chars().count() > 40);
        out.push_str(if data { "…" } else { part });
        inside = !inside;
    }
    out
}

/// The last `keep` bytes of `text`, starting at a full line.
fn tail(text: &[u8], keep: usize) -> &[u8] {
    if text.len() <= keep {
        return text;
    }
    let cut = &text[text.len() - keep..];
    match cut.iter().position(|&b| b == b'\n') {
        Some(n) => &cut[n + 1..],
        None => cut,
    }
}

/// Appends one line, with date and time.
pub fn write(msg: &str) {
    let _guard = LOCK.lock();
    let line = format!("{} {}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), redact(msg));
    let open = || std::fs::OpenOptions::new().create(true).append(true).open(path());
    // the folder is made by `init`; without it (tests, a folder removed meanwhile) it's made here
    let file = open().or_else(|_| {
        let _ = std::fs::create_dir_all(dir());
        open()
    });
    if let Ok(mut f) = file {
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn os_description() -> String {
    let base = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
    let detail: Option<String> = {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            std::process::Command::new("cmd")
                .args(["/C", "ver"])
                .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        }
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("sw_vers").arg("-productVersion").output().ok().map(|o| format!("macOS {}", String::from_utf8_lossy(&o.stdout).trim()))
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            std::fs::read_to_string("/etc/os-release")
                .ok()
                .and_then(|t| t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string())))
        }
    };
    match detail.filter(|d| !d.is_empty()) {
        Some(d) => format!("{base} ({d})"),
        None => base,
    }
}

/// At start: makes the folder, trims a log grown past 1 MB, writes the header and installs the
/// panic hook.
pub fn init() {
    let _ = std::fs::create_dir_all(dir());
    let p = path();
    if std::fs::metadata(&p).map(|m| m.len() > MAX_BYTES).unwrap_or(false) {
        if let Ok(bytes) = std::fs::read(&p) {
            let _ = std::fs::write(&p, tail(&bytes, KEEP_BYTES));
        }
    }
    write(&format!("===== Dbnova {} avviato · {}", env!("CARGO_PKG_VERSION"), os_description()));
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(messaggio non testuale)".into()); // i18n:ok (log)
        let short: String = hide_quoted(&msg).chars().take(500).collect();
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_else(|| "?".into());
        let thread = std::thread::current().name().unwrap_or("senza nome").to_string(); // i18n:ok (log)
        write(&format!("PANIC nel thread «{thread}» in {place}: {short}")); // i18n:ok (log)
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_credentials() {
        assert_eq!(redact("mongodb://ann:s3cret@db1:27017/x?a=1"), "mongodb://***@db1:27017/x?a=1");
        assert_eq!(redact("errore su postgres://u:p@h/db e altro"), "errore su postgres://***@h/db e altro");
        assert_eq!(redact("https://github.com/x/latest.json"), "https://github.com/x/latest.json");
        assert_eq!(redact("Server=h;User Id=sa;Password=Ab;c;Pwd=x"), "Server=h;User Id=sa;Password=***;c;Pwd=***");
        assert_eq!(redact("nessuna password qui, èàù"), "nessuna password qui, èàù");
    }

    #[test]
    fn hides_credentials_in_uris() {
        assert_eq!(redact("mongodb+srv://ann:p4ss@cluster0.x.net/db"), "mongodb+srv://***@cluster0.x.net/db");
        assert_eq!(redact("mysql://root:segreta@10.0.0.5:3306/shop"), "mysql://***@10.0.0.5:3306/shop");
        assert_eq!(redact("mongodb://u:a@b@h1,h2/?replicaSet=rs"), "mongodb://***@h1,h2/?replicaSet=rs");
        // a password with '/' in it, not encoded
        assert_eq!(redact("postgres://u:pa/ss@h/db"), "postgres://***@h/db");
        // only the user name: hidden as well
        assert_eq!(redact("\"mongodb://ann@h:27017\""), "\"mongodb://***@h:27017\"");
        // '@' in a path is not a credential
        assert_eq!(redact("https://host/a@b"), "https://host/a@b");
        assert!(!redact("errore: mysql://root:segreta@h e mongodb://a:b@c").contains("segreta"));
    }

    #[test]
    fn hides_secret_settings() {
        assert_eq!(redact("Server=h;Password=\"a b;c\";X=1"), "Server=h;Password=\"***\";X=1");
        assert_eq!(redact("host=h sslpassword=x user=u"), "host=h sslpassword=*** user=u");
        assert_eq!(redact("?access_token=abc&x=1&apiKey=k"), "?access_token=***&x=1&apiKey=***");
        assert_eq!(redact("Passphrase = segreta"), "Passphrase = ***");
        assert_eq!(redact(r#"{"user":"u","password":"s3","client_secret": "z"}"#), r#"{"user":"u","password":"***","client_secret": "***"}"#);
        assert_eq!(redact("Authorization: Bearer eyJabc.def"), "Authorization: Bearer ***");
        // ordinary sentences stay as they are
        assert_eq!(redact("Password: 2 spostate in X"), "Password: 2 spostate in X");
        assert_eq!(redact("sslmode=require authSource=admin"), "sslmode=require authSource=admin");
    }

    #[test]
    fn hides_data_quoted_in_crashes() {
        assert_eq!(hide_quoted("called `Option::unwrap()` on a `None` value"), "called `Option::unwrap()` on a `None` value");
        assert_eq!(hide_quoted("byte index 3 is not a char boundary of `SELECT * FROM clienti`"), "byte index 3 is not a char boundary of `…`");
    }

    #[test]
    fn keeps_the_end_from_a_whole_line() {
        let text = b"aaaa\nbbbb\ncccc\n";
        assert_eq!(tail(text, 100), text);
        assert_eq!(tail(text, 7), b"cccc\n");
    }
}
