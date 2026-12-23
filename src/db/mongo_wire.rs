//! A small MongoDB client that speaks the wire protocol directly, for servers the official driver
//! refuses (its range is MongoDB 4.4 and newer, up to the newest it knows).
//!
//! - MongoDB 3.6 and newer: OP_MSG messages.
//! - MongoDB 2.6 – 3.4: OP_QUERY messages on `<db>.$cmd`, and plain queries for `find` before 3.2.
//! - Login: SCRAM-SHA-256 (4.0+), SCRAM-SHA-1 (3.0+), MONGODB-CR (2.6 / 3.0 with old users).
//! - Optional TLS (rustls; servers that only speak TLS 1.0/1.1 are not supported).

use super::own;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use hmac::{Hmac, KeyInit, Mac};
use md5::Md5;
use mongodb::bson::{Bson, Document, doc, spec::BinarySubtype};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

const OP_REPLY: i32 = 1;
const OP_QUERY: i32 = 2004;
const OP_MSG: i32 = 2013;

trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

pub struct WireClient {
    stream: Box<dyn Stream>,
    req_id: i32,
    pub max_wire: i32,
    pub hello: Document,
}

/// Wire version → the first MongoDB version that speaks it.
pub fn wire_to_version(w: i32) -> &'static str {
    match w {
        ..=1 => t!("2.4 o precedente"),
        2 => "2.6",
        3 => "3.0",
        4 => "3.2",
        5 => "3.4",
        6 => "3.6",
        7 => "4.0",
        8 => "4.2",
        9 => "4.4",
        13 => "5.0",
        14..=16 => "5.x",
        17 => "6.0",
        18..=20 => "6.x",
        21 => "7.0",
        22..=24 => "7.x",
        25 => "8.0",
        26..=29 => "8.x",
        _ => t!("9.0 o successiva"),
    }
}

