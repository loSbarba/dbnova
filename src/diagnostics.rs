//! Aiuto > Copia diagnostica: a text to send when something doesn't work on someone's computer.
//! Version, system, graphics, screen, theme, how many connections of each database, the main
//! settings and the end of `dbnova.log`.
//!
//! Never in it: passwords, tokens, keys, passphrases, whole connection strings, queries. Every
//! log line goes through `applog::redact` (credentials) and then through `Anon`, which puts
//! placeholders in place of what says who and where: the computer's user (`<utente>`, also
//! inside paths: `C:\Users\<utente>\…`), the connections' users, hosts (`<host-1>`…), names
//! (`<connessione-1>`…), databases, SSH servers and files (SQLite, keys, certificates); in the log's "Struttura:" lines also the
//! names of tables and the other objects (`<tabella-1>`, `<vista-1>`, `<raccolta-1>`…).

use crate::model::{ConnectionConfig, Store};
use std::collections::BTreeMap;

/// How many lines of the log go in the text.
pub const LOG_LINES: usize = 200;

/// The graphics adapter the window got (from wgpu, read once at start).
#[derive(Clone, Debug, Default)]
pub struct Gfx {
    pub backend: String,
    pub name: String,
    pub driver: String,
    pub driver_info: String,
}

/// What the window knows when the text is made.
pub struct Screen {
    /// points → pixels, with the zoom
    pub pixels_per_point: f32,
    /// the system's scale for this monitor, when known
    pub native_pixels_per_point: Option<f32>,
    pub zoom: f32,
    /// the window's inner size in points
    pub size: [f32; 2],
    /// the theme chosen in the settings ("chiaro", "scuro", "auto") and the one shown
    pub theme: String,
    pub dark: bool,
}

// ------------------------------------------------------------------------------- the text

