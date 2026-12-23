//! Query history: every statement run from an editor, in a small SQLite file (`history.db`) in
//! the app's data folder. A thread of its own writes and searches, so running a query never
//! waits for the disk and the window never blocks.

use rusqlite::{Connection, params};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

/// How a statement ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Ok,
    Error,
    /// stopped by "Annulla" or by the time limit
    Cancelled,
}

impl Outcome {
    fn code(self) -> i64 {
        match self {
            Outcome::Ok => 0,
            Outcome::Error => 1,
            Outcome::Cancelled => 2,
        }
    }
    fn from_code(c: i64) -> Outcome {
        match c {
            0 => Outcome::Ok,
            2 => Outcome::Cancelled,
            _ => Outcome::Error,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Outcome::Ok => t!("riuscita"),
            Outcome::Error => t!("errore"),
            Outcome::Cancelled => t!("annullata"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// 0 for an entry not written yet
    pub id: i64,
    /// when it started, in milliseconds since 1970 (UTC)
    pub at: i64,
    /// the connection's id (None: unknown, e.g. entries from before 0.8.0 of a deleted connection)
    pub conn_id: Option<u64>,
    pub conn_name: String,
    /// the database / schema it ran in ("" when not known)
    pub database: String,
    /// the statement, with passwords replaced by *** (see `redact`)
    pub text: String,
    pub ms: u64,
    /// rows returned or changed (None: no rows, e.g. CREATE TABLE)
    pub rows: Option<u64>,
    pub outcome: Outcome,
}

/// Periods of the "Periodo" filter: (label, days; 0 = always).
pub const PERIODS: &[(&str, i64)] = &[(tn!("Sempre"), 0), (tn!("Oggi"), -1), (tn!("Ultimi 7 giorni"), 7), (tn!("Ultimi 30 giorni"), 30), (tn!("Ultimi 90 giorni"), 90)];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    /// words looked for in the text (case ignored)
    pub text: String,
    pub conn: Option<u64>,
    /// entries from this moment on (ms since 1970)
    pub since: Option<i64>,
    pub outcome: Option<Outcome>,
}

/// Results shown at most (the newest first).
pub const SHOWN_MAX: usize = 500;

/// How much is kept: entries older than `days` (0 = no limit) and beyond `max` (0 = no limit)
/// are deleted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keep {
    pub days: u32,
    pub max: u32,
}

enum Msg {
    Add(Vec<Entry>),
    Delete(i64),
    Clear,
    Prune(Keep),
    Query { generation: u64, filter: Filter },
}

/// The window's handle on the history thread.
pub struct History {
    tx: Option<Sender<Msg>>,
    rx: Receiver<(u64, Result<(Vec<Entry>, usize), String>)>,
    /// bumped by every change (the panel searches again when it differs from what it shows)
    pub version: u64,
    generation: u64,
    /// the file, for the Preferences note (None: in memory only)
    pub path: Option<PathBuf>,
    /// the file couldn't be opened: the history is off for this session
    pub error: Option<String>,
}

pub fn path() -> PathBuf {
    crate::model::app_dir().join("history.db")
}

/// The history file is readable only by the user (0600 on macOS/Linux): statements can hold
/// data, and it is made before SQLite opens it (its journal files take the same permissions).
fn private_file(f: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let _ = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(f);
        let _ = std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = f;
}

fn open_db(file: Option<&PathBuf>) -> rusqlite::Result<Connection> {
    let c = match file {
        Some(f) => {
            private_file(f);
            Connection::open(f)?
        }
        None => Connection::open_in_memory()?,
    };
    // another Dbnova open at the same time: wait a little instead of failing
    c.busy_timeout(std::time::Duration::from_secs(3))?;
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            at INTEGER NOT NULL,
            conn_id INTEGER,
            conn_name TEXT NOT NULL DEFAULT '',
            database TEXT NOT NULL DEFAULT '',
            text TEXT NOT NULL,
            ms INTEGER NOT NULL DEFAULT 0,
            rows INTEGER,
            outcome INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS history_at ON history(at);",
    )?;
    Ok(c)
}

