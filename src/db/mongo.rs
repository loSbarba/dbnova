//! MongoDB sessions for every server from 2.6 to the newest.
//!
//! Everything goes through database commands (find, count, aggregate, insert, update...), so two
//! transports can carry them:
//! - the official driver, for the versions it accepts (MongoDB 4.4 and newer, up to the newest it
//!   knows), and always for replica sets and `mongodb+srv://` addresses;
//! - our own wire client (`mongo_wire`) for single servers outside that range: 2.6, 3.x, 4.0, 4.2
//!   and versions newer than the driver.

use super::mongo_wire::{self, WireClient, WireError};
use super::shell::{self, ShellCmd};
use super::*;
use mongodb::bson::oid::ObjectId;
use mongodb::bson::{Bson, Document, doc};
use mongodb::options::ClientOptions;
use mongodb::Client;
use serde_json::Value;
use std::time::Duration;
use tokio::runtime::Runtime;

/// Wire versions the official driver accepts (mongodb 3.10: DRIVER_MIN/MAX_WIRE_VERSION).
const DRIVER_MIN_WIRE: i32 = 9;
const DRIVER_MAX_WIRE: i32 = 29;

// ------------------------------------------------------------------------- connection settings

#[derive(Clone, Debug, Default)]
pub struct Target {
    pub hosts: Vec<(String, u16)>,
    pub user: String,
    pub pass: String,
    pub auth_source: String,
    pub mechanism: String,
    pub tls: bool,
    pub allow_invalid: bool,
    pub replica_set: String,
    pub srv: bool,
    pub database: String,
    /// "Fidati di questo certificato": the only certificate accepted (direct client)
    pub pin: Option<String>,
    /// a certificate authority file (PEM)
    pub ca_file: String,
}

impl Target {
    /// The TLS settings for the direct client, or None without TLS.
    fn tls_config(&self) -> Result<Option<std::sync::Arc<rustls::ClientConfig>>, String> {
        if !self.tls && self.pin.is_none() {
            return Ok(None);
        }
        Ok(Some(std::sync::Arc::new(super::tls::rustls_config(self.pin.as_deref(), self.allow_invalid, &self.ca_file)?)))
    }
}

