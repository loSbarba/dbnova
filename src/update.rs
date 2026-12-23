//! Self-update. At start the program downloads a small `latest.json` from `MANIFEST_URL`,
//! compares the version with its own and, if newer, says so. On Windows it then downloads the
//! installer and runs it; on macOS and Linux it opens the download for that system in the browser.
//!
//! latest.json (the first-level fields are what Windows copies already installed read: keep them):
//!   { "version": "0.4.0",
//!     "url": "https://.../Dbnova-Setup-0.4.0.exe",
//!     "sha256": "<hex of the Windows installer>",
//!     "notes": "what's new, in Italian (optional)",
//!     "notes_en": "the same in English (optional; read since 0.9.0)",
//!     "platforms": {                      (optional; any key may be missing)
//!       "windows-x64": { "url": "...", "sha256": "..." },
//!       "macos-arm64": { "url": "...", "sha256": "..." },
//!       "macos-x64":   { "url": "...", "sha256": "..." },
//!       "linux-x64":   { "url": "...", "sha256": "..." },       (.tar.gz)
//!       "linux-x64-deb": { "url": "...", "sha256": "..." } } }   (.deb)
//!
//! On Linux a copy installed from the .deb (program under /usr, or package "dbnova" known to
//! dpkg) takes "linux-x64-deb" and shows the `sudo apt install ./…` command; without that key,
//! or installed from the .tar.gz, it takes "linux-x64".
//!
//! Downloads go through curl (`curl.exe` ships with Windows 10 1803+ and Windows 11; macOS and
//! most Linux systems have `curl`), so no extra crates or TLS stacks are needed. Every failure is
//! silent at start: no network = no update banner.

use serde::Deserialize;
use std::collections::HashMap;
use std::process::Command;
use std::sync::mpsc::Sender;
#[cfg(target_os = "windows")]
use {
    sha2::{Digest, Sha256},
    std::path::PathBuf,
};

/// Where `latest.json` lives (any HTTPS URL; GitHub Releases works:
/// https://github.com/<user>/<repo>/releases/latest/download/latest.json).
/// Empty = updates disabled. The environment variable DBNOVA_UPDATE_URL overrides it (for tests).
pub const MANIFEST_URL: &str = "https://github.com/loSbarba/dbnova/releases/latest/download/latest.json";

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, Deserialize)]
pub struct Release {
    pub version: String,
    pub url: String,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    /// the notes in English, when the release has them
    #[serde(default)]
    pub notes_en: Option<String>,
    /// the download for each system ("windows-x64", "macos-arm64", "macos-x64", "linux-x64",
    /// "linux-x64-deb")
    #[serde(default)]
    pub platforms: Option<HashMap<String, Asset>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Asset {
    pub url: String,
    /// read for completeness: macOS and Linux leave the download to the browser, Windows checks
    /// the first-level sha256 in `download`
    #[serde(default)]
    #[allow(dead_code)]
    pub sha256: Option<String>,
}

/// This program's key in `platforms`.
pub fn platform_key() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "aarch64") => "windows-arm64",
        ("windows", _) => "windows-x64",
        ("macos", "aarch64") => "macos-arm64",
        ("macos", _) => "macos-x64",
        ("linux", "aarch64") => "linux-arm64",
        ("linux", _) => "linux-x64",
        (os, _) => os,
    }
}

/// The key of the Linux .deb package.
pub const DEB_KEY: &str = "linux-x64-deb";

/// The keys to look for in `platforms`, best first: a copy installed from the .deb wants the
/// .deb, then (if the release has none) the .tar.gz.
pub fn download_keys() -> Vec<&'static str> {
    let key = platform_key();
    if key == "linux-x64" && installed_from_deb() { vec![DEB_KEY, key] } else { vec![key] }
}