impl History {
    /// Opens the history file (`file` None: in memory, for screenshot runs and tests) and starts
    /// its thread. A file that can't be opened leaves the history off, with the reason.
    pub fn open(file: Option<PathBuf>, keep: Keep, repaint: Option<egui::Context>) -> History {
        // screenshot and demo runs keep the history in memory (`model::look_only`)
        let file = file.filter(|_| !crate::model::look_only());
        let (tx, jobs) = channel::<Msg>();
        let (out, rx) = channel();
        let db = match open_db(file.as_ref()) {
            Ok(c) => c,
            Err(e) => {
                crate::applog::write(&format!("Cronologia non disponibile: {e}"));
                let msg = tf!("Cronologia non disponibile: {errore}", errore = e);
                return History { tx: None, rx, version: 0, generation: 0, path: file, error: Some(msg) };
            }
        };
        let _ = std::thread::Builder::new().name("cronologia".into()).spawn(move || { // i18n:ok, a thread's name
            let mut db = db;
            let mut added = 0usize;
            let _ = prune(&db, keep);
            let mut keep = keep;
            while let Ok(m) = jobs.recv() {
                let r = match m {
                    Msg::Add(v) => {
                        added += v.len();
                        let r = insert(&mut db, &v);
                        // the limits are applied every few hundred statements, not at every one
                        if added >= 200 {
                            added = 0;
                            let _ = prune(&db, keep);
                        }
                        r
                    }
                    Msg::Delete(id) => db.execute("DELETE FROM history WHERE id = ?1", params![id]).map(|_| ()),
                    Msg::Clear => db.execute("DELETE FROM history", []).map(|_| ()),
                    Msg::Prune(k) => {
                        keep = k;
                        prune(&db, k)
                    }
                    Msg::Query { generation, filter } => {
                        let r = search(&db, &filter).map_err(|e| e.to_string());
                        let _ = out.send((generation, r));
                        if let Some(c) = &repaint {
                            c.request_repaint();
                        }
                        Ok(())
                    }
                };
                if let Err(e) = r {
                    crate::applog::write(&format!("Cronologia: scrittura non riuscita: {e}"));
                }
            }
        });
        History { tx: Some(tx), rx, version: 0, generation: 0, path: file, error: None }
    }

    pub fn available(&self) -> bool {
        self.tx.is_some()
    }

    fn send(&mut self, m: Msg) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(m);
        }
    }

    pub fn add(&mut self, entries: Vec<Entry>) {
        if entries.is_empty() {
            return;
        }
        self.send(Msg::Add(entries));
        self.version += 1;
    }

    pub fn delete(&mut self, id: i64) {
        self.send(Msg::Delete(id));
        self.version += 1;
    }

    pub fn clear(&mut self) {
        self.send(Msg::Clear);
        self.version += 1;
    }

    pub fn prune(&mut self, keep: Keep) {
        self.send(Msg::Prune(keep));
        self.version += 1;
    }

    /// Asks for the entries matching `filter`; the answer comes from `results`.
    pub fn query(&mut self, filter: Filter) -> u64 {
        self.generation += 1;
        let generation = self.generation;
        self.send(Msg::Query { generation, filter });
        generation
    }

    /// The newest answer to `query`, if one arrived: (its number, entries, how many match in all).
    pub fn results(&mut self) -> Option<(u64, Result<(Vec<Entry>, usize), String>)> {
        let mut last = None;
        while let Ok(r) = self.rx.try_recv() {
            last = Some(r);
        }
        last
    }
}

fn insert(db: &mut Connection, v: &[Entry]) -> rusqlite::Result<()> {
    let t = db.transaction()?;
    {
        let mut st = t.prepare_cached("INSERT INTO history (at, conn_id, conn_name, database, text, ms, rows, outcome) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?;
        for e in v {
            st.execute(params![e.at, e.conn_id.map(|c| c as i64), e.conn_name, e.database, e.text, e.ms as i64, e.rows.map(|r| r as i64), e.outcome.code()])?;
        }
    }
    t.commit()
}

fn prune(db: &Connection, keep: Keep) -> rusqlite::Result<()> {
    if keep.days > 0 {
        let limit = chrono::Utc::now().timestamp_millis() - keep.days as i64 * 86_400_000;
        db.execute("DELETE FROM history WHERE at < ?1", params![limit])?;
    }
    if keep.max > 0 {
        db.execute("DELETE FROM history WHERE id <= (SELECT id FROM history ORDER BY id DESC LIMIT 1 OFFSET ?1)", params![keep.max as i64])?;
    }
    Ok(())
}

/// `%` and `_` typed in the search are looked for as they are.
fn like_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            o.push('\\');
        }
        o.push(c);
    }
    o
}