pub fn build(store: &Store, gfx: Option<&Gfx>, screen: &Screen, log: &str) -> String {
    let mut t = String::new();
    let mut line = |k: &str, v: String| t.push_str(&format!("{k:<26}{v}\n"));
    line("Dbnova", format!("{} ({})", env!("CARGO_PKG_VERSION"), if cfg!(debug_assertions) { "debug" } else { "release" }));
    line(t!("Sistema"), crate::applog::os_description());
    line(t!("Pacchetto aggiornamenti"), crate::update::platform_key().to_string());
    match gfx {
        Some(g) => {
            line(t!("Backend grafico"), backend_label(&g.backend));
            line(t!("Scheda grafica"), g.name.clone());
            let driver = [g.driver.trim(), g.driver_info.trim()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ");
            line(t!("Driver grafico"), if driver.is_empty() { t!("non indicato").into() } else { driver });
        }
        None => line(t!("Backend grafico"), t!("wgpu non disponibile").into()),
    }
    line(t!("Backend richiesti"), requested_backends());
    line(
        "WGPU_BACKEND",
        match std::env::var("WGPU_BACKEND") {
            Ok(v) if !v.trim().is_empty() => v.trim().to_string(),
            _ => t!("non impostata").into(),
        },
    );
    let native = screen.native_pixels_per_point.map(|n| format!("{:.0}%", n * 100.0)).unwrap_or_else(|| t!("non indicata").into());
    let (zoom, pixels) = (format!("{:.0}%", screen.zoom * 100.0), format!("{:.2}", screen.pixels_per_point));
    line(t!("Scala dello schermo"), tf!("{scala} (sistema) · zoom {zoom} · {pixel} pixel per punto", scala = native, zoom = zoom, pixel = pixels));
    let [w, h] = screen.size.map(|s| format!("{s:.0}"));
    line(t!("Finestra"), tf!("{larghezza} × {altezza} punti", larghezza = w, altezza = h));
    let theme = match screen.theme.as_str() {
        "auto" => t!("automatico (segue il sistema)"),
        "scuro" => t!("scuro"),
        _ => t!("chiaro"),
    };
    line(t!("Tema"), tf!("{tema} · ora {attuale}", tema = theme, attuale = if screen.dark { t!("scuro") } else { t!("chiaro") }));

    t.push_str(&format!("\n{}\n", t!("Connessioni")));
    t.push_str(&connections_summary(&store.connections, store.folders.len()));

    t.push_str(&format!("\n{}\n", t!("Impostazioni")));
    let mut line = |k: &str, v: String| t.push_str(&format!("  {k:<42}{v}\n"));
    let yes = |b: bool| (if b { t!("sì") } else { t!("no") }).to_string();
    line(t!("Ripristino delle schede all'avvio"), yes(store.restore_tabs));
    line(
        t!("Limite di tempo per le query"),
        if store.query_timeout_secs == 0 { t!("nessuno").into() } else { format!("{} s", store.query_timeout_secs) },
    );
    let own = store.connections.iter().filter(|c| c.query_timeout_secs.is_some()).count();
    line(t!("Connessioni con un limite proprio"), own.to_string());
    line(t!("Controllo periodico delle connessioni"), if store.keepalive { t!("sì, ogni 45 secondi").into() } else { yes(false) });
    line(t!("Aggiornamenti cercati all'avvio"), yes(store.check_updates));
    line(t!("Conferma istruzioni rischiose"), yes(store.confirm_risky));
    line(t!("Righe caricate per tabella / query"), store.max_rows.to_string());
    line(t!("Password salvate in"), crate::i18n::tr(crate::secrets::backend_label()).to_string());
    line(t!("Cartella dati separata (DBNOVA_DATA_DIR)"), yes(std::env::var_os("DBNOVA_DATA_DIR").is_some_and(|v| !v.is_empty())));
    line(t!("Indirizzo aggiornamenti cambiato"), yes(std::env::var_os("DBNOVA_UPDATE_URL").is_some()));

    let lines: Vec<&str> = log.lines().collect();
    let from = lines.len().saturating_sub(LOG_LINES);
    let title = match lines.len() - from {
        1 => t!("Ultima riga di dbnova.log").to_string(),
        n => tf!("Ultime {n} righe di dbnova.log", n = n),
    };
    t.push_str(&format!("\n{title}\n"));
    if lines.is_empty() {
        t.push_str(&format!("  {}\n", t!("(log vuoto o non leggibile)")));
    }
    // only the log is free text: the lines above are written here and hold no names
    let mut anon = Anon::new(store);
    for l in &lines[from..] {
        t.push_str(&anon.apply(&crate::applog::redact(l)));
        t.push('\n');
    }
    t
}

/// "Dx12" → "DX12", "Gl" → "GL (OpenGL)", as people know them.
fn backend_label(debug: &str) -> String {
    match debug.to_ascii_lowercase().as_str() {
        "dx12" => "DX12 (DirectX 12)".into(),
        "gl" => "GL (OpenGL)".into(),
        "vulkan" => "Vulkan".into(),
        "metal" => "Metal".into(),
        "browserwebgpu" => "WebGPU".into(),
        "noop" | "empty" => t!("nessuno").into(),
        _ => debug.to_string(),
    }
}

/// The backends the program asked for (main.rs): on Windows DX12 and GL, unless WGPU_BACKEND says otherwise.
fn requested_backends() -> String {
    let from_env = std::env::var("WGPU_BACKEND").map(|v| !v.trim().is_empty()).unwrap_or(false);
    if from_env {
        t!("scelti da WGPU_BACKEND").into()
    } else if cfg!(target_os = "windows") {
        t!("DX12, GL (predefiniti; Vulkan escluso)").into()
    } else {
        t!("predefiniti del sistema").into()
    }
}

/// How many connections of each database, without names: "  PostgreSQL  3".
fn connections_summary(conns: &[ConnectionConfig], folders: usize) -> String {
    let mut by: BTreeMap<String, usize> = BTreeMap::new();
    for c in conns {
        *by.entry(c.driver().name.to_string()).or_insert(0) += 1;
    }
    let row = |name: &str, n: usize| format!("  {name:<42}{n}\n");
    let mut t = String::new();
    t.push_str(&row(t!("Totale"), conns.len()));
    for (name, n) in &by {
        t.push_str(&row(name, *n));
    }
    let count = |f: &dyn Fn(&ConnectionConfig) -> bool| conns.iter().filter(|c| f(c)).count();
    t.push_str(&row(t!("In sola lettura"), count(&|c| c.read_only)));
    t.push_str(&row(t!("Con indirizzo (URL)"), count(&|c| c.use_url)));
    t.push_str(&row(t!("Con TLS / SSL"), count(&|c| c.tls || matches!(c.ssl_mode.as_str(), "prefer" | "require"))));
    t.push_str(&row(t!("Cartelle"), folders));
    t
}

// --------------------------------------------------------------------------- anonymising

/// Replaces what identifies people and places with placeholders. Matches whole words, without
/// case; the longest first, and in one pass (a placeholder is never replaced again).
pub struct Anon {
    /// (lowercase text, placeholder)
    words: Vec<(String, String)>,
    /// hosts met so far (lowercase) → placeholder number
    hosts: Vec<String>,
    /// objects of the "Struttura:" lines met so far: (kind, lowercase name) → placeholder
    objects: Vec<((&'static str, String), String)>,
    /// placeholders given so far for each kind of object
    counts: Vec<(&'static str, usize)>,
}

/// Stands for a person, in every language.
const USER: &str = "<utente>"; // i18n:ok

/// The kind of object a name in «» or “” is, from the words in front of it
/// ("Eliminare la vista «v»", "Delete the view “v”" → "vista"); tables when the words don't say.
fn object_kind(before: &str) -> &'static str {
    let b = before.trim_end().to_lowercase();
    [
        // the placeholders are the same in every language, like the log's own words (i18n:ok)
        ("vista", "vista"), // i18n:ok
        ("view", "vista"),  // i18n:ok
        ("schema", "schema"),
        ("database", "database"),
        ("raccolta", "raccolta"), // i18n:ok
        ("collection", "raccolta"), // i18n:ok
        ("indice", "indice"), // i18n:ok
        ("index", "indice"),  // i18n:ok
    ]
    .into_iter()
    .find(|(word, _)| b.ends_with(word))
    .map_or("tabella", |k| k.1) // i18n:ok
}

/// Hosts that say nothing about anyone.
fn public_host(h: &str) -> bool {
    let h = h.to_ascii_lowercase();
    h.is_empty() || h == "localhost" || h == "::1" || h == "0.0.0.0" || h.starts_with("127.")
}

/// Database names that are the same everywhere.
fn common_database(d: &str) -> bool {
    matches!(d.to_ascii_lowercase().as_str(), "postgres" | "admin" | "master" | "mysql" | "test" | "local" | "config" | "information_schema" | "tempdb" | "model" | "msdb")
}

/// From a connection address: the user and the hosts (`mongodb://u:p@h1:1,h2/db` → u, [h1, h2]).
pub fn url_parts(url: &str) -> (Option<String>, Vec<String>, Option<String>) {
    let Some(i) = url.find("://") else { return (None, Vec::new(), None) };
    let rest = &url[i + 3..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (auth, after) = (&rest[..end], &rest[end..]);
    let (user, hosts) = match auth.rfind('@') {
        Some(at) => (auth[..at].split(':').next().filter(|u| !u.is_empty()).map(str::to_string), &auth[at + 1..]),
        None => (None, auth),
    };
    let hosts = hosts
        .split(',')
        .map(|h| {
            // [::1]:27017 → ::1, host:1 → host
            if let Some(v6) = h.strip_prefix('[') {
                v6.split(']').next().unwrap_or("").to_string()
            } else {
                h.split(':').next().unwrap_or("").to_string()
            }
        })
        .filter(|h| !h.is_empty())
        .collect();
    let db = after.strip_prefix('/').map(|d| d.split(['?', '#']).next().unwrap_or("")).filter(|d| !d.is_empty()).map(str::to_string);
    (user, hosts, db)
}

impl Anon {
    pub fn new(store: &Store) -> Self {
        Self::from_parts(&store.connections, pc_users(), pc_names())
    }

    fn from_parts(conns: &[ConnectionConfig], pc_users: Vec<String>, pc_names: Vec<String>) -> Self {
        let mut a = Anon { words: Vec::new(), hosts: Vec::new(), objects: Vec::new(), counts: Vec::new() };
        for u in pc_users {
            a.add(&u, USER.into());
        }
        for n in pc_names {
            a.add(&n, "<computer>".into());
        }
        let mut dbs = 0;
        for (i, c) in conns.iter().enumerate() {
            let (url_user, url_hosts, url_db) = if c.use_url { url_parts(&c.url) } else { (None, Vec::new(), None) };
            for h in [c.host.clone(), c.ssh.host.trim().to_string()].into_iter().chain(url_hosts) {
                if !public_host(&h) {
                    let n = a.host_number(&h);
                    a.add(&h, format!("<host-{n}>"));
                }
            }
            for u in [Some(c.user.clone()), Some(c.ssh.user.clone()), url_user].into_iter().flatten() {
                a.add(&u, USER.into());
            }
            for d in [Some(c.database.clone()), url_db, Some(c.auth_db.clone()), Some(c.replica_set.clone())].into_iter().flatten() {
                if !d.is_empty() && !common_database(&d) && !a.words.iter().any(|(w, _)| *w == d.to_ascii_lowercase()) {
                    dbs += 1;
                    a.add(&d, format!("<database-{dbs}>"));
                }
            }
            // the database's file, the SSH key's, the certificate's and the server's public key's
            for path in [&c.file_path, &c.ssh.key_path, &c.ca_file, &c.server_key_file].map(|p| p.trim()) {
                a.add(path, format!("<file-{}>", i + 1));
                // the file's name alone; '\' and '/' both count (a Windows path read on Linux too)
                a.add(path.rsplit(['/', '\\']).next().unwrap_or(""), format!("<file-{}>", i + 1));
            }
            // a connection called "localhost" says nothing, and the word is everywhere in the log
            if !public_host(&c.name) {
                a.add(&c.name, format!("<connessione-{}>", i + 1));
            }
        }
        // the longest first, so "db1.example.com" goes before "db1"
        a.words.sort_by(|x, y| y.0.len().cmp(&x.0.len()));
        a.counts.push(("database", dbs));
        a
    }

    /// The placeholder of an object of the structure lines: the same name gets the same one;
    /// a database already known from the connections keeps its own.
    fn object(&mut self, kind: &'static str, name: &str) -> String {
        let key = (kind, name.to_lowercase());
        if let Some((_, with)) = self.objects.iter().find(|(k, _)| *k == key) {
            return with.clone();
        }
        let known = (kind == "database").then(|| self.words.iter().find(|(w, _)| *w == key.1).map(|(_, r)| r.clone())).flatten();
        let with = known.unwrap_or_else(|| {
            let n = match self.counts.iter_mut().find(|(k, _)| *k == kind) {
                Some((_, n)) => {
                    *n += 1;
                    *n
                }
                None => {
                    self.counts.push((kind, 1));
                    1
                }
            };
            format!("<{kind}-{n}>")
        });
        self.objects.push((key, with.clone()));
        with
    }

    /// "Struttura: Rinominare «clienti» in «clienti_old»?" → "… «<tabella-1>» in «<tabella-2>»?".
    /// «» only in these lines: elsewhere they hold connection names, already handled. “” in every
    /// line: the log's own words are in Italian and never use them, so they come from an error
    /// in English quoted there.
    fn quoted_names(&mut self, text: &str) -> String {
        let structure = text.find("Struttura: ").unwrap_or(usize::MAX); // i18n:ok, written in the log
        let mut out = String::with_capacity(text.len());
        let mut from = 0;
        while let Some((n, open)) = text[from..].char_indices().find(|&(n, c)| c == '“' || (c == '«' && from + n > structure)) {
            let start = from + n + open.len_utf8();
            let end = match text[start..].find(if open == '«' { '»' } else { '”' }) {
                Some(len) => start + len,
                // never closed: nothing after it is shown
                None => text.len(),
            };
            let name = &text[start..end];
            let kind = object_kind(&text[..from + n]);
            out.push_str(&text[from..start]);
            // in “” also connections, hosts, users…: `apply` puts their own placeholder
            let known = open == '“' && (public_host(name) || self.words.iter().any(|(w, _)| *w == name.trim().to_ascii_lowercase()));
            if known {
                out.push_str(name);
            } else {
                out.push_str(&self.object(kind, name));
            }
            from = end;
        }
        out.push_str(&text[from..]);
        out
    }

    /// Skips very short words (a user "a" would hit every "a") and already known ones.
    fn add(&mut self, word: &str, with: String) {
        let w = word.trim().to_ascii_lowercase();
        if w.chars().count() < 2 || self.words.iter().any(|(x, _)| *x == w) {
            return;
        }
        self.words.push((w, with));
    }

    fn host_number(&mut self, h: &str) -> usize {
        let h = h.to_ascii_lowercase();
        match self.hosts.iter().position(|x| *x == h) {
            Some(i) => i + 1,
            None => {
                self.hosts.push(h);
                self.hosts.len()
            }
        }
    }

    /// The text with the placeholders. IP addresses not in the connections become hosts too.
    pub fn apply(&mut self, text: &str) -> String {
        let text = home_segments(&self.quoted_names(text));
        let lower = text.to_ascii_lowercase();
        let (b, lb) = (text.as_bytes(), lower.as_bytes());
        // letters of any alphabet belong to a word; "«", "\" or "." don't
        let word_char = |c: char| c.is_alphanumeric() || c == '_';
        let mut out = String::with_capacity(text.len());
        let mut copied = 0;
        let mut i = 0;
        while i < b.len() {
            if !text.is_char_boundary(i) || text[..i].chars().next_back().is_some_and(word_char) {
                i += 1;
                continue;
            }
            let ends_word = |end: usize| text.is_char_boundary(end) && !text[end..].chars().next().is_some_and(word_char);
            let hit = self
                .words
                .iter()
                .find(|(w, _)| lb[i..].starts_with(w.as_bytes()) && ends_word(i + w.len()))
                .map(|(w, r)| (w.len(), r.clone()));
            let hit = hit.or_else(|| {
                // "1.2.3.4" inside "9.1.2.3.4" is part of a version number
                if i > 0 && b[i - 1] == b'.' {
                    return None;
                }
                let (ip, len) = ipv4_at(&text[i..])?;
                if !ends_word(i + len) || public_host(&ip) {
                    return None;
                }
                Some((len, format!("<host-{}>", self.host_number(&ip))))
            });
            match hit {
                Some((len, with)) => {
                    out.push_str(&text[copied..i]);
                    out.push_str(&with);
                    i += len;
                    copied = i;
                }
                None => i += 1,
            }
        }
        out.push_str(&text[copied..]);
        out
    }
}

/// An IPv4 address at the start of `s`, and its length.
fn ipv4_at(s: &str) -> Option<(String, usize)> {
    let b = s.as_bytes();
    let mut i = 0;
    for part in 0..4 {
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() && i - start < 3 {
            i += 1;
        }
        if i == start || s[start..i].parse::<u16>().ok()? > 255 {
            return None;
        }
        if part < 3 {
            if b.get(i) != Some(&b'.') {
                return None;
            }
            i += 1;
        }
    }
    // 1.2.3.4.5 or 1.2.3.45678 is something else (a version number)
    if b.get(i).is_some_and(|c| c.is_ascii_digit()) || (b.get(i) == Some(&b'.') && b.get(i + 1).is_some_and(|c| c.is_ascii_digit())) {
        return None;
    }
    Some((s[..i].to_string(), i))
}

/// `C:\Users\anna\…`, `/home/anna/…`, `/Users/anna/…` → the folder's name becomes `<utente>`, (controllo-pubblico:ok)
/// whoever's it is.
fn home_segments(text: &str) -> String {
    let mut out = text.to_string();
    for marker in ["\\users\\", "/users/", "/home/", "\\\\users\\\\"] {
        let mut from = 0;
        loop {
            let lower = out.to_ascii_lowercase();
            let Some(n) = lower[from..].find(marker) else { break };
            let start = from + n + marker.len();
            // the name ends at the next folder separator ("Giulia Bianchi\Desktop": spaces are
            // allowed), or at the first space when no folder follows ("C:\Users\anna e poi") (controllo-pubblico:ok)
            let hard = out[start..].find(['"', '\'', '\n', ';', ',', ')', ':', '<', '>']).map(|e| start + e).unwrap_or(out.len());
            let sep = out[start..hard].find(['\\', '/']).map(|e| start + e);
            let end = match sep {
                Some(e) if out[start..e].chars().count() <= 64 => e,
                _ => out[start..hard].find(char::is_whitespace).map(|e| start + e).unwrap_or(hard),
            };
            let name = &out[start..end];
            let keep = name.is_empty() || name.starts_with('<') || ["public", "default", "all users", "shared"].contains(&name.to_ascii_lowercase().as_str());
            if !keep {
                out.replace_range(start..end, USER);
            }
            from = if keep { end } else { start + USER.len() };
            if from >= out.len() {
                break;
            }
        }
    }
    out
}

/// The computer's user name(s): from the home folder and the environment.
fn pc_users() -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if let Some(h) = dirs::home_dir().and_then(|h| h.file_name().map(|f| f.to_string_lossy().to_string())) {
        v.push(h);
    }
    for k in ["USERNAME", "USER", "LOGNAME"] {
        if let Ok(u) = std::env::var(k) {
            v.push(u);
        }
    }
    v.retain(|u| !u.trim().is_empty());
    v
}

/// The computer's name.
fn pc_names() -> Vec<String> {
    let mut v = Vec::new();
    for k in ["COMPUTERNAME", "HOSTNAME"] {
        if let Ok(n) = std::env::var(k) {
            v.push(n);
        }
    }
    #[cfg(not(target_os = "windows"))]
    if let Ok(n) = std::fs::read_to_string("/etc/hostname") {
        v.push(n.trim().to_string());
    }
    v.retain(|n| !n.trim().is_empty());
    v
}

/// The last lines of `dbnova.log` (all of it is read: it stays under about 1 MB).
pub fn read_log() -> String {
    std::fs::read(crate::applog::path()).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

/// The name proposed when saving: `dbnova-diagnostica-20261120-1530.txt`.
pub fn file_name() -> String {
    format!("dbnova-diagnostica-{}.txt", chrono::Local::now().format("%Y%m%d-%H%M"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model;

    fn conn(driver: &str, f: impl FnOnce(&mut ConnectionConfig)) -> ConnectionConfig {
        let mut c = ConnectionConfig::for_driver(model::driver(driver));
        f(&mut c);
        c
    }

    fn sample_store() -> Store {
        let mut s = Store::default();
        s.connections = vec![
            conn("postgres", |c| {
                c.name = "Clienti ACME".into();
                c.host = "db1.acme.local".into();
                c.user = "mario.rossi".into();
                c.database = "vendite".into();
            }),
            conn("mongodb", |c| {
                c.name = "Mongo prod".into();
                c.use_url = true;
                c.url = "mongodb://anna:Segreta1@mongo-a.acme.io:27017,mongo-b.acme.io/catalogo?replicaSet=rs0".into();
            }),
            conn("sqlite", |c| {
                c.name = "Locale".into();
                c.file_path = r"C:\Users\utente\Documents\bilancio.db".into();
            }),
        ];
        s
    }

    fn anon(store: &Store) -> Anon {
        Anon::from_parts(&store.connections, vec!["lverdi".into()], vec!["PC-UFFICIO".into()])
    }

    /// The filters as `build` applies them to every line of the log.
    fn clean(a: &mut Anon, line: &str) -> String {
        a.apply(&crate::applog::redact(line))
    }

    #[test]
    fn passwords_in_addresses_never_pass() {
        let store = sample_store();
        let mut a = anon(&store);
        let mongo = clean(&mut a, "Connessione a «Mongo prod» non riuscita: mongodb://anna:Segreta1@mongo-a.acme.io:27017,mongo-b.acme.io/catalogo");
        assert!(!mongo.contains("Segreta1") && !mongo.contains("anna") && !mongo.contains("acme"), "{mongo}");
        assert!(mongo.contains("<connessione-2>"), "{mongo}");
        assert!(mongo.contains("<host-2>") && mongo.contains("<host-3>"), "{mongo}");
        let mysql = clean(&mut a, "errore: mysql://root:pa55w0rd@192.168.1.20:3306/shop");
        assert!(!mysql.contains("pa55w0rd") && !mysql.contains("root") && !mysql.contains("192.168"), "{mysql}");
        let srv = clean(&mut a, "mongodb+srv://x:y@cluster0.abcd.mongodb.net/?retryWrites=true");
        assert!(!srv.contains("x:y"), "{srv}");
    }

    #[test]
    fn password_settings_never_pass() {
        let store = sample_store();
        let mut a = anon(&store);
        let ado = clean(&mut a, "Server=db1.acme.local;User Id=mario.rossi;Password=Tr0ppo;Encrypt=true"); // controllo-pubblico:ok
        assert_eq!(ado, "Server=<host-1>;User Id=<utente>;Password=***;Encrypt=true");
        let pg = clean(&mut a, "host=db1.acme.local user=mario.rossi password='a b' dbname=vendite");
        assert_eq!(pg, "host=<host-1> user=<utente> password='***' dbname=<database-1>");
        let pwd = clean(&mut a, "Driver={x};Pwd=abc;Token=t0k;ApiKey=k3y;PASSPHRASE=frase"); // controllo-pubblico:ok
        assert!(!["abc", "t0k", "k3y", "frase"].iter().any(|s| pwd.contains(s)), "{pwd}");
    }

    #[test]
    fn user_folders_and_names_are_replaced() {
        let store = sample_store();
        let mut a = anon(&store);
        assert_eq!(clean(&mut a, r"aperto C:\Users\utente\AppData\Roaming\dbnova\x.json"), r"aperto C:\Users\<utente>\AppData\Roaming\dbnova\x.json");
        assert_eq!(clean(&mut a, r"C:\Users\Giulia Bianchi\Desktop\a.sql"), r"C:\Users\<utente>\Desktop\a.sql"); // controllo-pubblico:ok
        assert_eq!(clean(&mut a, "/home/marco/.local/share/dbnova/dbnova.log"), "/home/<utente>/.local/share/dbnova/dbnova.log");
        assert_eq!(clean(&mut a, "/Users/marco/Library"), "/Users/<utente>/Library");
        assert_eq!(clean(&mut a, r"C:\Users\Public\x"), r"C:\Users\Public\x");
        // the SQLite file, the computer's name, the user written alone
        let f = clean(&mut a, r"aperto D:\Archivio\bilancio.db su PC-UFFICIO da LVERDI");
        assert_eq!(f, r"aperto D:\Archivio\<file-3> su <computer> da <utente>");
        // whole words only: "lverdi" inside another word stays
        assert_eq!(clean(&mut a, "lverdim"), "lverdim");
        // localhost and loopback say nothing about anyone
        assert_eq!(clean(&mut a, "localhost:5432 risolto in 127.0.0.1 (IPv4)"), "localhost:5432 risolto in 127.0.0.1 (IPv4)");
        // a version number is not an address
        assert_eq!(clean(&mut a, "driver 31.0.101.5590 e 10.0.26300.1 e 9.1.2.3.4"), "driver 31.0.101.5590 e 10.0.26300.1 e 9.1.2.3.4");
        // a new address gets the next number, the same address the same one
        assert_eq!(clean(&mut a, "10.1.2.3 e 10.1.2.3"), "<host-4> e <host-4>");
    }

    #[test]
    fn table_names_in_structure_lines() {
        let store = sample_store();
        let mut a = anon(&store);
        let line = |a: &mut Anon, l: &str| clean(a, &format!("2026-11-20 10:00:00 Struttura: {l}"));
        assert_eq!(line(&mut a, "Creare la tabella «fatture»? (1 istruzioni)"), "2026-11-20 10:00:00 Struttura: Creare la tabella «<tabella-1>»? (1 istruzioni)");
        assert_eq!(
            line(&mut a, "Rinominare «fatture» in «Fatture_2026»? (1 istruzioni)"),
            "2026-11-20 10:00:00 Struttura: Rinominare «<tabella-1>» in «<tabella-2>»? (1 istruzioni)"
        );
        assert_eq!(line(&mut a, "Eliminare la vista «v_clienti»? (1 istruzioni)"), "2026-11-20 10:00:00 Struttura: Eliminare la vista «<vista-1>»? (1 istruzioni)");
        assert_eq!(line(&mut a, "Svuotare la raccolta «ordini»? (1 istruzioni)"), "2026-11-20 10:00:00 Struttura: Svuotare la raccolta «<raccolta-1>»? (1 istruzioni)");
        // a database of the connections keeps its placeholder, a new one gets the next number
        assert_eq!(line(&mut a, "Eliminare il database «vendite»? (1 istruzioni)"), "2026-11-20 10:00:00 Struttura: Eliminare il database «<database-1>»? (1 istruzioni)");
        assert_eq!(line(&mut a, "Creare il database «archivio»? (1 istruzioni)"), "2026-11-20 10:00:00 Struttura: Creare il database «<database-3>»? (1 istruzioni)");
        // other lines: «» is a connection name, the structure rule doesn't apply
        assert_eq!(clean(&mut a, "Connessione a «Clienti ACME» non riuscita"), "Connessione a «<connessione-1>» non riuscita");
    }

    /// The app in English: errors quoted in the log have the names in “”. None of them passes,
    /// whatever the object and wherever the line comes from.
    #[test]
    fn names_in_english_errors_never_pass() {
        let store = sample_store();
        let mut a = anon(&store);
        for (words, kind) in [("table", "tabella"), ("view", "vista"), ("collection", "raccolta"), ("index", "indice"), ("schema", "schema"), ("database", "database")] {
            for before in ["Errore «Clienti ACME»: ", "Connessione a «Clienti ACME» non riuscita: ", "Test di connessione non riuscito: ", "Struttura: "] {
                let l = clean(&mut a, &format!("2026-11-20 10:00:00 {before}The {words} “buste_paga” doesn't exist"));
                assert!(!l.contains("buste_paga") && !l.contains("ACME"), "{l}");
                assert!(l.contains(&format!("{words} “<{kind}-")), "{l}");
            }
        }
        // a title in English, should one ever get there
        let l = clean(&mut a, "2026-11-20 10:00:00 Struttura: Rename “fatture” to “fatture_old”? (1 istruzioni)");
        assert!(!l.contains("fatture"), "{l}");
        // a name with spaces and accents, one never closed, «» and “” together
        for l in ["Errore: table “Città è grande” is missing", "Errore: table “Città è grande", "Struttura: Eliminare la vista «Città è grande»? the view “Città è grande”"] {
            let l = clean(&mut a, l);
            assert!(!l.contains("Citt") && !l.contains("grande"), "{l}");
        }
        // names the diagnostics already know keep their own placeholder
        assert_eq!(clean(&mut a, "can't open “Clienti ACME” on “db1.acme.local”"), "can't open “<connessione-1>” on “<host-1>”");
        assert_eq!(clean(&mut a, "no answer from “localhost”"), "no answer from “localhost”");
    }

    #[test]
    fn report_has_counts_but_no_names() {
        let store = sample_store();
        let log = "2026-11-20 10:00:00 Connessione a «Clienti ACME» non riuscita: password authentication failed for user \"mario.rossi\" at db1.acme.local\n\
                   2026-11-20 10:00:01 Struttura: Applicare le modifiche a «buste_paga»? (3 istruzioni)\n";
        let screen = Screen { pixels_per_point: 1.5, native_pixels_per_point: Some(1.5), zoom: 1.0, size: [1600.0, 900.0], theme: "auto".into(), dark: true };
        let gfx = Gfx { backend: "Dx12".into(), name: "Intel(R) UHD Graphics".into(), driver: "".into(), driver_info: "31.0.101.5590".into() };
        let t = build(&store, Some(&gfx), &screen, log);
        for secret in ["Clienti ACME", "Mongo prod", "mario.rossi", "acme", "Segreta1", "anna", "bilancio", "buste_paga"] {
            assert!(!t.contains(secret), "«{secret}» nel testo:\n{t}");
        }
        assert!(t.contains("PostgreSQL") && t.contains("MongoDB") && t.contains("SQLite"), "{t}");
        assert!(t.contains("<connessione-1>"), "{t}");
        assert!(t.contains("DX12") && t.contains("Intel(R) UHD Graphics") && t.contains("31.0.101.5590"), "{t}");
        assert!(t.contains("150%"), "{t}");
        assert!(t.contains("Ultime 2 righe") && t.contains("«<tabella-1>»"), "{t}");
        // in English: the titles change, the log and its placeholders don't
        let en = crate::i18n::with_lang(crate::i18n::Lang::En, || build(&store, Some(&gfx), &screen, log));
        for secret in ["Clienti ACME", "Mongo prod", "mario.rossi", "acme", "Segreta1", "anna", "bilancio", "buste_paga"] {
            assert!(!en.contains(secret), "«{secret}» nel testo:\n{en}");
        }
        assert!(en.contains("Graphics card") && en.contains("Last 2 lines") && !en.contains("Ultime"), "{en}");
        let lines = |t: &str| t.lines().filter(|l| l.starts_with("2026-")).map(str::to_string).collect::<Vec<_>>();
        assert_eq!(lines(&en), lines(&t));
        assert_eq!(en.lines().count(), t.lines().count());
    }

    #[test]
    fn a_connection_named_like_its_database_keeps_the_counts() {
        let mut store = Store::default();
        store.connections = vec![conn("postgres", |c| c.name = "PostgreSQL".into()), conn("mysql", |c| c.name = "localhost".into())];
        let screen = Screen { pixels_per_point: 1.0, native_pixels_per_point: None, zoom: 1.0, size: [800.0, 600.0], theme: "scuro".into(), dark: true };
        let t = build(&store, None, &screen, "2026-11-20 10:00:00 Connessione a «PostgreSQL» non riuscita\n2026-11-20 10:00:01 localhost:3306 risolto in ::1\n");
        assert!(t.contains("  PostgreSQL ") && t.contains("Connessione a «<connessione-1>»"), "{t}");
        assert!(t.contains(" localhost:3306 risolto"), "{t}");
    }

    #[test]
    fn only_the_last_lines_of_the_log() {
        let log: String = (1..=250).map(|i| format!("riga {i}\n")).collect();
        let screen = Screen { pixels_per_point: 1.0, native_pixels_per_point: None, zoom: 1.0, size: [800.0, 600.0], theme: "chiaro".into(), dark: false };
        let t = build(&Store::default(), None, &screen, &log);
        assert!(t.contains("Ultime 200 righe") && t.contains("riga 51\n") && t.contains("riga 250\n") && !t.contains("riga 50\n"), "{t}");
    }

    #[test]
    fn reads_connection_addresses() {
        let (u, h, d) = url_parts("mongodb://anna:x@h1:1,[fe80::1]:2/db?x=1");
        assert_eq!(u.as_deref(), Some("anna"));
        assert_eq!(h, vec!["h1".to_string(), "fe80::1".to_string()]);
        assert_eq!(d.as_deref(), Some("db"));
        assert_eq!(url_parts("non un indirizzo"), (None, Vec::new(), None));
    }
}