fn read_i32(b: &[u8], at: usize) -> i32 {
    i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn doc_bytes(d: &Document) -> Result<Vec<u8>, String> {
    let mut v = Vec::new();
    d.to_writer(&mut v).map_err(|e| e.to_string())?;
    Ok(v)
}

/// The biggest message MongoDB sends (maxMessageSizeBytes): anything bigger is refused.
pub const MAX_MESSAGE: i32 = 48_000_000;
/// SCRAM iteration counts accepted from the server (MongoDB's own minimum is 4096; a huge count
/// would keep the app busy for minutes).
pub const SCRAM_ITERATIONS: std::ops::RangeInclusive<u32> = 4096..=1_000_000;

/// How deep a document from the server may be nested. MongoDB stores documents up to 100 levels;
/// a reply wraps them in a few more (cursor, batch). Deeper ones are refused before they are
/// read: reading them recursively could overflow the stack and close the whole app.
pub const MAX_DEPTH: usize = 150;

/// Checks the nesting of a BSON document (`b` is the whole document) without recursion, with
/// a stack of where each open document ends. Also refuses lengths that don't add up.
pub fn check_depth(b: &[u8], max: usize) -> Result<(), String> {
    let bad = || t!("documento non valido nella risposta del server").to_string();
    let int = |at: usize| -> Result<usize, String> {
        let s = b.get(at..at.checked_add(4).ok_or_else(bad)?).ok_or_else(bad)?;
        let v = i32::from_le_bytes([s[0], s[1], s[2], s[3]]);
        usize::try_from(v).map_err(|_| bad())
    };
    // ends: the position of each open document's final 0
    let mut ends: Vec<usize> = Vec::new();
    let open = |at: usize, ends: &mut Vec<usize>| -> Result<usize, String> {
        let len = int(at)?;
        let end = at.checked_add(len).ok_or_else(bad)?;
        let limit = ends.last().map(|e| e + 1).unwrap_or(b.len());
        if len < 5 || end > limit {
            return Err(bad());
        }
        if ends.len() >= max {
            return Err(tf!("documento della risposta annidato oltre {n} livelli: rifiutato", n = max));
        }
        ends.push(end - 1);
        Ok(at + 4)
    };
    let mut i = open(0, &mut ends)?;
    while let Some(&term) = ends.last() {
        if i == term {
            if b[i] != 0 {
                return Err(bad());
            }
            ends.pop();
            i += 1;
            continue;
        }
        if i > term {
            return Err(bad());
        }
        let t = b[i];
        i += 1;
        // the element's name
        let nul = b.get(i..term).and_then(|k| k.iter().position(|x| *x == 0)).ok_or_else(bad)?;
        i += nul + 1;
        let string = |at: usize| -> Result<usize, String> {
            let len = int(at)?;
            if len < 1 {
                return Err(bad());
            }
            at.checked_add(4 + len).ok_or_else(bad)
        };
        let cstring = |at: usize| -> Result<usize, String> { Ok(at + b.get(at..term).and_then(|k| k.iter().position(|x| *x == 0)).ok_or_else(bad)? + 1) };
        i = match t {
            0x03 | 0x04 => open(i, &mut ends)?,
            0x01 | 0x09 | 0x11 | 0x12 => i + 8,
            0x02 | 0x0D | 0x0E => string(i)?,
            0x05 => i.checked_add(5 + int(i)?).ok_or_else(bad)?,
            0x06 | 0x0A | 0xFF | 0x7F => i,
            0x07 => i + 12,
            0x08 => i + 1,
            0x0B => cstring(cstring(i)?)?,
            0x0C => string(i)? + 12,
            // code with scope: total length, the code, then a document (its end closes it)
            0x0F => {
                let total = int(i)?;
                if total < 14 || i.checked_add(total).is_none_or(|e| e > term) {
                    return Err(bad());
                }
                open(string(i + 4)?, &mut ends)?
            }
            0x10 => i + 4,
            0x13 => i + 16,
            _ => return Err(bad()),
        };
        if i > term && !matches!(t, 0x03 | 0x04 | 0x0F) {
            return Err(bad());
        }
    }
    if i != b.len() {
        return Err(bad());
    }
    Ok(())
}

fn read_doc(b: &[u8], at: usize) -> Result<(Document, usize), String> {
    if at.checked_add(4).is_none_or(|e| e > b.len()) {
        return Err(t!("risposta del server troncata").into());
    }
    let len = read_i32(b, at);
    if len < 5 {
        return Err(t!("risposta del server non valida (documento di lunghezza errata)").into());
    }
    let len = len as usize;
    let end = at.checked_add(len).ok_or(t!("risposta del server non valida"))?;
    if end > b.len() {
        return Err(t!("risposta del server troncata").into());
    }
    // the nesting first, without recursion: reading a document goes down level by level
    check_depth(&b[at..end], MAX_DEPTH)?;
    let d = Document::from_reader(&b[at..end]).map_err(|e| tf!("documento non valido nella risposta del server: {errore}", errore = e))?;
    Ok((d, len))
}

/// An OP_REPLY body: (flags, documents). Every length comes from the server and is checked:
/// a short, negative or oversized reply is an error, never a crash.
pub fn parse_reply(b: &[u8]) -> Result<(i32, Vec<Document>), String> {
    // flags(4) cursorId(8) startingFrom(4) numberReturned(4)
    if b.len() < 20 {
        return Err(t!("risposta del server troncata").into());
    }
    let flags = read_i32(b, 0);
    let n = read_i32(b, 16);
    if n < 0 {
        return Err(t!("risposta del server non valida (numero di documenti negativo)").into());
    }
    // the smallest document is 5 bytes: never reserve more than can really be there
    let n = n as usize;
    let mut docs = Vec::with_capacity(n.min((b.len() - 20) / 5));
    let mut at = 20;
    for _ in 0..n {
        let (d, len) = read_doc(b, at)?;
        docs.push(d);
        at += len;
    }
    Ok((flags, docs))
}

/// The length at the start of a message.
pub fn check_message_len(len: i32) -> Result<usize, String> {
    if !(16..=MAX_MESSAGE).contains(&len) {
        return Err(tf!("risposta del server non valida (lunghezza {n} byte)", n = len));
    }
    Ok(len as usize)
}

/// The SCRAM iteration count the server asks for.
pub fn check_iterations(text: &str) -> Result<u32, String> {
    let i: u32 = text.trim().parse().map_err(|_| t!("iterazioni SCRAM non valide").to_string())?;
    if !SCRAM_ITERATIONS.contains(&i) {
        return Err(tf!(
            "il server chiede {n} iterazioni SCRAM: fuori dall'intervallo accettato ({min}–{max})",
            n = i,
            min = SCRAM_ITERATIONS.start(),
            max = SCRAM_ITERATIONS.end(),
        ));
    }
    Ok(i)
}

pub fn check_ok(d: &Document) -> Result<(), String> {
    let ok = match d.get("ok") {
        Some(Bson::Double(f)) => *f == 1.0,
        Some(Bson::Int32(i)) => *i == 1,
        Some(Bson::Int64(i)) => *i == 1,
        Some(Bson::Boolean(b)) => *b,
        _ => true,
    };
    if !ok {
        let msg = d.get_str("errmsg").unwrap_or(t!("errore del server"));
        return Err(match d.get_i32("code") {
            Ok(c) => tf!("{errore} (codice {codice})", errore = msg, codice = c),
            Err(_) => msg.to_string(),
        });
    }
    if let Ok(errs) = d.get_array("writeErrors") {
        if let Some(Bson::Document(e)) = errs.first() {
            return Err(e.get_str("errmsg").unwrap_or(t!("errore di scrittura")).to_string());
        }
    }
    if let Ok(e) = d.get_document("writeConcernError") {
        return Err(e.get_str("errmsg").unwrap_or(t!("errore di scrittura")).to_string());
    }
    Ok(())
}

/// Why a request failed. What the app does next depends on the kind, never on the words.
#[derive(Debug, Clone, PartialEq)]
pub enum WireError {
    /// the connection broke (closed by the server, network): a new one can be opened
    Lost(String),
    Other(String),
}

impl WireError {
    fn lost(e: std::io::Error) -> Self {
        WireError::Lost(own::fill(own::LOST, &[("errore", &e)])) // i18n:ok, a value's name
    }
}

impl From<String> for WireError {
    fn from(e: String) -> Self {
        WireError::Other(e)
    }
}

impl From<&str> for WireError {
    fn from(e: &str) -> Self {
        WireError::Other(e.into())
    }
}

impl From<WireError> for String {
    fn from(e: WireError) -> Self {
        match e {
            WireError::Lost(t) | WireError::Other(t) => t,
        }
    }
}

impl WireClient {
    /// `tls`: the TLS settings (verified, a pinned certificate, or any), or None for no TLS.
    pub fn connect(host: &str, port: u16, timeout: Duration, tls: Option<Arc<rustls::ClientConfig>>) -> Result<Self, String> {
        let addr = super::net::connect_addr(host, port, timeout)?;
        let tcp = TcpStream::connect_timeout(&addr, timeout).map_err(|e| tf!("Impossibile collegarsi a {host}:{porta}: {errore}", host = host, porta = port, errore = e))?;
        tcp.set_read_timeout(Some(Duration::from_secs(300))).ok();
        tcp.set_write_timeout(Some(timeout)).ok();
        tcp.set_nodelay(true).ok();
        let stream: Box<dyn Stream> = if let Some(config) = tls {
            // the certificate is checked for the name written in the connection
            let name = super::tls::server_name(host)?;
            let conn = rustls::ClientConnection::new(config, name).map_err(|e| e.to_string())?;
            Box::new(rustls::StreamOwned::new(conn, tcp))
        } else {
            Box::new(tcp)
        };
        let mut c = Self { stream, req_id: 1, max_wire: 0, hello: Document::new() };
        // isMaster through OP_QUERY is accepted by every version, including the newest
        // plain isMaster: newer servers insist on a full driver description if "client" is sent
        let hello = c.query_cmd("admin", doc! {"isMaster": 1})?;
        check_ok(&hello)?;
        c.max_wire = match hello.get("maxWireVersion") {
            Some(Bson::Int32(v)) => *v,
            Some(Bson::Int64(v)) => *v as i32,
            _ => 0,
        };
        c.hello = hello;
        Ok(c)
    }

    fn send(&mut self, op: i32, body: &[u8]) -> Result<i32, WireError> {
        self.req_id = self.req_id.wrapping_add(1);
        let id = self.req_id;
        let len = 16 + body.len() as i32;
        let mut msg = Vec::with_capacity(len as usize);
        msg.extend_from_slice(&len.to_le_bytes());
        msg.extend_from_slice(&id.to_le_bytes());
        msg.extend_from_slice(&0i32.to_le_bytes());
        msg.extend_from_slice(&op.to_le_bytes());
        msg.extend_from_slice(body);
        self.stream.write_all(&msg).map_err(WireError::lost)?;
        self.stream.flush().map_err(|e| e.to_string())?;
        Ok(id)
    }

    fn receive(&mut self) -> Result<(i32, Vec<u8>), WireError> {
        let mut head = [0u8; 16];
        self.stream.read_exact(&mut head).map_err(WireError::lost)?;
        let len = check_message_len(read_i32(&head, 0))?;
        let op = read_i32(&head, 12);
        let mut body = vec![0u8; len - 16];
        self.stream.read_exact(&mut body).map_err(WireError::lost)?;
        Ok((op, body))
    }

    /// OP_QUERY: returns the documents of the reply.
    fn op_query(&mut self, ns: &str, skip: i32, n_return: i32, query: &Document, fields: Option<&Document>) -> Result<Vec<Document>, WireError> {
        let mut body = Vec::new();
        body.extend_from_slice(&4i32.to_le_bytes()); // SlaveOk: reads also work on secondaries
        body.extend_from_slice(ns.as_bytes());
        body.push(0);
        body.extend_from_slice(&skip.to_le_bytes());
        body.extend_from_slice(&n_return.to_le_bytes());
        body.extend_from_slice(&doc_bytes(query)?);
        if let Some(f) = fields {
            body.extend_from_slice(&doc_bytes(f)?);
        }
        self.send(OP_QUERY, &body)?;
        let (op, b) = self.receive()?;
        if op != OP_REPLY {
            return Err(tf!("risposta inattesa ({codice})", codice = op).into());
        }
        let (flags, docs) = parse_reply(&b)?;
        if flags & 2 != 0 {
            // QueryFailure
            let msg = docs.first().and_then(|d| d.get_str("$err").ok()).unwrap_or(t!("query non riuscita"));
            return Err(msg.into());
        }
        Ok(docs)
    }

    fn query_cmd(&mut self, db: &str, cmd: Document) -> Result<Document, WireError> {
        let docs = self.op_query(&format!("{db}.$cmd"), 0, -1, &cmd, None)?;
        docs.into_iter().next().ok_or_else(|| t!("risposta vuota").into())
    }

    fn msg_cmd(&mut self, db: &str, mut cmd: Document) -> Result<Document, WireError> {
        cmd.insert("$db", db);
        let mut body = Vec::new();
        body.extend_from_slice(&0u32.to_le_bytes());
        body.push(0);
        body.extend_from_slice(&doc_bytes(&cmd)?);
        self.send(OP_MSG, &body)?;
        let (op, b) = self.receive()?;
        if op != OP_MSG {
            return Err(tf!("risposta inattesa ({codice})", codice = op).into());
        }
        if b.len() < 5 || b[4] != 0 {
            return Err(t!("risposta del server non valida").into());
        }
        Ok(read_doc(&b, 5)?.0)
    }

    /// Runs a command; the reply is checked for errors.
    pub fn command(&mut self, db: &str, cmd: Document) -> Result<Document, WireError> {
        let r = if self.max_wire >= 6 { self.msg_cmd(db, cmd)? } else { self.query_cmd(db, cmd)? };
        check_ok(&r)?;
        Ok(r)
    }

    /// `find` for servers older than 3.2, through a plain query.
    pub fn legacy_find(
        &mut self,
        db: &str,
        coll: &str,
        filter: Document,
        projection: Option<Document>,
        sort: Option<Document>,
        skip: i64,
        limit: i64,
    ) -> Result<Vec<Document>, WireError> {
        let query = match sort {
            Some(s) if !s.is_empty() => doc! {"$query": filter, "$orderby": s},
            _ => filter,
        };
        // a negative number asks for one batch of at most that many documents
        let n = -(limit.clamp(1, i32::MAX as i64) as i32);
        self.op_query(&format!("{db}.{coll}"), skip as i32, n, &query, projection.as_ref())
    }

    // ---------------------------------------------------------------- login

    pub fn authenticate(&mut self, mechanism: &str, user: &str, pass: &str, source: &str) -> Result<String, String> {
        let tries: Vec<&str> = match mechanism {
            "SCRAM-SHA-256" => vec!["SCRAM-SHA-256"],
            "SCRAM-SHA-1" => vec!["SCRAM-SHA-1"],
            "MONGODB-CR" => vec!["MONGODB-CR"],
            _ if self.max_wire >= 7 => vec!["SCRAM-SHA-256", "SCRAM-SHA-1"],
            _ if self.max_wire >= 3 => vec!["SCRAM-SHA-1", "MONGODB-CR"],
            _ => vec!["MONGODB-CR"],
        };
        let mut last = String::new();
        for m in tries {
            let r = match m {
                "MONGODB-CR" => self.auth_cr(user, pass, source),
                _ => self.auth_scram(m, user, pass, source),
            };
            match r {
                Ok(()) => return Ok(m.to_string()),
                Err(e) => last = format!("{m}: {e}"),
            }
        }
        Err(own::fill(own::LOGIN_FAILED, &[("motivo", &last)]))
    }

    fn auth_cr(&mut self, user: &str, pass: &str, source: &str) -> Result<(), String> {
        let n = self.command(source, doc! {"getnonce": 1})?;
        let nonce = n.get_str("nonce").map_err(|_| t!("nonce mancante"))?.to_string();
        let pwd = hex(&Md5::digest(format!("{user}:mongo:{pass}").as_bytes()));
        let key = hex(&Md5::digest(format!("{nonce}{user}{pwd}").as_bytes()));
        self.command(source, doc! {"authenticate": 1, "user": user, "nonce": nonce, "key": key})?;
        Ok(())
    }

    fn auth_scram(&mut self, mech: &str, user: &str, pass: &str, source: &str) -> Result<(), String> {
        let sha256 = mech == "SCRAM-SHA-256";
        let mut raw = [0u8; 24];
        getrandom::getrandom(&mut raw).map_err(|e| e.to_string())?;
        let nonce = B64.encode(raw);
        let uname = user.replace('=', "=3D").replace(',', "=2C");
        let first_bare = format!("n={uname},r={nonce}");
        let payload = format!("n,,{first_bare}");
        let bin = |s: &str| Bson::Binary(mongodb::bson::Binary { subtype: BinarySubtype::Generic, bytes: s.as_bytes().to_vec() });
        let r = self.command(source, doc! {"saslStart": 1, "mechanism": mech, "payload": bin(&payload), "autoAuthorize": 1, "options": {"skipEmptyExchange": true}})?;
        let conv = r.get("conversationId").cloned().unwrap_or(Bson::Int32(1));
        let server_first = payload_str(&r)?;
        let attrs = parse_attrs(&server_first);
        let rnonce = attrs.iter().find(|a| a.0 == 'r').map(|a| a.1.clone()).ok_or(t!("risposta SCRAM senza nonce"))?;
        if !rnonce.starts_with(&nonce) {
            return Err(t!("nonce SCRAM non valido").into());
        }
        let salt = B64.decode(attrs.iter().find(|a| a.0 == 's').map(|a| a.1.clone()).ok_or(t!("salt mancante"))?).map_err(|e| e.to_string())?;
        let iters = check_iterations(&attrs.iter().find(|a| a.0 == 'i').map(|a| a.1.clone()).ok_or(t!("iterazioni mancanti"))?)?;
        let password = if sha256 { pass.to_string() } else { hex(&Md5::digest(format!("{user}:mongo:{pass}").as_bytes())) };
        let without_proof = format!("c=biws,r={rnonce}");
        let auth_msg = format!("{first_bare},{server_first},{without_proof}");
        let (proof, server_sig) = if sha256 {
            scram_proof::<Sha256>(password.as_bytes(), &salt, iters, &auth_msg)
        } else {
            scram_proof::<Sha1>(password.as_bytes(), &salt, iters, &auth_msg)
        };
        let final_msg = format!("{without_proof},p={}", B64.encode(proof));
        let mut r = self.command(source, doc! {"saslContinue": 1, "conversationId": conv.clone(), "payload": bin(&final_msg)})?;
        let server_final = payload_str(&r)?;
        if let Some(v) = parse_attrs(&server_final).iter().find(|a| a.0 == 'v') {
            if B64.decode(&v.1).ok().as_deref() != Some(&server_sig[..]) {
                return Err(t!("firma del server non valida").into());
            }
        }
        if let Some(e) = parse_attrs(&server_final).iter().find(|a| a.0 == 'e') {
            return Err(e.1.clone());
        }
        let mut guard = 0;
        while !r.get_bool("done").unwrap_or(false) && guard < 3 {
            r = self.command(source, doc! {"saslContinue": 1, "conversationId": conv.clone(), "payload": bin("")})?;
            guard += 1;
        }
        Ok(())
    }
}

fn payload_str(r: &Document) -> Result<String, String> {
    match r.get("payload") {
        Some(Bson::Binary(b)) => Ok(String::from_utf8_lossy(&b.bytes).to_string()),
        Some(Bson::String(s)) => Ok(s.clone()),
        _ => Err(t!("risposta SCRAM senza dati").into()),
    }
}

fn parse_attrs(s: &str) -> Vec<(char, String)> {
    s.split(',')
        .filter_map(|p| {
            let mut c = p.chars();
            let k = c.next()?;
            let rest = p.get(2..)?;
            Some((k, rest.to_string()))
        })
        .collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// RFC 5802: (client proof, expected server signature).
fn scram_proof<D>(password: &[u8], salt: &[u8], iters: u32, auth_msg: &str) -> (Vec<u8>, Vec<u8>)
where
    D: Digest + hmac::EagerHash + Clone,
    Hmac<D>: KeyInit + Mac,
{
    let mut salted = vec![0u8; <D as Digest>::output_size()];
    pbkdf2::pbkdf2_hmac::<D>(password, salt, iters, &mut salted);
    let hmac = |key: &[u8], data: &[u8]| -> Vec<u8> {
        let mut m = <Hmac<D> as KeyInit>::new_from_slice(key).expect("hmac key");
        m.update(data);
        m.finalize().into_bytes().to_vec()
    };
    let client_key = hmac(&salted, b"Client Key");
    let stored_key = D::digest(&client_key).to_vec();
    let client_sig = hmac(&stored_key, auth_msg.as_bytes());
    let proof: Vec<u8> = client_key.iter().zip(client_sig.iter()).map(|(a, b)| a ^ b).collect();
    let server_key = hmac(&salted, b"Server Key");
    let server_sig = hmac(&server_key, auth_msg.as_bytes());
    (proof, server_sig)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `levels` documents one inside the other: {"a": {"a": … {} …}}, built without recursion.
    fn nested(levels: usize) -> Vec<u8> {
        // level k (0 = outermost) is 5 bytes plus 8 for each level inside it:
        // len(4) type(1) "a "(2) … 0(1)
        let mut b = Vec::with_capacity(5 + 8 * levels);
        for k in 0..levels - 1 {
            b.extend_from_slice(&((5 + 8 * (levels - 1 - k)) as i32).to_le_bytes());
            b.extend_from_slice(&[0x03, b'a', 0]);
        }
        b.extend_from_slice(&[5, 0, 0, 0, 0]);
        b.extend(std::iter::repeat_n(0u8, levels - 1));
        b
    }

    /// A server answering with a document nested 100 000 levels deep (about 800 KB) is refused
    /// before the document is read, instead of overflowing the stack.
    #[test]
    fn deep_documents_are_refused_without_recursion() {
        assert_eq!(check_depth(&nested(100), MAX_DEPTH), Ok(()));
        assert_eq!(check_depth(&nested(MAX_DEPTH), MAX_DEPTH), Ok(()));
        let e = check_depth(&nested(MAX_DEPTH + 1), MAX_DEPTH).unwrap_err();
        assert!(e.contains("annidato"), "{e}");
        let huge = nested(100_000);
        assert!(check_depth(&huge, MAX_DEPTH).is_err());
        let e = read_doc(&huge, 0).unwrap_err();
        assert!(e.contains("annidato"), "{e}");
        // arrays count too
        let mut b = nested(MAX_DEPTH + 1);
        b[4] = 0x04;
        assert!(check_depth(&b, MAX_DEPTH).is_err());
    }

    /// Every BSON type is walked with its real size: ordinary replies pass unchanged.
    #[test]
    fn depth_check_reads_every_type() {
        use mongodb::bson::{doc, Binary, Bson, JavaScriptCodeWithScope, Regex, Timestamp};
        let d = doc! {
            "dbl": 1.5, "s": "testo è", "doc": {"x": [1, 2, {"y": null}]}, "bin": Binary { subtype: mongodb::bson::spec::BinarySubtype::Generic, bytes: vec![1, 2, 3] },
            "oid": mongodb::bson::oid::ObjectId::new(), "b": true, "dt": mongodb::bson::DateTime::now(), "n": Bson::Null,
            "re": Regex { pattern: "a.*".into(), options: "i".into() }, "js": Bson::JavaScriptCode("f()".into()),
            "jss": Bson::JavaScriptCodeWithScope(JavaScriptCodeWithScope { code: "g()".into(), scope: doc! {"k": {"z": 1}} }),
            "i32": 7, "ts": Timestamp { time: 1, increment: 2 }, "i64": 1i64 << 40, "dec": Bson::Decimal128(mongodb::bson::Decimal128::from_bytes([0; 16])),
            "min": Bson::MinKey, "max": Bson::MaxKey, "sym": Bson::Symbol("s".into()), "u": Bson::Undefined,
        };
        let b = doc_bytes(&d).unwrap();
        assert_eq!(check_depth(&b, MAX_DEPTH), Ok(()));
        assert_eq!(read_doc(&b, 0).unwrap().0, d);
        // lengths that don't add up are refused, never read past the end
        for cut in [5, 10, b.len() / 2, b.len() - 1] {
            let mut short = b[..cut].to_vec();
            short[..4].copy_from_slice(&(cut as i32).to_le_bytes());
            assert!(check_depth(&short, MAX_DEPTH).is_err(), "{cut}");
        }
        let mut wrong = b.clone();
        wrong[0] = wrong[0].wrapping_add(3);
        assert!(check_depth(&wrong, MAX_DEPTH).is_err());
    }
    /// An OP_REPLY body with `n` announced and these documents.
    fn reply(n: i32, docs: &[Document]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&0i64.to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&n.to_le_bytes());
        for d in docs {
            b.extend_from_slice(&doc_bytes(d).unwrap());
        }
        b
    }

    #[test]
    fn hostile_replies_are_errors_not_crashes() {
        let ok = reply(2, &[doc! {"a": 1}, doc! {"b": 2}]);
        assert_eq!(parse_reply(&ok).unwrap().1.len(), 2);
        // shorter than the fixed header, at every length
        for cut in 0..20 {
            assert!(parse_reply(&ok[..cut]).is_err(), "{cut} bytes");
        }
        // truncated in the middle of a document
        for cut in 21..ok.len() {
            let _ = parse_reply(&ok[..cut]);
        }
        // negative and enormous document counts
        assert!(parse_reply(&reply(-1, &[])).is_err());
        assert!(parse_reply(&reply(i32::MIN, &[])).is_err());
        assert!(parse_reply(&reply(i32::MAX, &[doc! {"a": 1}])).is_err(), "only one document is really there");
        // a document claiming a negative or enormous length
        let mut bad = reply(1, &[]);
        bad.extend_from_slice(&(-7i32).to_le_bytes());
        assert!(parse_reply(&bad).is_err());
        let mut bad = reply(1, &[]);
        bad.extend_from_slice(&i32::MAX.to_le_bytes());
        bad.push(0);
        assert!(parse_reply(&bad).is_err());
        // message lengths
        assert!(check_message_len(15).is_err() && check_message_len(-1).is_err() && check_message_len(MAX_MESSAGE + 1).is_err());
        assert_eq!(check_message_len(16).unwrap(), 16);
    }

    #[test]
    fn scram_iterations_stay_reasonable() {
        assert_eq!(check_iterations("15000").unwrap(), 15000);
        assert!(check_iterations("4095").is_err());
        assert!(check_iterations("0").is_err());
        assert!(check_iterations("4000000000").is_err());
        assert!(check_iterations("-5").is_err() && check_iterations("molte").is_err());
    }

    #[test]
    fn scram_sha1_rfc5802_vector() {
        // RFC 5802 example (password "pencil", plain SHA-1)
        let salt = B64.decode("QSXCR+Q6sek8bf92").unwrap();
        let auth = "n=user,r=fyko+d2lbbFgONRv9qkxdawL,r=fyko+d2lbbFgONRv9qkxdawL3rfcNHYJY1ZVvWVs7j,s=QSXCR+Q6sek8bf92,i=4096,c=biws,r=fyko+d2lbbFgONRv9qkxdawL3rfcNHYJY1ZVvWVs7j";
        let (proof, sig) = scram_proof::<Sha1>(b"pencil", &salt, 4096, auth);
        assert_eq!(B64.encode(proof), "v0X8v3Bz2T0CJGbJQyF0X+HI4Ts=");
        assert_eq!(B64.encode(sig), "rmF9pqV8S7suAoZWja4dJRkFsKQ=");
    }
}