fn search(db: &Connection, f: &Filter) -> rusqlite::Result<(Vec<Entry>, usize)> {
    let mut wh: Vec<String> = Vec::new();
    let mut args: Vec<rusqlite::types::Value> = Vec::new();
    // every word must be in the text (any order, case ignored)
    for w in f.text.split_whitespace() {
        args.push(format!("%{}%", like_escape(w)).into());
        wh.push(format!("text LIKE ?{} ESCAPE '\\'", args.len()));
    }
    if let Some(c) = f.conn {
        args.push((c as i64).into());
        wh.push(format!("conn_id = ?{}", args.len()));
    }
    if let Some(s) = f.since {
        args.push(s.into());
        wh.push(format!("at >= ?{}", args.len()));
    }
    if let Some(o) = f.outcome {
        args.push(o.code().into());
        wh.push(format!("outcome = ?{}", args.len()));
    }
    let cond = if wh.is_empty() { String::new() } else { format!(" WHERE {}", wh.join(" AND ")) };
    let total: i64 = db.query_row(&format!("SELECT COUNT(*) FROM history{cond}"), rusqlite::params_from_iter(args.iter()), |r| r.get(0))?;
    let mut st = db.prepare(&format!("SELECT id, at, conn_id, conn_name, database, text, ms, rows, outcome FROM history{cond} ORDER BY at DESC, id DESC LIMIT {SHOWN_MAX}"))?;
    let rows = st.query_map(rusqlite::params_from_iter(args.iter()), |r| {
        Ok(Entry {
            id: r.get(0)?,
            at: r.get(1)?,
            conn_id: r.get::<_, Option<i64>>(2)?.map(|c| c as u64),
            conn_name: r.get(3)?,
            database: r.get(4)?,
            text: r.get(5)?,
            ms: r.get::<_, i64>(6)?.max(0) as u64,
            rows: r.get::<_, Option<i64>>(7)?.map(|n| n.max(0) as u64),
            outcome: Outcome::from_code(r.get(8)?),
        })
    })?;
    Ok((rows.collect::<rusqlite::Result<Vec<_>>>()?, total.max(0) as usize))
}

/// The moment a period starts (ms since 1970), from `PERIODS`.
pub fn period_start(days: i64) -> Option<i64> {
    use chrono::{Local, TimeZone};
    match days {
        0 => None,
        -1 => {
            let midnight = Local::now().date_naive().and_hms_opt(0, 0, 0)?;
            Local.from_local_datetime(&midnight).earliest().map(|d| d.timestamp_millis())
        }
        n => Some(chrono::Utc::now().timestamp_millis() - n * 86_400_000),
    }
}

/// The date and time of an entry, as shown in the panel.
pub fn when(at: i64) -> String {
    use chrono::{Local, TimeZone};
    match Local.timestamp_millis_opt(at).single() {
        Some(d) => {
            let time = d.format("%H:%M:%S");
            if d.date_naive() == Local::now().date_naive() {
                tf!("oggi {ora}", ora = time)
            } else {
                format!("{} {time}", crate::i18n::day(d.date_naive()))
            }
        }
        None => String::new(),
    }
}

// ------------------------------------------------------------------------------- migration

/// The entries of versions before 0.8.0 (kept in connections.json, up to 200), for the new file.
/// Their time has no year ("%d/%m %H:%M:%S"): this year, or last year when that would be in
/// the future. `conn_id` finds the connection by its name.
pub fn from_old(old: &[crate::model::HistoryEntry], conn_id: impl Fn(&str) -> Option<u64>) -> Vec<Entry> {
    use chrono::{Datelike, Local, NaiveDateTime, TimeZone};
    let now = Local::now();
    let mut out: Vec<Entry> = old
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let parse = |year: i32| NaiveDateTime::parse_from_str(&format!("{year}/{}", h.when), "%Y/%d/%m %H:%M:%S").ok().and_then(|d| Local.from_local_datetime(&d).earliest());
            let at = match parse(now.year()) {
                Some(d) if d <= now => Some(d),
                _ => parse(now.year() - 1),
            }
            // unreadable: kept in their order, just before now
            .map(|d| d.timestamp_millis())
            .unwrap_or_else(|| now.timestamp_millis() - i as i64 - 1);
            Entry {
                id: 0,
                at,
                conn_id: conn_id(&h.connection),
                conn_name: h.connection.clone(),
                database: String::new(),
                text: redact(&h.text),
                ms: h.ms.min(u64::MAX as u128) as u64,
                rows: None,
                outcome: if h.ok { Outcome::Ok } else { Outcome::Error },
            }
        })
        .collect();
    // oldest first, so the ids follow the time
    out.reverse();
    out
}