fn pct(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn unpct(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Reads a `mongodb://` or `mongodb+srv://` address.
pub fn parse_uri(uri: &str) -> Result<Target, String> {
    let uri = uri.trim();
    let (srv, rest) = if let Some(r) = uri.strip_prefix("mongodb+srv://") {
        (true, r)
    } else if let Some(r) = uri.strip_prefix("mongodb://") {
        (false, r)
    } else {
        return Err(t!("L'indirizzo deve iniziare con mongodb:// o mongodb+srv://").into());
    };
    let (main, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (auth_hosts, db) = main.split_once('/').unwrap_or((main, ""));
    let (userinfo, hosts) = match auth_hosts.rsplit_once('@') {
        Some((u, h)) => (Some(u), h),
        None => (None, auth_hosts),
    };
    let mut t = Target { srv, database: unpct(db), ..Default::default() };
    if let Some(u) = userinfo {
        let (user, pass) = u.split_once(':').unwrap_or((u, ""));
        t.user = unpct(user);
        t.pass = unpct(pass);
    }
    for h in hosts.split(',').filter(|h| !h.is_empty()) {
        let (host, port) = match h.rsplit_once(':') {
            Some((a, p)) if !a.ends_with(']') || h.starts_with('[') => (a.trim_matches(['[', ']']).to_string(), p.parse().unwrap_or(27017)),
            _ => (h.to_string(), 27017),
        };
        t.hosts.push((host, port));
    }
    for kv in query.split('&').filter(|s| !s.is_empty()) {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        let v = unpct(v);
        match k.to_ascii_lowercase().as_str() {
            "authsource" => t.auth_source = v,
            "authmechanism" => t.mechanism = v,
            "tls" | "ssl" => t.tls = v == "true",
            "tlsallowinvalidcertificates" | "tlsinsecure" => t.allow_invalid = v == "true",
            "replicaset" => t.replica_set = v,
            _ => {}
        }
    }
    if t.auth_source.is_empty() {
        t.auth_source = if t.database.is_empty() { "admin".into() } else { t.database.clone() };
    }
    Ok(t)
}

pub fn target_from(cfg: &ConnectionConfig) -> Result<Target, String> {
    let mut t = target_settings(cfg)?;
    t.pin = cfg.cert_sha256.clone().filter(|p| !p.is_empty());
    t.ca_file = cfg.ca_file.trim().to_string();
    Ok(t)
}

fn target_settings(cfg: &ConnectionConfig) -> Result<Target, String> {
    if cfg.use_url && !cfg.url.trim().is_empty() {
        return parse_uri(&cfg.url);
    }
    Ok(Target {
        hosts: vec![(cfg.host.trim().to_string(), if cfg.port == 0 { 27017 } else { cfg.port })],
        user: cfg.user.clone(),
        pass: cfg.password.clone(),
        auth_source: if cfg.auth_db.trim().is_empty() { "admin".into() } else { cfg.auth_db.trim().into() },
        mechanism: if cfg.auth_mechanism.starts_with("SCRAM") || cfg.auth_mechanism == "MONGODB-CR" { cfg.auth_mechanism.clone() } else { String::new() },
        tls: cfg.tls,
        allow_invalid: cfg.trust_server_cert,
        replica_set: cfg.replica_set.trim().to_string(),
        srv: false,
        database: cfg.database.trim().to_string(),
        ..Default::default()
    })
}

/// The address for the official driver.
pub fn build_uri(cfg: &ConnectionConfig) -> String {
    if cfg.use_url && !cfg.url.trim().is_empty() {
        return cfg.url.trim().to_string();
    }
    let mut uri = String::from("mongodb://");
    if !cfg.user.is_empty() {
        uri.push_str(&pct(&cfg.user));
        if !cfg.password.is_empty() {
            uri.push(':');
            uri.push_str(&pct(&cfg.password));
        }
        uri.push('@');
    }
    uri.push_str(&cfg.host);
    uri.push(':');
    uri.push_str(&(if cfg.port == 0 { 27017 } else { cfg.port }).to_string());
    uri.push('/');
    let mut params: Vec<String> = Vec::new();
    if !cfg.user.is_empty() {
        let src = if cfg.auth_db.trim().is_empty() { "admin" } else { cfg.auth_db.trim() };
        params.push(format!("authSource={}", pct(src)));
        if cfg.auth_mechanism.starts_with("SCRAM") {
            params.push(format!("authMechanism={}", cfg.auth_mechanism));
        }
    }
    if !cfg.replica_set.trim().is_empty() {
        params.push(format!("replicaSet={}", pct(cfg.replica_set.trim())));
    } else if cfg.direct_connection {
        params.push("directConnection=true".into());
    }
    if cfg.tls {
        params.push("tls=true".into());
        if cfg.trust_server_cert {
            params.push("tlsAllowInvalidCertificates=true".into());
        } else if !cfg.ca_file.trim().is_empty() {
            params.push(format!("tlsCAFile={}", pct(cfg.ca_file.trim())));
        }
    }
    if !params.is_empty() {
        uri.push('?');
        uri.push_str(&params.join("&"));
    }
    uri
}

// ------------------------------------------------------------------------- transports

enum Backend {
    Driver { rt: Runtime, client: Client },
    Wire { client: WireClient, target: Target, timeout: Duration },
}

impl Backend {
    fn command(&mut self, db: &str, cmd: Document) -> DbResult<Document> {
        match self {
            Backend::Driver { rt, client } => {
                let database = client.database(db);
                let r = rt.block_on(async { database.run_command(cmd).await }).map_err(|e| driver_err(&e))?;
                mongo_wire::check_ok(&r)?;
                Ok(r)
            }
            Backend::Wire { client, target, timeout } => {
                let first = client.command(db, cmd.clone());
                again_if_lost(first, || {
                    *client = wire_connect(target, *timeout)?.0;
                    Ok(client.command(db, cmd)?)
                })
            }
        }
    }
}

/// The server closed an idle connection: open a new one and try once more.
fn again_if_lost<T>(first: Result<T, WireError>, retry: impl FnOnce() -> DbResult<T>) -> DbResult<T> {
    match first {
        Err(WireError::Lost(_)) => retry(),
        r => Ok(r?),
    }
}

fn driver_err(e: &mongodb::error::Error) -> String {
    let s = e.to_string();
    if s.contains("wire version") {
        tf!("{errore}\n(versione del server non supportata dal driver ufficiale)", errore = s)
    } else {
        s
    }
}

fn wire_connect(t: &Target, timeout: Duration) -> DbResult<(WireClient, String)> {
    let (host, port) = t.hosts.first().cloned().ok_or(t!("Nessun server indicato"))?;
    let mut c = WireClient::connect(&host, port, timeout, t.tls_config()?)?;
    let mut how = String::new();
    if !t.user.is_empty() {
        how = c.authenticate(&t.mechanism, &t.user, &t.pass, &t.auth_source)?;
    }
    Ok((c, how))
}

pub struct MongoSession {
    be: Backend,
    wire: i32,
    current_db: String,
    configured_db: String,
    show_all: bool,
    read_only: bool,
    version: String,
    via: String,
    /// this session's own application name, to find its operations for killOp
    app_name: String,
    /// time limit passed to the server with reads (maxTimeMS); 0 = none
    max_time_ms: u64,
}

/// A name no other session shares ("dbnova-<process>-<n>").
fn session_app_name() -> String {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    format!("dbnova-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst))
}

// ------------------------------------------------------------------------- values

/// Shows a BSON value in a grid cell.
pub fn bson_cell(b: &Bson) -> Option<String> {
    match b {
        Bson::Null | Bson::Undefined => None,
        Bson::String(s) => Some(s.clone()),
        Bson::Int32(i) => Some(i.to_string()),
        Bson::Int64(i) => Some(i.to_string()),
        Bson::Double(d) => Some(d.to_string()),
        Bson::Boolean(b) => Some(b.to_string()),
        Bson::ObjectId(o) => Some(format!("ObjectId(\"{}\")", o.to_hex())),
        Bson::DateTime(d) => Some(d.try_to_rfc3339_string().unwrap_or_else(|_| d.to_string())),
        Bson::Decimal128(d) => Some(d.to_string()),
        other => Some(other.clone().into_relaxed_extjson().to_string()),
    }
}

pub fn docs_to_result(title: &str, docs: Vec<Document>, max_rows: usize) -> ResultSet {
    let truncated = docs.len() > max_rows;
    let docs: Vec<Document> = docs.into_iter().take(max_rows).collect();
    let mut columns: Vec<String> = Vec::new();
    for d in &docs {
        for k in d.keys() {
            if !columns.iter().any(|c| c == k) {
                if k == "_id" {
                    columns.insert(0, k.clone());
                } else {
                    columns.push(k.clone());
                }
            }
        }
    }
    let rows = docs.iter().map(|d| columns.iter().map(|c| d.get(c).and_then(bson_cell)).collect()).collect();
    let documents = docs.iter().map(|d| pretty_json(&edit_json(&Bson::Document(d.clone())))).collect();
    ResultSet { title: title.into(), columns, rows, documents: Some(documents), truncated, ..Default::default() }
}

/// Relaxed extended JSON, except that 64-bit integers keep their type (`{"$numberLong": "…"}`),
/// so a document shown in the document views can be edited and written back unchanged.
/// Deeper than `mongo_wire::MAX_DEPTH` levels (never from a real server) shows a placeholder.
pub fn edit_json(b: &Bson) -> Value {
    fn go(b: &Bson, depth: usize) -> Value {
        if depth > super::mongo_wire::MAX_DEPTH {
            return Value::String(crate::i18n::tr(TOO_DEEP).into());
        }
        match b {
            Bson::Int64(i) => serde_json::json!({ "$numberLong": i.to_string() }),
            Bson::Document(d) => Value::Object(d.iter().map(|(k, v)| (k.clone(), go(v, depth + 1))).collect()),
            Bson::Array(a) => Value::Array(a.iter().map(|v| go(v, depth + 1)).collect()),
            other => other.clone().into_relaxed_extjson(),
        }
    }
    go(b, 0)
}

/// What stands for a part nested deeper than the views show.
const TOO_DEEP: &str = tn!("… (annidamento troppo profondo)");

/// Indented JSON that stays short: extended-JSON wrappers (`{"$oid": "…"}`) and short lists of
/// plain values stay on one line, the way MongoDB Compass shows documents.
pub fn pretty_json(v: &Value) -> String {
    fn compact(v: &Value) -> Option<String> {
        match v {
            Value::Object(m) if m.len() == 1 && m.keys().all(|k| k.starts_with('$')) => Some(v.to_string().replacen("\":", "\": ", 1)),
            Value::Object(m) if m.is_empty() => Some("{}".into()),
            Value::Array(a) if a.is_empty() => Some("[]".into()),
            Value::Array(a) if a.len() <= 8 && a.iter().all(|x| !x.is_object() && !x.is_array()) => {
                let s = format!("[{}]", a.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", "));
                (s.len() <= 70).then_some(s)
            }
            Value::Object(_) | Value::Array(_) => None,
            other => Some(other.to_string()),
        }
    }
    fn write(v: &Value, ind: usize, out: &mut String) {
        if ind > super::mongo_wire::MAX_DEPTH {
            out.push_str(&Value::String(crate::i18n::tr(TOO_DEEP).into()).to_string());
            return;
        }
        if let Some(s) = compact(v) {
            out.push_str(&s);
            return;
        }
        let pad = "  ".repeat(ind + 1);
        match v {
            Value::Object(m) => {
                out.push_str("{\n");
                for (i, (k, x)) in m.iter().enumerate() {
                    out.push_str(&pad);
                    out.push_str(&Value::String(k.clone()).to_string());
                    out.push_str(": ");
                    write(x, ind + 1, out);
                    out.push_str(if i + 1 < m.len() { ",\n" } else { "\n" });
                }
                out.push_str(&"  ".repeat(ind));
                out.push('}');
            }
            Value::Array(a) => {
                out.push_str("[\n");
                for (i, x) in a.iter().enumerate() {
                    out.push_str(&pad);
                    write(x, ind + 1, out);
                    out.push_str(if i + 1 < a.len() { ",\n" } else { "\n" });
                }
                out.push_str(&"  ".repeat(ind));
                out.push(']');
            }
            _ => {}
        }
    }
    let mut out = String::new();
    write(v, 0, &mut out);
    out
}

/// A document typed in the document editor: JSON, extended JSON or shell syntax
/// (`ObjectId("…")`, `ISODate("…")`, keys without quotes).
pub fn parse_doc_text(text: &str) -> DbResult<Document> {
    let json = shell::js_to_json(text).map_err(|e| tf!("Documento non valido: {errore}", errore = e))?;
    let v: Value = serde_json::from_str(&json).map_err(|e| tf!("Documento non valido: {errore}", errore = e))?;
    to_doc(Some(&v))
}

/// The `_id` of a document as shown in the document views (extended JSON), for the grid's
/// saves: it is read back exactly with `parse_id_text`. None when the document has no `_id`.
pub fn row_id_text(document: &str) -> Option<String> {
    let v: Value = serde_json::from_str(document).ok()?;
    v.get("_id").map(|id| id.to_string())
}

/// The filter of a grid save: only `_id`, from its extended JSON (`row_id_text`), never from a
/// cell's text.
fn key_filter(key: &Values) -> DbResult<Document> {
    match key.as_slice() {
        [(k, Some(text))] if k == "_id" => Ok(doc! {"_id": parse_id_text(text)?}),
        _ => Err(t!("Questo documento non ha _id (o la vista non lo mostra): modificalo o eliminalo dalla vista documenti").into()),
    }
}

fn parse_id_text(text: &str) -> DbResult<Bson> {
    let v: Value = serde_json::from_str(text).map_err(|e| tf!("_id non valido: {errore}", errore = e))?;
    Bson::try_from(v).map_err(|e| tf!("_id non valido: {errore}", errore = e))
}

fn to_doc(v: Option<&Value>) -> DbResult<Document> {
    match v {
        None | Some(Value::Null) => Ok(Document::new()),
        Some(v) => match Bson::try_from(v.clone()).map_err(|e| e.to_string())? {
            Bson::Document(d) => Ok(d),
            _ => Err(t!("Atteso un oggetto { … }").into()),
        },
    }
}

fn to_docs(v: &[Value]) -> DbResult<Vec<Document>> {
    if let Some(Value::Array(a)) = v.first() {
        return a.iter().map(|x| to_doc(Some(x))).collect();
    }
    v.iter().map(|x| to_doc(Some(x))).collect()
}

fn one_value(title: &str, col: &str, v: String) -> ResultSet {
    ResultSet { title: title.into(), columns: vec![col.into()], rows: vec![vec![Some(v)]], ..Default::default() }
}

fn num(d: &Document, k: &str) -> i64 {
    match d.get(k) {
        Some(Bson::Int32(i)) => *i as i64,
        Some(Bson::Int64(i)) => *i,
        Some(Bson::Double(f)) => *f as i64,
        _ => 0,
    }
}

fn bson_type(b: &Bson) -> &'static str {
    match b {
        Bson::Double(_) => "double",
        Bson::String(_) => "string",
        Bson::Array(_) => "array",
        Bson::Document(_) => "object",
        Bson::Boolean(_) => "bool",
        Bson::Null => "null",
        Bson::Int32(_) => "int",
        Bson::Int64(_) => "long",
        Bson::ObjectId(_) => "objectId",
        Bson::DateTime(_) => "date",
        Bson::Decimal128(_) => "decimal",
        Bson::Binary(_) => "binary",
        Bson::RegularExpression(_) => "regex",
        Bson::Timestamp(_) => "timestamp",
        _ => t!("altro"),
    }
}

/// A grid cell's text back to a BSON value: `ObjectId("…")`, numbers, true/false, {…} and […]
/// are read as such; anything else stays text.
pub fn parse_cell(v: &Option<String>) -> Bson {
    let Some(s) = v else { return Bson::Null };
    let t = s.trim();
    if t.is_empty() {
        return Bson::String(s.clone());
    }
    let looks_typed = t.starts_with('{')
        || t.starts_with('[')
        || t.starts_with("ObjectId(")
        || t.starts_with("ISODate(")
        || t.starts_with("NumberLong(")
        || t == "true"
        || t == "false"
        || t.parse::<f64>().is_ok();
    if looks_typed {
        if let Ok(json) = shell::js_to_json(t) {
            if let Ok(v) = serde_json::from_str::<Value>(&json) {
                if let Ok(b) = Bson::try_from(v) {
                    return b;
                }
            }
        }
    }
    if let Ok(d) = chrono::DateTime::parse_from_rfc3339(t) {
        return Bson::DateTime(mongodb::bson::DateTime::from_millis(d.timestamp_millis()));
    }
    Bson::String(s.clone())
}

fn values_doc(v: &Values, skip_null: bool) -> Document {
    let mut d = Document::new();
    for (k, val) in v {
        if skip_null && val.is_none() {
            continue;
        }
        d.insert(k.clone(), parse_cell(val));
    }
    d
}

fn with_id(mut d: Document) -> Document {
    if !d.contains_key("_id") {
        let mut n = doc! {"_id": ObjectId::new()};
        n.extend(d);
        d = n;
    }
    d
}

const WRITE_METHODS: &[&str] = &[
    "insertOne", "insertMany", "insert", "updateOne", "updateMany", "update", "replaceOne", "deleteOne",
    "deleteMany", "remove", "drop", "createIndex", "dropIndex", "renameCollection", "ensureIndex",
];

// ------------------------------------------------------------------------- session

impl MongoSession {
    pub fn open(cfg: &ConnectionConfig) -> DbResult<Self> {
        let mut target = target_from(cfg)?;
        if let Some(v) = cfg.via {
            // through the SSH tunnel: one server, and TLS (with the real name) is done by the tunnel
            target.hosts = vec![(v.ip().to_string(), v.port())];
            target.tls = false;
            target.pin = None;
            target.srv = false;
            target.replica_set.clear();
        }
        let timeout = Duration::from_millis(cfg.connect_timeout_ms);
        let cluster = target.srv || target.hosts.len() > 1 || !target.replica_set.is_empty();
        // a single server: ask it which protocol it speaks before choosing the transport
        let probe = if cluster { None } else { Some(wire_connect(&Target { user: String::new(), ..target.clone() }, timeout)) };
        let wire = match &probe {
            Some(Ok((c, _))) => c.max_wire,
            Some(Err(e)) => return Err(e.clone()),
            None => DRIVER_MIN_WIRE,
        };
        let app_name = session_app_name();
        // a pinned certificate is checked by the direct client only (the driver takes CA files)
        let pinned = target.pin.is_some() && !cluster;
        let (be, via) = if !pinned && (cluster || (DRIVER_MIN_WIRE..=DRIVER_MAX_WIRE).contains(&wire)) {
            let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().map_err(|e| e.to_string())?;
            // "localhost" hosts: the address that answers (IPv4 or IPv6); mongodb+srv:// untouched
            let uri = match cfg.via {
                Some(v) => super::net::tunnel_mongo_uri(&build_uri(cfg), v),
                None => super::net::localize_mongo_uri(&build_uri(cfg), |p| super::net::race_localhost(p, super::net::LOCALHOST_TIMEOUT))?,
            };
            let client = rt.block_on(async {
                let mut opts = ClientOptions::parse(&uri).await.map_err(|e| e.to_string())?;
                opts.connect_timeout = Some(timeout);
                opts.server_selection_timeout = Some(timeout);
                opts.app_name = Some(app_name.clone());
                Client::with_options(opts).map_err(|e| e.to_string())
            })?;
            (Backend::Driver { rt, client }, t!("driver ufficiale").to_string())
        } else {
            let (client, how) = wire_connect(&target, timeout)?;
            let via = if how.is_empty() { t!("protocollo diretto").to_string() } else { tf!("protocollo diretto, accesso {metodo}", metodo = how) };
            (Backend::Wire { client, target: target.clone(), timeout }, via)
        };
        let configured_db = target.database.clone();
        let mut s = Self {
            be,
            wire,
            current_db: if configured_db.is_empty() { "test".into() } else { configured_db.clone() },
            show_all: cfg.show_all_databases || configured_db.is_empty(),
            configured_db,
            read_only: cfg.read_only,
            version: String::new(),
            via,
            app_name,
            max_time_ms: 0,
        };
        let info = s.be.command("admin", doc! {"buildInfo": 1})?;
        s.version = info.get_str("version").unwrap_or("?").to_string();
        if let Ok(arr) = info.get_array("versionArray") {
            // driver path: learn the real wire level from the version, for the old-command fallbacks
            if let (Some(Bson::Int32(a)), Some(Bson::Int32(b))) = (arr.first(), arr.get(1)) {
                if cluster {
                    s.wire = if (*a, *b) >= (4, 4) { 9 } else { 7 };
                }
            }
        }
        Ok(s)
    }

    fn cmd(&mut self, db: &str, mut c: Document) -> DbResult<Document> {
        // with a time limit the server stops reads by itself (maxTimeMS, MongoDB 2.6+)
        if self.max_time_ms > 0 {
            let first = c.keys().next().cloned().unwrap_or_default();
            if ["find", "aggregate", "count", "distinct"].contains(&first.as_str()) && !c.contains_key("maxTimeMS") {
                c.insert("maxTimeMS", self.max_time_ms as i64);
            }
        }
        self.be.command(db, c)
    }

    /// The documents of a command's cursor (first batch, then more while needed).
    fn drain(&mut self, db: &str, reply: Document, max: usize) -> DbResult<Vec<Document>> {
        let Ok(cur) = reply.get_document("cursor") else { return Ok(vec![]) };
        let mut docs: Vec<Document> = cur
            .get_array("firstBatch")
            .map(|a| a.iter().filter_map(|b| b.as_document().cloned()).collect())
            .unwrap_or_default();
        let mut id = num(cur, "id");
        let ns = cur.get_str("ns").unwrap_or("").to_string();
        let coll = ns.split_once('.').map(|x| x.1.to_string()).unwrap_or_default();
        // getMore as a command exists from 3.2
        while id != 0 && docs.len() < max && self.wire >= 4 && !coll.is_empty() {
            let r = self.cmd(db, doc! {"getMore": id, "collection": &coll, "batchSize": (max - docs.len()).min(10_000) as i32})?;
            let Ok(c) = r.get_document("cursor") else { break };
            let batch: Vec<Document> = c.get_array("nextBatch").map(|a| a.iter().filter_map(|b| b.as_document().cloned()).collect()).unwrap_or_default();
            id = num(c, "id");
            if batch.is_empty() {
                break;
            }
            docs.extend(batch);
        }
        if id != 0 && self.wire >= 4 && !coll.is_empty() {
            let _ = self.cmd(db, doc! {"killCursors": &coll, "cursors": [id]});
        }
        Ok(docs)
    }

    fn list_databases(&mut self) -> DbResult<Vec<(String, f64)>> {
        let r = self.cmd("admin", doc! {"listDatabases": 1})?;
        Ok(r.get_array("databases")
            .map(|a| {
                a.iter()
                    .filter_map(|b| b.as_document())
                    .map(|d| (d.get_str("name").unwrap_or("?").to_string(), num(d, "sizeOnDisk") as f64))
                    .collect()
            })
            .unwrap_or_default())
    }

    fn list_collections(&mut self, db: &str) -> DbResult<Vec<String>> {
        let mut names: Vec<String> = if self.wire >= 3 {
            let mut c = doc! {"listCollections": 1};
            if self.wire >= 7 {
                c.insert("nameOnly", true);
            }
            let r = self.cmd(db, c)?;
            self.drain(db, r, usize::MAX)?.iter().filter_map(|d| d.get_str("name").ok().map(|s| s.to_string())).collect()
        } else {
            // MongoDB 2.6: the names live in system.namespaces
            let Backend::Wire { client, .. } = &mut self.be else { return Ok(vec![]) };
            client
                .legacy_find(db, "system.namespaces", Document::new(), None, None, 0, 100_000)?
                .iter()
                .filter_map(|d| d.get_str("name").ok())
                .filter_map(|n| n.strip_prefix(&format!("{db}.")).map(|s| s.to_string()))
                .filter(|n| !n.contains('$'))
                .collect()
        };
        names.retain(|n| !n.starts_with("system.") || n == "system.users");
        names.sort();
        Ok(names)
    }

    fn list_indexes(&mut self, db: &str, coll: &str) -> DbResult<Vec<Document>> {
        if self.wire >= 3 {
            match self.cmd(db, doc! {"listIndexes": coll}) {
                Ok(r) => self.drain(db, r, usize::MAX),
                Err(e) if e.contains("26") || e.contains("ns does not exist") => Ok(vec![]),
                Err(e) => Err(e),
            }
        } else {
            let Backend::Wire { client, .. } = &mut self.be else { return Ok(vec![]) };
            Ok(client.legacy_find(db, "system.indexes", doc! {"ns": format!("{db}.{coll}")}, None, None, 0, 10_000)?)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn find(&mut self, db: &str, coll: &str, filter: Document, projection: Option<Document>, sort: Option<Document>, skip: u64, limit: i64) -> DbResult<Vec<Document>> {
        if self.wire >= 4 {
            let mut c = doc! {"find": coll, "filter": filter, "limit": limit, "batchSize": limit.min(i32::MAX as i64) as i32};
            if let Some(p) = projection {
                c.insert("projection", p);
            }
            if let Some(s) = sort {
                c.insert("sort", s);
            }
            if skip > 0 {
                c.insert("skip", skip as i64);
            }
            let r = self.cmd(db, c)?;
            self.drain(db, r, limit as usize)
        } else {
            let Backend::Wire { client, .. } = &mut self.be else { return Err(t!("find non disponibile").into()) };
            Ok(client.legacy_find(db, coll, filter, projection, sort, skip as i64, limit)?)
        }
    }

    fn count(&mut self, db: &str, coll: &str, filter: Document) -> DbResult<i64> {
        let r = self.cmd(db, doc! {"count": coll, "query": filter})?;
        Ok(num(&r, "n"))
    }

    fn insert(&mut self, db: &str, coll: &str, docs: Vec<Document>) -> DbResult<(usize, Vec<Bson>)> {
        let docs: Vec<Document> = docs.into_iter().map(with_id).collect();
        let ids: Vec<Bson> = docs.iter().filter_map(|d| d.get("_id").cloned()).collect();
        let r = self.cmd(db, doc! {"insert": coll, "documents": docs})?;
        Ok((num(&r, "n") as usize, ids))
    }

    fn update(&mut self, db: &str, coll: &str, q: Document, u: Bson, multi: bool) -> DbResult<(i64, i64)> {
        let r = self.cmd(db, doc! {"update": coll, "updates": [{"q": q, "u": u, "multi": multi, "upsert": false}]})?;
        Ok((num(&r, "n"), num(&r, "nModified")))
    }

    fn delete(&mut self, db: &str, coll: &str, q: Document, one: bool) -> DbResult<i64> {
        let r = self.cmd(db, doc! {"delete": coll, "deletes": [{"q": q, "limit": if one { 1 } else { 0 }}]})?;
        Ok(num(&r, "n"))
    }

    fn run_cmd(&mut self, cmd: ShellCmd, max_rows: usize) -> DbResult<ResultSet> {
        let db = self.current_db.clone();
        match cmd {
            ShellCmd::Use(name) => {
                self.current_db = name.clone();
                Ok(ResultSet::message("use", tf!("Database corrente: {nome}", nome = name)))
            }
            ShellCmd::Version => Ok(one_value("version", "version", self.version.clone())),
            ShellCmd::ShowDbs => {
                let rows = self
                    .list_databases()?
                    .into_iter()
                    .map(|(n, s)| vec![Some(n), Some(format!("{:.2} MB", s / 1_048_576.0))])
                    .collect();
                Ok(ResultSet { title: "show dbs".into(), columns: vec!["database".into(), t!("dimensione").into()], rows, ..Default::default() })
            }
            ShellCmd::ShowCollections | ShellCmd::CollectionNames => {
                let names = self.list_collections(&db)?;
                Ok(ResultSet { title: "collections".into(), columns: vec!["collection".into()], rows: names.into_iter().map(|n| vec![Some(n)]).collect(), ..Default::default() })
            }
            ShellCmd::Stats => {
                let d = self.cmd(&db, doc! {"dbStats": 1})?;
                Ok(docs_to_result("db.stats()", vec![d], max_rows))
            }
            ShellCmd::RunCommand { admin, cmd } => {
                let d = to_doc(Some(&cmd))?;
                if self.read_only {
                    let first = d.keys().next().cloned().unwrap_or_default();
                    if ["insert", "update", "delete", "drop", "create", "createIndexes", "dropDatabase", "findAndModify"].contains(&first.as_str()) {
                        return Err(t!("Connessione in sola lettura").into());
                    }
                }
                let target = if admin { "admin".to_string() } else { db };
                let r = self.cmd(&target, d)?;
                Ok(docs_to_result("runCommand", vec![r], max_rows))
            }
            ShellCmd::Coll { name, calls } => {
                let method = calls[0].0.clone();
                if self.read_only && WRITE_METHODS.contains(&method.as_str()) {
                    return Err(t!("Connessione in sola lettura: modifiche non permesse").into());
                }
                self.run_collection(&db, &name, &calls, max_rows)
            }
        }
    }

    fn run_collection(&mut self, db: &str, name: &str, calls: &[(String, Vec<Value>)], max_rows: usize) -> DbResult<ResultSet> {
        let (method, args) = (&calls[0].0, &calls[0].1);
        let title = format!("{name}.{method}");
        match method.as_str() {
            "find" | "findOne" => {
                let filter = to_doc(args.first())?;
                let mut projection = if args.len() > 1 { Some(to_doc(args.get(1))?) } else { None };
                let mut sort: Option<Document> = None;
                let mut limit: Option<i64> = if method == "findOne" { Some(1) } else { None };
                let mut skip: u64 = 0;
                let mut count_only = false;
                for (m, a) in &calls[1..] {
                    match m.as_str() {
                        "sort" => sort = Some(to_doc(a.first())?),
                        "limit" => limit = a.first().and_then(|v| v.as_i64()).filter(|l| *l > 0),
                        "skip" => skip = a.first().and_then(|v| v.as_u64()).unwrap_or(0),
                        "projection" => projection = Some(to_doc(a.first())?),
                        "count" | "size" | "itcount" => count_only = true,
                        "pretty" | "toArray" => {}
                        other => return Err(tf!("Metodo .{metodo}() non supportato dopo find", metodo = other)),
                    }
                }
                if count_only {
                    let n = self.count(db, name, filter)?;
                    return Ok(one_value(&title, "count", n.to_string()));
                }
                let cap = (max_rows + 1) as i64;
                let lim = limit.map(|l| l.min(cap)).unwrap_or(cap);
                let docs = self.find(db, name, filter, projection, sort, skip, lim)?;
                Ok(docs_to_result(&title, docs, max_rows))
            }
            "countDocuments" | "count" | "estimatedDocumentCount" => {
                let n = self.count(db, name, to_doc(args.first())?)?;
                Ok(one_value(&title, "count", n.to_string()))
            }
            "distinct" => {
                let field = args.first().and_then(|v| v.as_str()).ok_or(t!("distinct vuole il nome del campo"))?.to_string();
                let r = self.cmd(db, doc! {"distinct": name, "key": &field, "query": to_doc(args.get(1))?})?;
                let vals = r.get_array("values").cloned().unwrap_or_default();
                Ok(ResultSet {
                    title,
                    columns: vec![field],
                    rows: vals.iter().take(max_rows).map(|b| vec![bson_cell(b)]).collect(),
                    truncated: vals.len() > max_rows,
                    ..Default::default()
                })
            }
            "aggregate" => {
                let pipeline = to_docs(args)?;
                let batch = (max_rows + 1) as i32;
                let r = self.cmd(db, doc! {"aggregate": name, "pipeline": pipeline, "cursor": {"batchSize": batch}})?;
                let docs = self.drain(db, r, max_rows + 1)?;
                Ok(docs_to_result(&title, docs, max_rows))
            }
            "insertOne" | "insert" if !matches!(args.first(), Some(Value::Array(_))) => {
                let (_, ids) = self.insert(db, name, vec![to_doc(args.first())?])?;
                let id = ids.first().and_then(bson_cell).unwrap_or_default();
                Ok(ResultSet::message(&title, tf!("Inserito 1 documento, _id = {id}", id = id)))
            }
            "insertMany" | "insert" => {
                let (n, _) = self.insert(db, name, to_docs(args)?)?;
                Ok(ResultSet::message(&title, if n == 1 { t!("Inserito 1 documento").to_string() } else { tf!("Inseriti {n} documenti", n = n) }))
            }
            "updateOne" | "updateMany" | "update" => {
                let q = to_doc(args.first())?;
                let u = match args.get(1) {
                    Some(Value::Array(a)) => Bson::Array(a.iter().map(|x| to_doc(Some(x)).map(Bson::Document)).collect::<DbResult<_>>()?),
                    other => Bson::Document(to_doc(other)?),
                };
                let multi = method == "updateMany" || (method == "update" && args.get(2).and_then(|o| o.get("multi")).and_then(|m| m.as_bool()).unwrap_or(false));
                let (n, m) = self.update(db, name, q, u, multi)?;
                Ok(ResultSet::message(&title, tf!("Documenti trovati: {trovati}, modificati: {modificati}", trovati = n, modificati = m)))
            }
            "replaceOne" => {
                let (n, m) = self.update(db, name, to_doc(args.first())?, Bson::Document(to_doc(args.get(1))?), false)?;
                Ok(ResultSet::message(&title, tf!("Documenti trovati: {trovati}, modificati: {modificati}", trovati = n, modificati = m)))
            }
            "deleteOne" => {
                let n = self.delete(db, name, to_doc(args.first())?, true)?;
                Ok(ResultSet::message(&title, if n == 1 { t!("Eliminato 1 documento").to_string() } else { tf!("Eliminati {n} documenti", n = n) }))
            }
            "deleteMany" | "remove" => {
                let n = self.delete(db, name, to_doc(args.first())?, false)?;
                Ok(ResultSet::message(&title, if n == 1 { t!("Eliminato 1 documento").to_string() } else { tf!("Eliminati {n} documenti", n = n) }))
            }
            "drop" => {
                self.cmd(db, doc! {"drop": name})?;
                Ok(ResultSet::message(&title, tf!("Raccolta {nome} eliminata", nome = name)))
            }
            "createIndex" | "ensureIndex" => {
                let keys = to_doc(args.first())?;
                let opts = if args.len() > 1 { to_doc(args.get(1))? } else { Document::new() };
                let auto = keys.iter().map(|(k, v)| format!("{k}_{}", bson_cell(v).unwrap_or_default())).collect::<Vec<_>>().join("_");
                let iname = opts.get_str("name").map(|s| s.to_string()).unwrap_or(auto);
                let mut spec = doc! {"key": keys, "name": &iname};
                // only the options the index window offers (and the shell's usual ones)
                for k in ["unique", "sparse", "expireAfterSeconds", "partialFilterExpression", "background"] {
                    if let Some(v) = opts.get(k) {
                        spec.insert(k, v.clone());
                    }
                }
                self.cmd(db, doc! {"createIndexes": name, "indexes": [spec]})?;
                Ok(ResultSet::message(&title, tf!("Indice creato: {nome}", nome = iname)))
            }
            "dropIndex" => {
                let iname = args.first().and_then(|v| v.as_str()).ok_or(t!("dropIndex vuole il nome dell'indice"))?.to_string();
                if iname == "_id_" {
                    return Err(t!("L'indice _id_ non si può eliminare").into());
                }
                self.cmd(db, doc! {"dropIndexes": name, "index": &iname})?;
                Ok(ResultSet::message(&title, tf!("Indice {nome} eliminato", nome = iname)))
            }
            "renameCollection" => {
                let to = args.first().and_then(|v| v.as_str()).ok_or(t!("renameCollection vuole il nuovo nome"))?.to_string();
                self.cmd("admin", doc! {"renameCollection": format!("{db}.{name}"), "to": format!("{db}.{to}")})?;
                Ok(ResultSet::message(&title, tf!("Raccolta rinominata in {nome}", nome = to)))
            }
            "getIndexes" => {
                let docs = self.list_indexes(db, name)?;
                Ok(docs_to_result(&title, docs, max_rows))
            }
            "stats" => {
                let d = self.cmd(db, doc! {"collStats": name})?;
                Ok(docs_to_result(&title, vec![d], max_rows))
            }
            other => Err(tf!("Metodo .{metodo}() non supportato", metodo = other)),
        }
    }
}

impl Session for MongoSession {
    fn version(&mut self) -> String {
        format!("MongoDB {} ({})", self.version, self.via)
    }

    fn ping(&mut self) -> DbResult<()> {
        self.cmd("admin", doc! {"ping": 1}).map(|_| ())
    }

    fn set_time_limit(&mut self, secs: u64) {
        self.max_time_ms = secs.saturating_mul(1000);
    }

    /// killOp on this session's running operations (found by its own application name).
    /// The direct protocol used for old servers has no second connection: None.
    fn canceller(&mut self) -> Option<Canceller> {
        let Backend::Driver { rt, client } = &self.be else { return None };
        let handle = rt.handle().clone();
        let client = client.clone();
        let app = self.app_name.clone();
        Some(std::sync::Arc::new(move || {
            handle.block_on(async {
                let admin = client.database("admin");
                let r = admin.run_command(doc! {"currentOp": true, "$ownOps": true, "appName": &app}).await.map_err(|e| driver_err(&e))?;
                let ops: Vec<Bson> = r
                    .get_array("inprog")
                    .map(|a| {
                        a.iter()
                            .filter_map(|b| b.as_document())
                            // not the currentOp asking right now
                            .filter(|d| !d.get_document("command").map(|c| c.contains_key("currentOp")).unwrap_or(false))
                            .filter_map(|d| d.get("opid").cloned())
                            .collect()
                    })
                    .unwrap_or_default();
                for op in ops {
                    admin.run_command(doc! {"killOp": 1, "op": op}).await.map_err(|e| driver_err(&e))?;
                }
                Ok(())
            })
        }))
    }

    fn kind(&self) -> DriverKind {
        DriverKind::MongoDb
    }

    fn children(&mut self, path: &[Seg]) -> DbResult<Vec<NodeInfo>> {
        match path {
            [] => {
                if !self.show_all {
                    return Ok(vec![NodeInfo::node(NodeKind::Database, self.configured_db.clone(), "", false)]);
                }
                match self.list_databases() {
                    Ok(dbs) => Ok(dbs.into_iter().map(|(n, s)| NodeInfo::node(NodeKind::Database, n, format!("{:.1} MB", s / 1_048_576.0), false)).collect()),
                    // users without listDatabases rights still see the database they chose
                    Err(_) if !self.configured_db.is_empty() => Ok(vec![NodeInfo::node(NodeKind::Database, self.configured_db.clone(), "", false)]),
                    Err(e) => Err(e),
                }
            }
            [d] => Ok(self.list_collections(&d.name)?.into_iter().map(|n| NodeInfo::node(NodeKind::Collection, n, "", false)).collect()),
            [_, _] => Ok(vec![NodeInfo::folder("fields", || t!("Campi (campione)")), NodeInfo::folder("indexes", || t!("Indici"))]),
            [d, c, f] if f.name == "indexes" => Ok(self
                .list_indexes(&d.name, &c.name)?
                .into_iter()
                .map(|ix| {
                    let name = ix.get_str("name").unwrap_or("?").to_string();
                    let keys = ix.get_document("key").map(|k| Bson::Document(k.clone()).into_relaxed_extjson().to_string()).unwrap_or_default();
                    NodeInfo::node(NodeKind::Index, name, keys, true)
                })
                .collect()),
            [d, c, _] => {
                let docs = self.find(&d.name, &c.name, Document::new(), None, None, 0, 50)?;
                let mut fields: Vec<(String, Vec<&'static str>)> = Vec::new();
                for doc in &docs {
                    for (k, v) in doc {
                        let t = bson_type(v);
                        match fields.iter_mut().find(|f| &f.0 == k) {
                            Some(f) => {
                                if !f.1.contains(&t) {
                                    f.1.push(t)
                                }
                            }
                            None => fields.push((k.clone(), vec![t])),
                        }
                    }
                }
                Ok(fields.into_iter().map(|(k, t)| NodeInfo::node(NodeKind::Column, k, t.join(" | "), true)).collect())
            }
            _ => Ok(vec![]),
        }
    }

    /// Collections and indexes: each command in turn (MongoDB has no transaction for them);
    /// on an error the ones before it stay done.
    fn run_ddl(&mut self, _path: &[Seg], plan: &super::ddl::DdlPlan) -> Result<usize, super::DdlFail> {
        let mut applied = 0;
        // the database as data (the `use` line of the preview isn't read back)
        if let Some(db) = &plan.database {
            if let Err(error) = self.run_cmd(ShellCmd::Use(db.clone()), 10) {
                return Err(super::DdlFail { applied, failed: format!("use {db}"), error, rolled_back: false });
            }
        }
        for st in &plan.stmts {
            if plan.database.is_some() && st.starts_with("use ") {
                continue;
            }
            let r = shell::parse(st).and_then(|cmd| self.run_cmd(cmd, 10));
            if let Err(error) = r {
                return Err(super::DdlFail { applied, failed: st.clone(), error, rolled_back: false });
            }
            if !st.starts_with("use ") {
                applied += 1;
            }
        }
        Ok(applied)
    }

    fn execute(&mut self, text: &str, max_rows: usize) -> DbResult<Vec<ResultSet>> {
        let mut out = Vec::new();
        for stmt in shell::split_statements(text) {
            let t = Instant::now();
            let cmd = shell::parse(&stmt)?;
            let mut r = self.run_cmd(cmd, max_rows)?;
            r.elapsed_ms = t.elapsed().as_millis();
            out.push(r);
        }
        Ok(out)
    }

    fn open_object(&mut self, path: &[Seg], filter: &str, max_rows: usize) -> DbResult<ResultSet> {
        let [d, c, ..] = path else { return Err(t!("oggetto non valido").into()) };
        let filter_doc = if filter.trim().is_empty() {
            Document::new()
        } else {
            let json = shell::js_to_json(filter)?;
            let v: Value = serde_json::from_str(&json).map_err(|e| tf!("Filtro non valido: {errore}", errore = e))?;
            to_doc(Some(&v))?
        };
        let docs = self.find(&d.name, &c.name, filter_doc, None, None, 0, (max_rows + 1) as i64)?;
        Ok(docs_to_result(&c.name, docs, max_rows))
    }

    fn describe(&mut self, path: &[Seg]) -> DbResult<Vec<(String, String)>> {
        match path {
            [d, c, ..] => {
                let s = self.cmd(&d.name, doc! {"collStats": &c.name})?;
                Ok(vec![
                    ("Database".into(), d.name.clone()),
                    (t!("Raccolta").into(), c.name.clone()),
                    (t!("Documenti").into(), num(&s, "count").to_string()),
                    (t!("Dimensione (byte)").into(), num(&s, "size").to_string()),
                    (t!("Dim. media doc").into(), num(&s, "avgObjSize").to_string()),
                    (t!("Indici").into(), num(&s, "nindexes").to_string()),
                ])
            }
            _ => Ok(vec![
                ("Server".into(), format!("MongoDB {}", self.version)),
                (t!("Protocollo").into(), format!("wire {} · {}", self.wire, self.via)),
            ]),
        }
    }

    fn table_meta(&mut self, path: &[Seg]) -> DbResult<TableMeta> {
        let [d, c, ..] = path else { return Err(t!("oggetto non valido").into()) };
        let docs = self.find(&d.name, &c.name, Document::new(), None, None, 0, 100)?;
        let mut fields: Vec<(String, Vec<&'static str>, usize)> = Vec::new();
        for doc in &docs {
            for (k, v) in doc {
                let t = bson_type(v);
                match fields.iter_mut().find(|f| &f.0 == k) {
                    Some(f) => {
                        f.2 += 1;
                        if !f.1.contains(&t) {
                            f.1.push(t)
                        }
                    }
                    None => fields.push((k.clone(), vec![t], 1)),
                }
            }
        }
        let total = docs.len().max(1);
        let columns = fields
            .into_iter()
            .map(|(k, t, n)| ColMeta {
                pk: k == "_id",
                not_null: n == total,
                auto_inc: k == "_id",
                data_type: t.join(" | "),
                default: tf!("presente nel {n}% dei documenti", n = n * 100 / total),
                name: k,
            })
            .collect();
        let indexes = self
            .list_indexes(&d.name, &c.name)?
            .into_iter()
            .map(|ix| {
                let name = ix.get_str("name").unwrap_or("?").to_string();
                let keys = ix.get_document("key").map(|k| Bson::Document(k.clone()).into_relaxed_extjson().to_string()).unwrap_or_default();
                (name, keys)
            })
            .collect();
        Ok(TableMeta { name: c.name.clone(), kind: "COLLECTION".into(), columns, fks: vec![], refs: vec![], indexes, ddl: String::new() })
    }

    fn apply(&mut self, path: &[Seg], ch: &Changes) -> DbResult<String> {
        if self.read_only {
            return Err(t!("Connessione in sola lettura").into());
        }
        let [d, c, ..] = path else { return Err(t!("oggetto non valido").into()) };
        let (db, coll) = (d.name.clone(), c.name.clone());
        // transactions need a replica set (and 4.0+), so documents are written one by one
        let mut done = 0usize;
        let fail = |e: String, done: usize| Err(tf!("{errore}\n\nDocumenti già salvati prima dell'errore: {n}", errore = e, n = done));
        for key in &ch.deletes {
            let filter = match key_filter(key) {
                Ok(f) => f,
                Err(e) => return fail(e, done),
            };
            match self.delete(&db, &coll, filter, true) {
                Ok(0) => return fail(t!("Documento da eliminare non trovato").into(), done),
                Ok(_) => done += 1,
                Err(e) => return fail(e, done),
            }
        }
        for (key, vals) in &ch.updates {
            let set = values_doc(vals, false);
            let filter = match key_filter(key) {
                Ok(f) => f,
                Err(e) => return fail(e, done),
            };
            match self.update(&db, &coll, filter, Bson::Document(doc! {"$set": set}), false) {
                Ok((0, _)) => return fail(t!("Documento non trovato: premi Aggiorna").into(), done),
                Ok(_) => done += 1,
                Err(e) => return fail(e, done),
            }
        }
        for vals in &ch.inserts {
            if let Err(e) = self.insert(&db, &coll, vec![values_doc(vals, true)]) {
                return fail(e, done);
            }
            done += 1;
        }
        Ok(ch.summary())
    }

    fn import(&mut self, path: &[Seg], data: &import::ImportData, _create: bool) -> DbResult<String> {
        if self.read_only {
            return Err(t!("Connessione in sola lettura").into());
        }
        let [d, c, ..] = path else { return Err(t!("oggetto non valido").into()) };
        // JSON files: the documents as they are (types, nested objects, extended JSON);
        // CSV: one document per row, numbers and true/false read as such, empty cells left out
        let docs: Vec<Document> = match &data.docs {
            Some(texts) => texts.iter().enumerate().map(|(i, t)| parse_doc_text(t).map_err(|e| tf!("Record {n}: {errore}", n = i + 1, errore = e))).collect::<DbResult<_>>()?,
            None => data.rows.iter().map(|r| values_doc(&data.columns.iter().cloned().zip(r.iter().cloned()).collect::<Values>(), true)).collect(),
        };
        let total = docs.len();
        let mut done = 0usize;
        for chunk in docs.chunks(500) {
            if let Err(e) = self.insert(&d.name, &c.name, chunk.to_vec()) {
                return Err(tf!("{errore}\n\nDocumenti già importati prima dell'errore: {n} di {totale}", errore = e, n = done, totale = total));
            }
            done += chunk.len();
        }
        let place = format!("{}.{}", d.name, c.name);
        Ok(if total == 1 { tf!("Importato 1 documento in {raccolta}", raccolta = place) } else { tf!("Importati {n} documenti in {raccolta}", n = total, raccolta = place) })
    }

    fn stats(&mut self) -> DbResult<Stats> {
        let s = self.cmd("admin", doc! {"serverStatus": 1})?;
        let mut out: Stats = Vec::new();
        if let Ok(c) = s.get_document("connections") {
            let total = num(c, "current") as f64;
            out.push(("sessions_total".into(), total));
            if c.contains_key("active") {
                let active = num(c, "active") as f64;
                out.push(("sessions_active".into(), active));
                out.push(("sessions_idle".into(), (total - active).max(0.0)));
            }
        }
        if let Ok(o) = s.get_document("opcounters") {
            for k in ["query", "insert", "update", "delete", "getmore", "command"] {
                out.push((format!("op_{k}"), num(o, k) as f64));
            }
        }
        if let Ok(n) = s.get_document("network") {
            out.push(("net_in".into(), num(n, "bytesIn") as f64));
            out.push(("net_out".into(), num(n, "bytesOut") as f64));
        }
        Ok(out)
    }

    fn write_docs(&mut self, path: &[Seg], ops: &[DocOp]) -> DbResult<String> {
        if self.read_only {
            return Err(t!("Connessione in sola lettura").into());
        }
        let [d, c, ..] = path else { return Err(t!("oggetto non valido").into()) };
        let (db, coll) = (d.name.clone(), c.name.clone());
        let (mut replaced, mut inserted, mut deleted) = (0, 0, 0);
        for op in ops {
            match op {
                DocOp::Replace { id, doc } => {
                    let id = parse_id_text(id)?;
                    let new = parse_doc_text(doc)?;
                    if let Some(n) = new.get("_id") {
                        if *n != id {
                            return Err(t!("Il campo _id non si può cambiare. Per un documento con un altro _id usa «Clona».").into());
                        }
                    }
                    match self.update(&db, &coll, doc! {"_id": id}, Bson::Document(new), false)? {
                        (0, _) => return Err(t!("Documento non trovato: forse è stato eliminato nel frattempo. Premi Aggiorna.").into()),
                        _ => replaced += 1,
                    }
                }
                DocOp::Insert { doc } => {
                    self.insert(&db, &coll, vec![parse_doc_text(doc)?])?;
                    inserted += 1;
                }
                DocOp::Delete { id } => match self.delete(&db, &coll, doc! {"_id": parse_id_text(id)?}, true)? {
                    0 => return Err(t!("Documento da eliminare non trovato: premi Aggiorna.").into()),
                    _ => deleted += 1,
                },
            }
        }
        let mut parts = Vec::new();
        if replaced > 0 {
            parts.push(tf!("{n} documento aggiornato", n = replaced));
        }
        if inserted > 0 {
            parts.push(tf!("{n} documento inserito", n = inserted));
        }
        if deleted > 0 {
            parts.push(tf!("{n} documento eliminato", n = deleted));
        }
        Ok(if parts.is_empty() { t!("Nessuna modifica").into() } else { parts.join(", ") })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lost connection is opened again because of the kind of the error, whatever it says.
    #[test]
    fn a_lost_connection_is_retried_whatever_the_words() {
        assert_eq!(again_if_lost(Err(WireError::Lost("Connection lost: end of stream".into())), || Ok(7)), Ok(7));
        assert_eq!(again_if_lost(Ok(1), || Ok(7)), Ok(1));
        // the same words in another error (a command refused by the server) don't
        let refused = "Connessione interrotta: testo del server".to_string();
        assert_eq!(again_if_lost::<i32>(Err(WireError::Other(refused.clone())), || panic!("retried")), Err(refused));
        // a second loss is reported, with the message the rest of the app recognises
        let again: DbResult<i32> = again_if_lost(Err(WireError::Lost("x".into())), || Err(super::super::own::fill(super::super::own::LOST, &[("errore", &"eof")])));
        assert!(super::super::is_conn_lost(&again.unwrap_err()));
    }

    /// The JSON views stop at the same depth as the server's replies, with a placeholder.
    #[test]
    fn json_views_have_a_depth_limit() {
        let mut b = Bson::Int32(1);
        for _ in 0..(super::super::mongo_wire::MAX_DEPTH + 20) {
            b = Bson::Document(doc! {"a": b});
        }
        let v = edit_json(&b);
        let text = pretty_json(&v);
        assert!(text.contains("annidamento troppo profondo"));
        // a JSON value built deeper than that (not from edit_json): the text stops too
        let mut deep = serde_json::json!(1);
        for _ in 0..(super::super::mongo_wire::MAX_DEPTH + 20) {
            deep = serde_json::json!({ "a": deep });
        }
        assert!(pretty_json(&deep).contains("annidamento troppo profondo"));
        // ordinary documents are unchanged
        assert_eq!(pretty_json(&edit_json(&Bson::Document(doc! {"x": {"y": [1, 2]}}))), "{\n  \"x\": {\n    \"y\": [1, 2]\n  }\n}");
    }

    /// A grid save finds the document by its original _id, whatever its text looks like: a
    /// string _id written like an ObjectId or an operator stays a string in the filter.
    #[test]
    fn grid_saves_use_the_original_id() {
        let oid = mongodb::bson::oid::ObjectId::parse_str("65a1b2c3d4e5f6a7b8c9d0e1").unwrap();
        for id in [
            Bson::String("ObjectId(\"65a1b2c3d4e5f6a7b8c9d0e1\")".into()),
            Bson::String("{\"$gt\": \"\"}".into()),
            Bson::String("[1]".into()),
            Bson::String("42".into()),
            Bson::ObjectId(oid),
            Bson::Int64(1 << 40),
            Bson::Int32(7),
            Bson::Document(doc! {"a": 1, "b": "x"}),
        ] {
            let shown = pretty_json(&edit_json(&Bson::Document(doc! {"_id": id.clone(), "v": 1})));
            let key = vec![("_id".to_string(), row_id_text(&shown))];
            assert_eq!(key_filter(&key).unwrap(), doc! {"_id": id.clone()}, "{id:?}");
            // the old way: the cell's text read back as a value is another document
            if let Bson::String(_) = id {
                assert_ne!(parse_cell(&bson_cell(&id)), id, "{id:?}");
            }
        }
        // no _id: nothing is guessed
        assert!(key_filter(&vec![("_id".to_string(), None)]).is_err());
        assert!(key_filter(&vec![("nome".to_string(), Some("\"x\"".into()))]).is_err());
        assert_eq!(row_id_text("{\"v\": 1}"), None);
    }
    #[test]
    fn documents_read_like_compass() {
        let d = doc! {"_id": ObjectId::parse_str("5f1d7f3e2b8c9a0012345678").unwrap(), "n": 5i64, "tags": ["a", "b"], "addr": {"city": "Roma"}, "e": []};
        let t = pretty_json(&edit_json(&Bson::Document(d.clone())));
        assert_eq!(
            t,
            "{\n  \"_id\": {\"$oid\": \"5f1d7f3e2b8c9a0012345678\"},\n  \"n\": {\"$numberLong\": \"5\"},\n  \"tags\": [\"a\", \"b\"],\n  \"addr\": {\n    \"city\": \"Roma\"\n  },\n  \"e\": []\n}"
        );
        // and the same text reads back as the same document, with the same types
        assert_eq!(parse_doc_text(&t).unwrap(), d);
    }

    #[test]
    fn reads_addresses() {
        let t = parse_uri("mongodb://us%40er:p%3Ass@db1:27019/shop?authSource=admin&authMechanism=SCRAM-SHA-1&tls=true").unwrap();
        assert_eq!(t.user, "us@er");
        assert_eq!(t.pass, "p:ss");
        assert_eq!(t.hosts, vec![("db1".to_string(), 27019)]);
        assert_eq!(t.database, "shop");
        assert_eq!(t.mechanism, "SCRAM-SHA-1");
        assert!(t.tls);
        let t = parse_uri("mongodb+srv://cluster0.example.net/").unwrap();
        assert!(t.srv);
    }
}