/// This copy was installed from the .deb package (Linux; elsewhere always false). Read once.
pub fn installed_from_deb() -> bool {
    #[cfg(target_os = "linux")]
    {
        static DEB: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *DEB.get_or_init(|| {
            let exe = std::env::current_exe().ok().map(|p| std::fs::canonicalize(&p).unwrap_or(p));
            // dpkg is asked only when the path doesn't already say it
            let deb = exe.as_deref().is_some_and(deb_path)
                || Command::new("dpkg-query")
                    .args(["-W", "-f=${Status}", "dbnova"])
                    .output()
                    .ok()
                    .is_some_and(|o| o.status.success() && dpkg_installed(&String::from_utf8_lossy(&o.stdout)));
            crate::applog::write(&format!("Aggiornamenti: installato da {}", if deb { "pacchetto .deb" } else { "archivio .tar.gz o copia a mano" }));
            deb
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// The .deb puts the program in /usr/bin; install.sh of the .tar.gz in ~/.local/bin.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn deb_path(exe: &std::path::Path) -> bool {
    exe.starts_with("/usr")
}

/// What `dpkg-query -W -f=${Status} dbnova` prints for an installed package.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn dpkg_installed(status: &str) -> bool {
    status.starts_with("install ") && status.split_whitespace().last() == Some("installed")
}

/// The download chosen for this copy: its key in `platforms` and its address.
#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub key: &'static str,
    pub url: String,
}

impl Download {
    pub fn is_deb(&self) -> bool {
        self.key == DEB_KEY
    }

    /// The file's name, from the address (".../dbnova_0.8.0_amd64.deb" -> "dbnova_0.8.0_amd64.deb").
    pub fn file_name(&self) -> String {
        let path = self.url.split(['?', '#']).next().unwrap_or("");
        path.rsplit('/').next().filter(|f| !f.is_empty()).unwrap_or("dbnova.deb").to_string()
    }

    /// The command that installs the downloaded .deb (from the folder it was saved in).
    pub fn apt_command(&self) -> String {
        format!("sudo apt install ./{}", self.file_name())
    }
}

impl Release {
    /// The notes in the language on screen: in English `notes_en`, or `notes` when the release
    /// doesn't have them.
    pub fn notes_here(&self) -> Option<&str> {
        fn filled(notes: &Option<String>) -> Option<&str> {
            notes.as_deref().map(str::trim).filter(|n| !n.is_empty())
        }
        let english = if crate::i18n::lang() == crate::i18n::Lang::En { filled(&self.notes_en) } else { None };
        english.or_else(|| filled(&self.notes))
    }

    /// The download for this system, if the release has one (HTTPS only). Windows also falls
    /// back to the first-level `url`, which has always been its installer.
    pub fn download_for(&self, key: &str) -> Option<String> {
        let from_list = self.platforms.as_ref().and_then(|p| p.get(key)).map(|a| a.url.clone());
        let windows_fallback = key.starts_with("windows-").then(|| self.url.clone());
        from_list.or(windows_fallback).filter(|u| u.starts_with("https://"))
    }

    /// The first of `keys` the release has a download for.
    pub fn download_among(&self, keys: &[&'static str]) -> Option<Download> {
        keys.iter().find_map(|&key| self.download_for(key).map(|url| Download { key, url }))
    }

    /// The download for this copy (see `download_keys`).
    pub fn download_here(&self) -> Option<Download> {
        self.download_among(&download_keys())
    }
}

pub enum Event {
    /// a newer release exists
    Available(Release),
    /// manual check: nothing newer
    UpToDate,
    /// manual check: the manifest could not be read
    CheckFailed(String),
    /// installer downloaded and verified, ready to run (Windows)
    #[cfg(target_os = "windows")]
    Downloaded(Result<PathBuf, String>),
}

pub fn manifest_url() -> Option<String> {
    let u = std::env::var("DBNOVA_UPDATE_URL").unwrap_or_else(|_| MANIFEST_URL.to_string());
    let u = u.trim().to_string();
    if u.is_empty() { None } else { Some(u) }
}

/// "0.10.2" -> [0, 10, 2]; anything after a '-' or '+' is ignored.
fn parse_version(v: &str) -> Vec<u64> {
    v.trim()
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()
        .unwrap_or("")
        .split('.')
        .map(|p| p.trim().parse::<u64>().unwrap_or(0))
        .collect()
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (mut a, mut b) = (parse_version(candidate), parse_version(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

#[cfg(target_os = "windows")]
fn curl() -> Command {
    let mut c = Command::new("curl.exe");
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

/// macOS and Linux: the system's curl.
#[cfg(not(target_os = "windows"))]
fn curl() -> Command {
    Command::new("curl")
}

fn fetch_manifest(url: &str) -> Result<Release, String> {
    let out = curl()
        .args(["-fsSL", "--max-time", "10", "-H", "Cache-Control: no-cache", url])
        .output()
        .map_err(|e| tf!("curl non disponibile: {errore}", errore = e))?;
    if !out.status.success() {
        return Err(tf!("download non riuscito ({errore})", errore = String::from_utf8_lossy(&out.stderr).trim()));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let text = text.trim_start_matches('\u{feff}'); // PowerShell may write a BOM
    serde_json::from_str::<Release>(text).map_err(|e| tf!("latest.json non valido: {errore}", errore = e))
}

/// Background check at start (`manual` = also report "up to date" and errors).
pub fn check(tx: Sender<Event>, ctx: egui::Context, manual: bool) {
    let Some(url) = manifest_url() else {
        if manual {
            let _ = tx.send(Event::CheckFailed(t!("Indirizzo degli aggiornamenti non configurato").into()));
            ctx.request_repaint();
        }
        return;
    };
    std::thread::spawn(move || {
        let result = fetch_manifest(&url);
        // only the outcome goes to the log (the logic below is unchanged)
        crate::applog::write(&match &result {
            Ok(r) => format!("Aggiornamenti: trovata la versione {} (installata {CURRENT})", r.version),
            Err(e) => format!("Aggiornamenti: controllo non riuscito: {e}"),
        });
        let ev = match result {
            Ok(r) if is_newer(&r.version, CURRENT) => Some(Event::Available(r)),
            Ok(_) => manual.then_some(Event::UpToDate),
            Err(e) => manual.then_some(Event::CheckFailed(e)),
        };
        if let Some(ev) = ev {
            let _ = tx.send(ev);
            ctx.request_repaint();
        }
    });
}

#[cfg(target_os = "windows")]
fn sha256_hex(path: &std::path::Path) -> Result<String, String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    let digest = h.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// Downloads the installer to the temp folder and checks its SHA-256 when the manifest has one.
#[cfg(target_os = "windows")]
pub fn download(rel: Release, tx: Sender<Event>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let res = (|| -> Result<PathBuf, String> {
            if !rel.url.starts_with("https://") {
                return Err(t!("l'indirizzo dell'installer non è HTTPS").into());
            }
            let dest = std::env::temp_dir().join(format!("Dbnova-Setup-{}.exe", rel.version));
            let part = dest.with_extension("exe.part");
            let _ = std::fs::remove_file(&part);
            let st = curl()
                .args(["-fsSL", "--max-time", "900", "-o"])
                .arg(&part)
                .arg(&rel.url)
                .output()
                .map_err(|e| tf!("curl non disponibile: {errore}", errore = e))?;
            if !st.status.success() {
                let _ = std::fs::remove_file(&part);
                return Err(tf!("download non riuscito ({errore})", errore = String::from_utf8_lossy(&st.stderr).trim()));
            }
            if let Some(want) = rel.sha256.as_deref().map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()) {
                let got = sha256_hex(&part)?;
                if got != want {
                    let _ = std::fs::remove_file(&part);
                    return Err(t!("il file scaricato non corrisponde al checksum atteso").into());
                }
            }
            let _ = std::fs::remove_file(&dest);
            std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
            Ok(dest)
        })();
        let _ = tx.send(Event::Downloaded(res));
        ctx.request_repaint();
    });
}

/// Starts the installer (silent wizard with progress bar) and returns; the caller then closes the app.
/// The installer relaunches Dbnova when done (see the [Run] section of installer\dbnova.iss).
#[cfg(target_os = "windows")]
pub fn run_installer(path: &std::path::Path) -> Result<(), String> {
    Command::new(path)
        .args(["/SILENT", "/SUPPRESSMSGBOXES", "/CLOSEAPPLICATIONS", "/NORESTART"])
        .spawn()
        .map(|_| ())
        .map_err(|e| tf!("impossibile avviare l'installer: {errore}", errore = e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.3.0", "0.2.0"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(is_newer("v0.2.1", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.2.1"));
        assert!(!is_newer("0.2", "0.2.0"));
    }

    #[test]
    fn reads_old_and_new_manifests() {
        // what 0.3.x wrote: no "platforms"
        let old: Release = serde_json::from_str(r#"{"version":"0.3.10","url":"https://x/Dbnova-Setup-0.3.10.exe","sha256":"ab","notes":""}"#).unwrap();
        assert_eq!(old.download_for("windows-x64").as_deref(), Some("https://x/Dbnova-Setup-0.3.10.exe"));
        assert_eq!(old.download_for("macos-arm64"), None);
        assert_eq!(old.download_for("linux-x64"), None);
        // with "platforms", some systems missing
        let new: Release = serde_json::from_str(
            r#"{"version":"0.4.0","url":"https://x/w.exe","sha256":"ab","notes":"n",
               "platforms":{"windows-x64":{"url":"https://x/w.exe","sha256":"ab"},"macos-arm64":{"url":"https://x/m.dmg"},"linux-x64":{"url":"http://x/l.tar.gz"}}}"#,
        )
        .unwrap();
        assert_eq!(new.download_for("macos-arm64").as_deref(), Some("https://x/m.dmg"));
        assert_eq!(new.download_for("macos-x64"), None);
        assert_eq!(new.download_for("linux-x64"), None, "only HTTPS links are opened");
        assert_eq!(new.download_for("windows-x64").as_deref(), Some("https://x/w.exe"));
        let expected: &[&str] = match std::env::consts::OS {
            "windows" => &["windows-x64", "windows-arm64"],
            "macos" => &["macos-x64", "macos-arm64"],
            _ => &["linux-x64", "linux-arm64"],
        };
        assert!(expected.contains(&platform_key()), "{}", platform_key());
    }

    #[test]
    fn notes_in_the_language_on_screen() {
        use crate::i18n::{with_lang, Lang};
        let read = |json: &str| serde_json::from_str::<Release>(json).unwrap();
        let shown = |r: &Release, l| with_lang(l, || r.notes_here().map(str::to_string));
        let both = read(r#"{"version":"0.9.0","url":"https://x/w.exe","notes":" Novità ","notes_en":"What's new\n"}"#);
        assert_eq!(shown(&both, Lang::It).as_deref(), Some("Novità"));
        assert_eq!(shown(&both, Lang::En).as_deref(), Some("What's new"));
        // without the English ones (or empty): the Italian ones, never nothing
        for json in [
            r#"{"version":"0.8.5","url":"https://x/w.exe","notes":"Novità"}"#,
            r#"{"version":"0.9.0","url":"https://x/w.exe","notes":"Novità","notes_en":null}"#,
            r#"{"version":"0.9.0","url":"https://x/w.exe","notes":"Novità","notes_en":"  "}"#,
        ] {
            assert_eq!(shown(&read(json), Lang::En).as_deref(), Some("Novità"), "{json}");
        }
        // no notes at all
        let none = read(r#"{"version":"0.9.0","url":"https://x/w.exe","notes":""}"#);
        assert_eq!((shown(&none, Lang::It), shown(&none, Lang::En)), (None, None));
    }

    /// What the copies up to 0.8.5 read: `notes_en` must stay an extra field beside theirs.
    #[test]
    fn older_copies_read_the_manifest_with_english_notes() {
        #[derive(Deserialize)]
        struct Release085 {
            version: String,
            url: String,
            #[serde(default)]
            sha256: Option<String>,
            #[serde(default)]
            notes: Option<String>,
            #[serde(default)]
            platforms: Option<HashMap<String, Asset>>,
        }
        let old: Release085 = serde_json::from_str(
            r#"{"version":"0.9.0","url":"https://x/w.exe","sha256":"ab","notes":"Novità","notes_en":"What's new",
                "platforms":{"linux-x64":{"url":"https://x/l.tar.gz","sha256":"cd"}}}"#,
        )
        .unwrap();
        assert_eq!((old.version.as_str(), old.url.as_str()), ("0.9.0", "https://x/w.exe"));
        assert_eq!((old.sha256.as_deref(), old.notes.as_deref()), (Some("ab"), Some("Novità")));
        assert!(old.platforms.is_some_and(|p| p.contains_key("linux-x64")));
    }

    #[test]
    fn linux_deb_or_tarball() {
        let deb_keys = [DEB_KEY, "linux-x64"];
        let both: Release = serde_json::from_str(
            r#"{"version":"0.8.0","url":"https://x/w.exe","platforms":{
                 "linux-x64":{"url":"https://x/Dbnova-0.8.0-linux-x86_64.tar.gz","sha256":"aa"},
                 "linux-x64-deb":{"url":"https://x/dbnova_0.8.0_amd64.deb","sha256":"bb"}}}"#,
        )
        .unwrap();
        // installed from the .deb: the .deb, with its command
        let d = both.download_among(&deb_keys).unwrap();
        assert!(d.is_deb());
        assert_eq!(d.file_name(), "dbnova_0.8.0_amd64.deb");
        assert_eq!(d.apt_command(), "sudo apt install ./dbnova_0.8.0_amd64.deb");
        // installed from the .tar.gz: the .tar.gz
        let t = both.download_among(&["linux-x64"]).unwrap();
        assert!(!t.is_deb());
        assert_eq!(t.url, "https://x/Dbnova-0.8.0-linux-x86_64.tar.gz");
        // a release without the .deb key: the .tar.gz, even for the .deb copy
        let old: Release = serde_json::from_str(r#"{"version":"0.8.0","url":"https://x/w.exe","platforms":{"linux-x64":{"url":"https://x/l.tar.gz"}}}"#).unwrap();
        assert_eq!(old.download_among(&deb_keys).map(|d| d.key), Some("linux-x64"));
        // no Linux file at all: nothing (the releases page opens)
        let none: Release = serde_json::from_str(r#"{"version":"0.8.0","url":"https://x/w.exe"}"#).unwrap();
        assert_eq!(none.download_among(&deb_keys), None);
        // Windows and macOS look only at their own key
        if !cfg!(target_os = "linux") {
            assert_eq!(download_keys(), vec![platform_key()]);
        }
    }

    #[test]
    fn recognises_the_deb_installation() {
        assert!(deb_path(std::path::Path::new("/usr/bin/dbnova")));
        assert!(!deb_path(std::path::Path::new("/home/anna/.local/bin/dbnova")));
        assert!(!deb_path(std::path::Path::new("/opt/Dbnova-0.8.0/dbnova")));
        assert!(!deb_path(std::path::Path::new("/usrlocal/dbnova")));
        assert!(dpkg_installed("install ok installed"));
        assert!(!dpkg_installed("deinstall ok config-files"));
        assert!(!dpkg_installed(""));
    }
}