// ------------------------------------------------------------------------------- passwords

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    /// a word (letters, digits, _, $), lower-case
    Word(String),
    /// a quoted string: (start, end) in bytes, quote included; and its content, lower-case
    Str(usize, usize, String),
    Punct(char),
}

/// Splits a statement into words, strings and punctuation (comments and spaces dropped).
fn tokens(s: &str) -> Vec<Tok> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'-' && b.get(i + 1) == Some(&b'-') || c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) {
                i += 1;
            }
            i = (i + 2).min(b.len());
        } else if c == b'\'' || c == b'"' {
            let start = i;
            i += 1;
            while i < b.len() {
                if b[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if b[i] == c {
                    // '' inside a string is a quote
                    if b.get(i + 1) == Some(&c) {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            let end = (i + 1).min(b.len());
            let inner = s.get(start + 1..i.min(b.len())).unwrap_or("").to_lowercase();
            out.push(Tok::Str(start, end, inner));
            i = end;
        } else if c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c >= 0x80 {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'$' || b[i] >= 0x80) {
                i += 1;
            }
            out.push(Tok::Word(s[start..i].to_lowercase()));
        } else {
            out.push(Tok::Punct(c as char));
            i += 1;
        }
    }
    out
}

/// Byte ranges of the words too (for unquoted hashes like SQL Server's `PASSWORD = 0x0200…`).
fn word_spans(s: &str) -> Vec<(usize, usize)> {
    let b = s.as_bytes();
    let mut v = Vec::new();
    let mut i = 0;
    let mut in_str: Option<u8> = None;
    while i < b.len() {
        let c = b[i];
        if let Some(q) = in_str {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == q {
                if b.get(i + 1) == Some(&q) {
                    i += 2;
                    continue;
                }
                in_str = None;
            }
            i += 1;
        } else if c == b'\'' || c == b'"' {
            in_str = Some(c);
            i += 1;
        } else if c.is_ascii_alphanumeric() || c == b'_' {
            let st = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            v.push((st, i));
        } else {
            i += 1;
        }
    }
    v
}

const SECRET_WORDS: &[&str] = &["password", "pwd", "passwd", "secret"];

/// The statement with its passwords replaced by `***`, before it is written to the disk:
/// `IDENTIFIED BY '…'` / `IDENTIFIED WITH … BY|AS '…'`, `PASSWORD '…'`, `PASSWORD = '…'` (also
/// `0x…` hashes), `SET PASSWORD … = PASSWORD('…')`, `SECRET = '…'` and in MongoDB `pwd: "…"`,
/// `changeUserPassword(user, "…")`, `auth(user, "…")`.
pub fn redact(text: &str) -> String {
    let whole = secret_spans(text);
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    // a connection string inside a string ('host=… password=…'): only its secret values
    for (a, b, red) in pair_strings(text) {
        if a < pos || whole.iter().any(|&(x, y)| x < b && a < y) {
            continue;
        }
        out.push_str(&apply_cuts(&text[pos..a], whole.iter().filter(|&&(x, _)| x >= pos && x < a).map(|&(x, y)| (x - pos, y - pos)).collect()));
        out.push_str(&red);
        pos = b;
    }
    out.push_str(&apply_cuts(&text[pos..], whole.iter().filter(|&&(x, _)| x >= pos).map(|&(x, y)| (x - pos, y - pos)).collect()));
    out
}

/// Strings holding `key=value` settings with secret keys (a connection string): (start, end,
/// the string with those values as ***).
fn pair_strings(text: &str) -> Vec<(usize, usize, String)> {
    tokens(text)
        .into_iter()
        .filter_map(|t| match t {
            Tok::Str(a, b, _) if b >= a + 2 => {
                let red = crate::applog::redact_pairs(&text[a..b]);
                (red != text[a..b]).then_some((a, b, red))
            }
            _ => None,
        })
        .collect()
}

/// A connection string whose secret value is already `***`.
fn pairs_hidden(content: &str) -> bool {
    content.match_indices("=***").any(|(i, _)| {
        let key: String = content[..i].trim_end().chars().rev().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect::<Vec<_>>().into_iter().rev().collect();
        crate::applog::secret_key(&key)
    })
}

/// The statement holds a password that `redact` replaced: running it again would use `***`.
pub fn has_hidden_password(text: &str) -> bool {
    secret_spans(text).iter().any(|&(a, b)| matches!(&text[a..b], "'***'" | "\"***\"" | "***"))
        // a connection string with its password hidden
        || tokens(text).iter().any(|t| matches!(t, Tok::Str(_, _, c) if pairs_hidden(c)))
}

/// Byte ranges of the passwords in a statement (see `redact`), in order.
fn secret_spans(text: &str) -> Vec<(usize, usize)> {
    let toks = tokens(text);
    let mut cut: Vec<(usize, usize)> = Vec::new();
    // statements (between ';') that speak of passwords: every string after '=' in them is one
    // (SET PASSWORD FOR 'u'@'h' = '…'), and in ALTER USER … IDENTIFIED BY '…' REPLACE '…' the
    // old one too
    let mut stmt_of = Vec::with_capacity(toks.len());
    let (mut stmt, mut with_password, mut with_identified) = (0usize, std::collections::HashSet::new(), std::collections::HashSet::new());
    for t in &toks {
        match t {
            Tok::Punct(';') => stmt += 1,
            Tok::Word(w) if w == "password" => {
                with_password.insert(stmt);
            }
            Tok::Word(w) if w == "identified" => {
                with_identified.insert(stmt);
            }
            _ => {}
        }
        stmt_of.push(stmt);
    }
    // calls being read: (function name, arguments seen before the current one)
    let mut calls: Vec<(String, usize)> = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        match t {
            Tok::Punct('(') => {
                let f = match i.checked_sub(1).map(|j| &toks[j]) {
                    Some(Tok::Word(w)) => w.clone(),
                    _ => String::new(),
                };
                calls.push((f, 0));
            }
            Tok::Punct('{') | Tok::Punct('[') => calls.push((String::new(), 0)),
            Tok::Punct(')') | Tok::Punct('}') | Tok::Punct(']') => {
                calls.pop();
            }
            Tok::Punct(',') => {
                if let Some(c) = calls.last_mut() {
                    c.1 += 1;
                }
            }
            Tok::Punct(';') => calls.clear(),
            Tok::Str(a, b, _) => {
                // the second argument of changeUserPassword(user, pw) / auth(user, pw)
                if calls.last().is_some_and(|(f, n)| *n == 1 && matches!(f.as_str(), "changeuserpassword" | "auth")) {
                    cut.push((*a, *b));
                    continue;
                }
                // what comes before, skipping = ( :
                let mut j = i;
                let mut prev: Vec<&Tok> = Vec::new();
                while j > 0 && prev.len() < 6 {
                    j -= 1;
                    match &toks[j] {
                        Tok::Punct('=') | Tok::Punct('(') | Tok::Punct(':') => {}
                        Tok::Punct(';') => break,
                        x => prev.push(x),
                    }
                }
                let word = |t: &Tok| -> Option<String> {
                    match t {
                        Tok::Word(w) => Some(w.clone()),
                        // a quoted key: "pwd": "…"
                        Tok::Str(_, _, s) => Some(s.clone()),
                        _ => None,
                    }
                };
                // N'…' / E'…': the letter belongs to the string
                if matches!(prev.first(), Some(Tok::Word(w)) if w == "n" || w == "e") {
                    prev.remove(0);
                }
                // right after '=' in a statement about passwords
                if matches!(i.checked_sub(1).map(|j| &toks[j]), Some(Tok::Punct('='))) && with_password.contains(&stmt_of[i]) {
                    cut.push((*a, *b));
                    continue;
                }
                let Some(w1) = prev.first().and_then(|t| word(t)) else { continue };
                // password, pwd, secret… also as the end of a longer key: OLD_PASSWORD,
                // SOURCE_PASSWORD, MASTER_PASSWORD (not a function: changeUserPassword(…))
                if SECRET_WORDS.iter().any(|s| w1 == *s || w1.strip_suffix(s).is_some_and(|k| k.ends_with('_'))) {
                    cut.push((*a, *b));
                } else if (w1 == "by" || w1 == "as") && prev.iter().skip(1).take(4).any(|t| matches!(t, Tok::Word(w) if w == "identified")) {
                    cut.push((*a, *b));
                } else if w1 == "replace" && with_identified.contains(&stmt_of[i]) {
                    cut.push((*a, *b));
                }
            }
            _ => {}
        }
    }
    // PASSWORD = 0x… (a hash written without quotes)
    let words = word_spans(text);
    for k in 0..words.len() {
        let (a, b) = words[k];
        if text[a..b].eq_ignore_ascii_case("password") {
            // one already hidden (has_hidden_password)
            let rest = &text[b..];
            let skip = rest.len() - rest.trim_start_matches(|ch: char| ch.is_whitespace() || ch == '=').len();
            if rest[skip..].starts_with("***") {
                cut.push((b + skip, b + skip + 3));
                continue;
            }
            if k + 1 >= words.len() {
                continue;
            }
            let (c, d) = words[k + 1];
            let between = &text[b..c];
            if text[c..d].to_lowercase().starts_with("0x") && between.chars().all(|ch| ch.is_whitespace() || ch == '=') {
                cut.push((c, d));
            }
        }
    }
    cut.sort();
    cut
}

fn apply_cuts(text: &str, cut: Vec<(usize, usize)>) -> String {
    if cut.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for (a, b) in cut {
        if a < pos {
            continue;
        }
        out.push_str(&text[pos..a]);
        let q = text.as_bytes()[a];
        if q == b'\'' || q == b'"' {
            out.push(q as char);
            out.push_str("***");
            out.push(q as char);
        } else {
            out.push_str("***");
        }
        pos = b;
    }
    out.push_str(&text[pos..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_written_in_the_language_on_screen() {
        use crate::i18n::{Lang, with_lang};
        use chrono::{Local, TimeZone};
        let at = |y, m, d| Local.with_ymd_and_hms(y, m, d, 15, 6, 7).unwrap().timestamp_millis();
        let old = at(2020, 12, 9);
        assert_eq!([Lang::It, Lang::En].map(|l| with_lang(l, || when(old))), ["09/12/2020 15:06:07", "2020-12-09 15:06:07"]);
        let now = Local::now().timestamp_millis();
        assert!(with_lang(Lang::It, || when(now)).starts_with("oggi "));
        assert!(with_lang(Lang::En, || when(now)).starts_with("today "));
    }

    /// Password-setting statements beyond the usual ones: the passwords never reach history.db.
    #[test]
    fn redacts_other_password_syntaxes() {
        let cases = [
            ("SET PASSWORD FOR 'app'@'%' = 'Segreta1'", "SET PASSWORD FOR 'app'@'%' = '***'"),
            ("set password for app = 'Segreta1'", "set password for app = '***'"),
            ("ALTER LOGIN app WITH PASSWORD='Nuova1' OLD_PASSWORD='Vecchia1'", "ALTER LOGIN app WITH PASSWORD='***' OLD_PASSWORD='***'"), // controllo-pubblico:ok
            ("ALTER USER 'u'@'%' IDENTIFIED BY 'Nuova2' REPLACE 'Vecchia2'", "ALTER USER 'u'@'%' IDENTIFIED BY '***' REPLACE '***'"),
            ("CHANGE REPLICATION SOURCE TO SOURCE_HOST='db', SOURCE_PASSWORD='Rep1'", "CHANGE REPLICATION SOURCE TO SOURCE_HOST='db', SOURCE_PASSWORD='***'"), // controllo-pubblico:ok
            ("CHANGE MASTER TO MASTER_PASSWORD = 'Rep2'", "CHANGE MASTER TO MASTER_PASSWORD = '***'"),
            ("SELECT dblink_connect('host=db.example.test user=u password=Conn1')", "SELECT dblink_connect('host=db.example.test user=u password=***')"), // controllo-pubblico:ok
            ("CREATE SERVER s FOREIGN DATA WRAPPER postgres_fdw OPTIONS (host 'h', password 'Fdw1')", "CREATE SERVER s FOREIGN DATA WRAPPER postgres_fdw OPTIONS (host 'h', password '***')"),
        ];
        for (sql, want) in cases {
            assert_eq!(redact(sql), want, "{sql}");
            assert!(has_hidden_password(&redact(sql)), "{sql}");
        }
        // statements without passwords stay as they are
        for sql in ["SELECT nome FROM clienti WHERE nome = 'mario'", "UPDATE t SET note = 'replace me' WHERE id = 1", "SELECT 'a=b c=d'"] {
            assert_eq!(redact(sql), sql);
        }
        // a REPLACE outside of IDENTIFIED BY is ordinary text
        assert_eq!(redact("SELECT REPLACE('abc', 'b', 'x')"), "SELECT REPLACE('abc', 'b', 'x')");
    }

    /// history.db is readable only by the user, also when it already existed.
    #[test]
    fn history_file_is_private() {
        let dir = std::env::temp_dir().join(format!("dbnova-history-private-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("history.db");
        drop(open_db(Some(&f)).unwrap());
        assert!(f.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
            drop(open_db(Some(&f)).unwrap());
            assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600, "an older file is fixed");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn redacts_sql_passwords() {
        let cases = [
            ("CREATE USER 'mario'@'%' IDENTIFIED BY 'Segreta1!';", "CREATE USER 'mario'@'%' IDENTIFIED BY '***';"),
            ("alter user mario identified with mysql_native_password by 'x''y'", "alter user mario identified with mysql_native_password by '***'"),
            ("ALTER USER m IDENTIFIED WITH caching_sha2_password AS '$A$005$hash'", "ALTER USER m IDENTIFIED WITH caching_sha2_password AS '***'"),
            ("CREATE USER mario WITH PASSWORD 'pg-pass' CREATEDB", "CREATE USER mario WITH PASSWORD '***' CREATEDB"),
            ("ALTER ROLE mario ENCRYPTED PASSWORD 'md5abc'", "ALTER ROLE mario ENCRYPTED PASSWORD '***'"),
            ("CREATE LOGIN mario WITH PASSWORD = N'Ms$ql', CHECK_POLICY = OFF", "CREATE LOGIN mario WITH PASSWORD = N'***', CHECK_POLICY = OFF"),
            ("SET PASSWORD = 'nuova'", "SET PASSWORD = '***'"),
            ("SET PASSWORD FOR 'mario'@'localhost' = PASSWORD('vecchio')", "SET PASSWORD FOR 'mario'@'localhost' = PASSWORD('***')"),
            ("CREATE LOGIN m WITH PASSWORD = 0x0200ABCDEF HASHED", "CREATE LOGIN m WITH PASSWORD = *** HASHED"),
            ("CREATE USER a IDENTIFIED BY 'p1'; SELECT 'p2'", "CREATE USER a IDENTIFIED BY '***'; SELECT 'p2'"),
        ];
        for (input, want) in cases {
            assert_eq!(redact(input), want, "{input}");
        }
    }

    #[test]
    fn redacts_mongo_passwords() {
        assert_eq!(
            redact(r#"db.createUser({user: "mario", pwd: "Segreta", roles: ["readWrite"]})"#),
            r#"db.createUser({user: "mario", pwd: "***", roles: ["readWrite"]})"#
        );
        assert_eq!(redact(r#"db.updateUser("mario", {"pwd": 'nuova'})"#), r#"db.updateUser("mario", {"pwd": '***'})"#);
        assert_eq!(redact(r#"db.changeUserPassword("mario", "nuova")"#), r#"db.changeUserPassword("mario", "***")"#);
        assert_eq!(redact(r#"db.runCommand({createUser: "m", pwd: "x\"y", roles: []})"#), r#"db.runCommand({createUser: "m", pwd: "***", roles: []})"#);
    }

    #[test]
    fn knows_hidden_passwords() {
        assert!(has_hidden_password(&redact("CREATE USER a IDENTIFIED BY 'x'")));
        assert!(has_hidden_password(&redact("CREATE LOGIN m WITH PASSWORD = 0x0200AB HASHED")));
        assert!(!has_hidden_password("CREATE USER a IDENTIFIED BY 'x'"));
        assert!(!has_hidden_password("SELECT '***'"));
    }

    #[test]
    fn leaves_other_text_alone() {
        for s in [
            "SELECT * FROM utenti WHERE nome = 'password'",
            "SELECT password FROM utenti ORDER BY 'x'",
            "db.utenti.find({nome: \"mario\"})",
            "UPDATE t SET note = 'identified by' WHERE id = 1",
            "-- password 'x' nel commento\nSELECT 1",
        ] {
            assert_eq!(redact(s), s);
        }
    }

    fn entry(text: &str, conn: u64, at: i64, outcome: Outcome) -> Entry {
        Entry { id: 0, at, conn_id: Some(conn), conn_name: format!("c{conn}"), database: "db".into(), text: text.into(), ms: 5, rows: Some(1), outcome }
    }

    fn wait(h: &mut History, g: u64) -> (Vec<Entry>, usize) {
        for _ in 0..500 {
            if let Some((n, r)) = h.results() {
                if n == g {
                    return r.unwrap();
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("nessuna risposta dalla cronologia");
    }

    #[test]
    fn stores_searches_and_prunes() {
        let dir = std::env::temp_dir().join(format!("dbnova-hist-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("history.db");
        let _ = std::fs::remove_file(&file);
        let now = chrono::Utc::now().timestamp_millis();
        let mut h = History::open(Some(file.clone()), Keep { days: 0, max: 0 }, None);
        assert!(h.available());
        h.add(vec![
            entry("SELECT * FROM gestionefatture", 1, now - 10 * 86_400_000, Outcome::Ok),
            entry("SELECT 50%_sconto", 1, now - 1000, Outcome::Error),
            entry("db.fatture.find({})", 2, now, Outcome::Cancelled),
        ]);
        let g = h.query(Filter::default());
        let (all, total) = wait(&mut h, g);
        assert_eq!(total, 3);
        assert_eq!(all[0].text, "db.fatture.find({})", "the newest first");
        let g = h.query(Filter { text: "FATTURE select".into(), ..Default::default() });
        assert_eq!(wait(&mut h, g).1, 1);
        let g = h.query(Filter { text: "50%_".into(), ..Default::default() });
        assert_eq!(wait(&mut h, g).1, 1);
        let g = h.query(Filter { text: "%".into(), ..Default::default() });
        assert_eq!(wait(&mut h, g).1, 1, "% is looked for as it is");
        let g = h.query(Filter { conn: Some(1), since: Some(now - 86_400_000), ..Default::default() });
        assert_eq!(wait(&mut h, g).1, 1);
        let g = h.query(Filter { outcome: Some(Outcome::Cancelled), ..Default::default() });
        let (c, _) = wait(&mut h, g);
        assert_eq!(c.len(), 1);
        h.delete(c[0].id);
        let g = h.query(Filter::default());
        assert_eq!(wait(&mut h, g).1, 2);
        // 7 days: the entry of 10 days ago goes; at most 1 entry: only the newest stays
        h.prune(Keep { days: 7, max: 0 });
        let g = h.query(Filter::default());
        assert_eq!(wait(&mut h, g).1, 1);
        h.add(vec![entry("SELECT 2", 3, now, Outcome::Ok), entry("SELECT 3", 3, now, Outcome::Ok)]);
        h.prune(Keep { days: 0, max: 1 });
        let g = h.query(Filter::default());
        let (v, n) = wait(&mut h, g);
        assert_eq!((n, v[0].text.as_str()), (1, "SELECT 3"));
        // a second opening (another Dbnova) reads the same file
        drop(h);
        let mut h2 = History::open(Some(file.clone()), Keep { days: 0, max: 0 }, None);
        let g = h2.query(Filter::default());
        assert_eq!(wait(&mut h2, g).1, 1);
        h2.clear();
        let g = h2.query(Filter::default());
        assert_eq!(wait(&mut h2, g).1, 0);
        drop(h2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_old_entries() {
        let old = vec![
            crate::model::HistoryEntry { connection: "Locale".into(), text: "CREATE USER x IDENTIFIED BY 'pw'".into(), when: "02/01 10:00:00".into(), ok: true, ms: 12 },
            crate::model::HistoryEntry { connection: "Sparita".into(), text: "SELECT 1".into(), when: "illeggibile".into(), ok: false, ms: 3 },
        ];
        let v = from_old(&old, |n| (n == "Locale").then_some(7));
        assert_eq!(v.len(), 2);
        // oldest first: the list was newest first
        assert_eq!(v[1].conn_id, Some(7));
        assert_eq!(v[1].text, "CREATE USER x IDENTIFIED BY '***'");
        assert_eq!(v[1].outcome, Outcome::Ok);
        assert_eq!(v[0].conn_id, None);
        assert_eq!(v[0].outcome, Outcome::Error);
        assert!(v[1].at <= chrono::Utc::now().timestamp_millis());
    }
}
