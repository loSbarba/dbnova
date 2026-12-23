//! Server certificates: what to show when one isn't trusted (who issued it, the names it is
//! for, its SHA-256 fingerprint), and "trust only this certificate" (pinning) for the
//! connections that use rustls (PostgreSQL with a pinned certificate, the MongoDB direct client).
//!
//! The certificate is read with a short separate connection (a "probe") that stops right after
//! the TLS handshake: no password or query is ever sent on it.

use super::own;
use crate::model::{ConnectionConfig, DriverKind};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

/// What the person sees in "Certificato non verificato".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CertInfo {
    /// the server's address as written in the connection
    pub host: String,
    /// "CN=db.example.com, O=Example"
    pub subject: String,
    pub issuer: String,
    /// the names it is valid for (subject alternative names)
    pub names: Vec<String>,
    /// "2026-12-31"
    pub valid_until: String,
    /// "AB:CD:…" (64 hex digits)
    pub sha256: String,
    /// the same certificate as issuer and subject
    pub self_signed: bool,
    /// this driver can be told to accept exactly this certificate
    pub can_pin: bool,
}

/// "AB:CD:EF:…" for a DER certificate.
pub fn fingerprint(der: &[u8]) -> String {
    Sha256::digest(der).iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

/// Same fingerprint, whatever the separators and case.
pub fn same_fingerprint(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.chars().filter(|c| c.is_ascii_hexdigit()).collect::<String>().to_ascii_uppercase();
    let (a, b) = (norm(a), norm(b));
    a.len() == 64 && a == b
}

/// The error says the server's certificate wasn't accepted (unknown issuer, self-signed,
/// expired, wrong name), in the words of OpenSSL, Secure Transport, Windows (any language,
/// by its error code) or rustls.
pub fn is_cert_error(e: &str) -> bool {
    let l = e.to_lowercase();
    let words = [
        "certificate verify failed",
        "self signed certificate",
        "self-signed certificate",
        "unable to get local issuer",
        "unknown issuer",
        "unknownissuer",
        "certificate has expired",
        "certificate is not valid for",
        "notvalidforname",
        "hostname mismatch",
        "invalid peer certificate",
        "invalidcertificate",
        "untrusted root",
        "not trusted",
        "certificate is not trusted",
        "certnottrusted",
        "certificato",
    ];
    // Windows: SEC_E_UNTRUSTED_ROOT, SEC_E_WRONG_PRINCIPAL, SEC_E_CERT_EXPIRED, CERT_E_UNTRUSTEDROOT,
    // CERT_E_CN_NO_MATCH, CERT_E_EXPIRED (signed and hex forms)
    let codes = [
        "-2146893019", "-2146893022", "-2146893016", "-2146762487", "-2146762481", "-2146762495", "0x80090325", "0x80090322", "0x80090328", "0x800b0109",
        "0x800b010f", "0x800b0101",
    ];
    let ours = [own::CERT_CHANGED, own::CA_UNREADABLE, own::CA_EMPTY];
    words.iter().any(|w| l.contains(w)) || codes.iter().any(|c| l.contains(c)) || ours.iter().any(|m| own::says(e, m))
}

// ------------------------------------------------------------------------------------- X.509

/// One DER element: (tag, content), moving `pos` past it.
fn tlv<'a>(b: &'a [u8], pos: &mut usize) -> Option<(u8, &'a [u8])> {
    let tag = *b.get(*pos)?;
    let first = *b.get(*pos + 1)? as usize;
    let mut at = *pos + 2;
    let len = if first < 0x80 {
        first
    } else {
        let n = first & 0x7f;
        if n == 0 || n > 4 {
            return None;
        }
        let mut l = 0usize;
        for _ in 0..n {
            l = (l << 8) | *b.get(at)? as usize;
            at += 1;
        }
        l
    };
    let end = at.checked_add(len)?;
    let content = b.get(at..end)?;
    *pos = end;
    Some((tag, content))
}

fn der_string(tag: u8, v: &[u8]) -> String {
    match tag {
        // BMPString
        0x1e => String::from_utf16_lossy(&v.chunks(2).filter(|c| c.len() == 2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        _ => String::from_utf8_lossy(v).to_string(),
    }
}

/// "CN=…, O=…" from a Name.
fn name_text(name: &[u8]) -> String {
    let mut parts = Vec::new();
    let mut p = 0;
    while let Some((_, set)) = tlv(name, &mut p) {
        let mut q = 0;
        while let Some((_, atv)) = tlv(set, &mut q) {
            let mut r = 0;
            let (Some((_, oid)), Some((tag, val))) = (tlv(atv, &mut r), tlv(atv, &mut r)) else { continue };
            let key = match oid {
                [0x55, 0x04, 0x03] => "CN",
                [0x55, 0x04, 0x0a] => "O",
                [0x55, 0x04, 0x0b] => "OU",
                [0x55, 0x04, 0x06] => "C",
                _ => continue,
            };
            parts.push(format!("{key}={}", der_string(tag, val)));
        }
    }
    parts.join(", ")
}

fn time_text(tag: u8, v: &[u8]) -> String {
    let s = String::from_utf8_lossy(v).to_string();
    // the dates are cut at fixed positions: only plain ASCII (the certificate comes from the
    // server, a character of more than one byte there would make the cut fail)
    if !s.is_ascii() {
        return s;
    }
    match tag {
        // UTCTime YYMMDDhhmmssZ
        0x17 if s.len() >= 6 => {
            let yy: u32 = s[0..2].parse().unwrap_or(0);
            let year = if yy >= 50 { 1900 + yy } else { 2000 + yy };
            format!("{year}-{}-{}", &s[2..4], &s[4..6])
        }
        // GeneralizedTime YYYYMMDDhhmmssZ
        0x18 if s.len() >= 8 => format!("{}-{}-{}", &s[0..4], &s[4..6], &s[6..8]),
        _ => s,
    }
}

/// Reads subject, issuer, expiry and names of a DER certificate (whatever can be read).
pub fn describe(der: &[u8], host: &str) -> CertInfo {
    let mut info = CertInfo { host: host.to_string(), sha256: fingerprint(der), ..Default::default() };
    let mut p = 0;
    let Some((_, cert)) = tlv(der, &mut p) else { return info };
    let mut p = 0;
    let Some((_, tbs)) = tlv(cert, &mut p) else { return info };
    let mut p = 0;
    let mut items = Vec::new();
    while let Some(x) = tlv(tbs, &mut p) {
        items.push(x);
    }
    // [0] version is optional
    let skip = usize::from(items.first().is_some_and(|x| x.0 == 0xa0));
    let get = |i: usize| items.get(skip + i).copied();
    // serial, signature algorithm, issuer, validity, subject, key, then [3] extensions
    if let Some((_, issuer)) = get(2) {
        info.issuer = name_text(issuer);
    }
    if let Some((_, validity)) = get(3) {
        let mut q = 0;
        let _ = tlv(validity, &mut q);
        if let Some((tag, v)) = tlv(validity, &mut q) {
            info.valid_until = time_text(tag, v);
        }
    }
    if let Some((_, subject)) = get(4) {
        info.subject = name_text(subject);
    }
    info.self_signed = !info.subject.is_empty() && info.subject == info.issuer;
    for (tag, ext) in items.iter().skip(skip + 5) {
        if *tag != 0xa3 {
            continue;
        }
        let mut q = 0;
        let Some((_, list)) = tlv(ext, &mut q) else { continue };
        let mut r = 0;
        while let Some((_, e)) = tlv(list, &mut r) {
            let mut s = 0;
            let Some((_, oid)) = tlv(e, &mut s) else { continue };
            if oid != [0x55, 0x1d, 0x11] {
                continue;
            }
            // [critical BOOLEAN] then OCTET STRING with GeneralNames
            let mut val = tlv(e, &mut s);
            if val.is_some_and(|v| v.0 == 0x01) {
                val = tlv(e, &mut s);
            }
            let Some((_, octets)) = val else { continue };
            let mut t = 0;
            let Some((_, names)) = tlv(octets, &mut t) else { continue };
            let mut u = 0;
            while let Some((tag, n)) = tlv(names, &mut u) {
                match tag {
                    0x82 => info.names.push(String::from_utf8_lossy(n).to_string()),
                    0x87 if n.len() == 4 => info.names.push(format!("{}.{}.{}.{}", n[0], n[1], n[2], n[3])),
                    0x87 if n.len() == 16 => {
                        let a: [u8; 16] = n.try_into().unwrap_or([0; 16]);
                        info.names.push(std::net::Ipv6Addr::from(a).to_string())
                    }
                    _ => {}
                }
            }
        }
    }
    info
}

// ------------------------------------------------------------------------------------- rustls

/// Checks nothing: the probe only wants to see the certificate. Signatures are still checked.
#[derive(Debug)]
pub struct NoVerify(pub Arc<rustls::crypto::CryptoProvider>);

/// Accepts exactly one certificate (its SHA-256), whoever issued it and whatever its names.
#[derive(Debug)]
pub struct PinVerify {
    pub provider: Arc<rustls::crypto::CryptoProvider>,
    pub sha256: String,
}

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};

macro_rules! signatures {
    () => {
        fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
            rustls::crypto::verify_tls12_signature(m, c, d, &self.provider().signature_verification_algorithms)
        }
        fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
            rustls::crypto::verify_tls13_signature(m, c, d, &self.provider().signature_verification_algorithms)
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.provider().signature_verification_algorithms.supported_schemes()
        }
    };
}

impl NoVerify {
    fn provider(&self) -> &rustls::crypto::CryptoProvider {
        &self.0
    }
}

impl PinVerify {
    fn provider(&self) -> &rustls::crypto::CryptoProvider {
        &self.provider
    }
}

impl ServerCertVerifier for NoVerify {
    fn verify_server_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    signatures!();
}

impl ServerCertVerifier for PinVerify {
    fn verify_server_cert(&self, end: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        if same_fingerprint(&fingerprint(end.as_ref()), &self.sha256) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General(own::fill(own::CERT_CHANGED, &[("nuova", &fingerprint(end.as_ref())), ("fidata", &self.sha256)]))) // i18n:ok, a value's name
        }
    }
    signatures!();
}

fn ca_file_error(file: &str, e: &dyn std::fmt::Display) -> String {
    tf!("File CA {file}: {errore}", file = file, errore = e)
}

/// The certificates of a PEM file (a CA chosen by the person).
pub fn pem_certs(path: &str) -> Result<Vec<CertificateDer<'static>>, String> {
    use base64::Engine;
    let text = std::fs::read_to_string(path).map_err(|e| ca_file_error(path, &e))?;
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    for line in text.lines() {
        let l = line.trim();
        if l == "-----BEGIN CERTIFICATE-----" {
            cur = Some(String::new());
        } else if l == "-----END CERTIFICATE-----" {
            if let Some(b) = cur.take() {
                let der = base64::engine::general_purpose::STANDARD.decode(b).map_err(|_| own::fill(own::CA_UNREADABLE, &[("file", &path)]))?;
                out.push(CertificateDer::from(der));
            }
        } else if let Some(b) = cur.as_mut() {
            b.push_str(l);
        }
    }
    if out.is_empty() {
        return Err(own::fill(own::CA_EMPTY, &[("file", &path)]));
    }
    Ok(out)
}

/// The rustls settings for a connection: one pinned certificate, any certificate, or the usual
/// roots (plus a CA file).
/// The system's TLS (SChannel, Secure Transport, OpenSSL) as the connection asks: verified
/// against the system's authorities and an optional CA file, or anything accepted. The name is
/// given when connecting. Used by PostgreSQL and by the SSH tunnel for MySQL: the same TLS the
/// MySQL driver uses on its own, so older servers (MySQL 5.7 with DHE only) work the same.
pub fn native_connector(cfg: &ConnectionConfig) -> Result<native_tls::TlsConnector, String> {
    let mut b = native_tls::TlsConnector::builder();
    b.danger_accept_invalid_certs(cfg.trust_server_cert).danger_accept_invalid_hostnames(cfg.trust_server_cert);
    if !cfg.trust_server_cert && !cfg.ca_file.trim().is_empty() {
        let pem = std::fs::read(cfg.ca_file.trim()).map_err(|e| ca_file_error(cfg.ca_file.trim(), &e))?;
        let ca = native_tls::Certificate::from_pem(&pem).map_err(|e| ca_file_error(cfg.ca_file.trim(), &e))?;
        b.add_root_certificate(ca);
    }
    b.build().map_err(|e| e.to_string())
}

pub fn client_config(cfg: &ConnectionConfig) -> Result<rustls::ClientConfig, String> {
    rustls_config(cfg.cert_sha256.as_deref(), cfg.trust_server_cert, &cfg.ca_file)
}

pub fn rustls_config(pin: Option<&str>, accept_any: bool, ca_file: &str) -> Result<rustls::ClientConfig, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = rustls::ClientConfig::builder_with_provider(provider.clone()).with_safe_default_protocol_versions().map_err(|e| e.to_string())?;
    Ok(if let Some(fp) = pin.filter(|f| !f.is_empty()) {
        builder.dangerous().with_custom_certificate_verifier(Arc::new(PinVerify { provider, sha256: fp.to_string() })).with_no_client_auth()
    } else if accept_any {
        builder.dangerous().with_custom_certificate_verifier(Arc::new(NoVerify(provider))).with_no_client_auth()
    } else {
        let mut roots = rustls::RootCertStore { roots: system_roots().to_vec() };
        if !ca_file.trim().is_empty() {
            for c in pem_certs(ca_file.trim())? {
                roots.add(c).map_err(|e| tf!("File CA: {errore}", errore = e))?;
            }
        }
        builder.with_root_certificates(roots).with_no_client_auth()
    })
}

/// The certificate authorities trusted by the system (Windows certificate store, macOS
/// Keychain, the Linux bundle), read once: so a company's own authority installed there works
/// as with the drivers that use the system's TLS. If they can't be read, the ones built into
/// Dbnova (Mozilla's list), with a line in the log.
fn system_roots() -> &'static [rustls::pki_types::TrustAnchor<'static>] {
    static ROOTS: std::sync::OnceLock<Vec<rustls::pki_types::TrustAnchor<'static>>> = std::sync::OnceLock::new();
    ROOTS.get_or_init(|| {
        let found = rustls_native_certs::load_native_certs();
        let mut store = rustls::RootCertStore::empty();
        let (added, skipped) = store.add_parsable_certificates(found.certs);
        if added == 0 {
            let why = found.errors.first().map(|e| e.to_string()).unwrap_or_else(|| "nessun certificato trovato".into()); // i18n:ok (log)
            crate::applog::write(&format!("TLS: autorità di certificazione del sistema non leggibili ({why}): uso quelle incluse in Dbnova"));
            return webpki_roots::TLS_SERVER_ROOTS.to_vec();
        }
        if skipped > 0 || !found.errors.is_empty() {
            crate::applog::write(&format!("TLS: {added} autorità di certificazione del sistema, {skipped} non leggibili ({} errori)", found.errors.len()));
        }
        store.roots
    })
}

/// "localhost" or an address, as rustls wants it.
pub fn server_name(host: &str) -> Result<ServerName<'static>, String> {
    ServerName::try_from(host.trim_matches(['[', ']']).to_string()).map_err(|e| tf!("Nome del server non valido per TLS ({host}): {errore}", host = host, errore = e))
}

// ------------------------------------------------------------------------------------- probe

/// Where the server is, for the probe.
pub fn endpoint(cfg: &ConnectionConfig) -> Result<(String, u16), String> {
    let default_port = match cfg.kind {
        DriverKind::Postgres => 5432,
        DriverKind::MySql => 3306,
        DriverKind::MongoDb => 27017,
        _ => 1433,
    };
    if !cfg.use_url {
        return Ok((cfg.host.trim().to_string(), if cfg.port == 0 { default_port } else { cfg.port }));
    }
    match cfg.kind {
        DriverKind::MongoDb => {
            let t = super::mongo::target_from(cfg)?;
            t.hosts.first().cloned().ok_or_else(|| t!("Nessun server indicato").to_string())
        }
        _ => {
            let u = cfg.url.trim().trim_start_matches("jdbc:");
            let after = u.split_once("://").map(|x| x.1).ok_or(t!("Indirizzo senza server"))?;
            let hostport = after.split(['/', '?', ';']).next().unwrap_or("");
            let hostport = hostport.rsplit('@').next().unwrap_or(hostport);
            Ok(match hostport.rsplit_once(':') {
                Some((h, p)) if !h.ends_with(']') || hostport.starts_with('[') => (h.trim_matches(['[', ']']).to_string(), p.parse().unwrap_or(default_port)),
                _ => (hostport.to_string(), default_port),
            })
        }
    }
}

fn read_exact(s: &mut TcpStream, n: usize) -> Result<Vec<u8>, String> {
    let mut b = vec![0u8; n];
    s.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(b)
}

/// Reads the server's certificate without logging in, for the "certificate not verified" window.
pub fn probe(cfg: &ConnectionConfig) -> Result<CertInfo, String> {
    let (host, _) = endpoint(cfg)?;
    let der = server_cert(cfg)?;
    let mut info = describe(&der, &host);
    info.can_pin = can_pin(cfg);
    Ok(info)
}

/// The words of `server_cert` when the server has no TLS at all.
const NO_TLS: &str = tn!("il server non offre connessioni cifrate");

/// The server's certificate (DER), read without checking it and without logging in. Through the
/// SSH tunnel (`cfg.via`) the connection goes there, with the server's real name.
fn server_cert(cfg: &ConnectionConfig) -> Result<Vec<u8>, String> {
    let (host, port) = endpoint(cfg)?;
    let timeout = Duration::from_millis(cfg.connect_timeout_ms.clamp(1000, 15_000));
    let addr = match cfg.via {
        Some(v) => v,
        None => super::net::connect_addr(&host, port, timeout)?,
    };
    let mut tcp = TcpStream::connect_timeout(&addr, timeout).map_err(|e| e.to_string())?;
    tcp.set_read_timeout(Some(timeout)).ok();
    tcp.set_write_timeout(Some(timeout)).ok();
    match cfg.kind {
        DriverKind::Postgres => {
            // SSLRequest: length 8, code 80877103
            tcp.write_all(&[0, 0, 0, 8, 0x04, 0xd2, 0x16, 0x2f]).map_err(|e| e.to_string())?;
            if read_exact(&mut tcp, 1)? != b"S" {
                return Err(crate::i18n::tr(NO_TLS).into());
            }
        }
        DriverKind::MySql => {
            // the server's greeting, then an SSL request with the same capabilities
            let head = read_exact(&mut tcp, 4)?;
            let len = head[0] as usize | (head[1] as usize) << 8 | (head[2] as usize) << 16;
            if len == 0 || len > 1 << 16 {
                return Err(t!("saluto del server non valido").into());
            }
            let greet = read_exact(&mut tcp, len)?;
            let nul = greet.iter().skip(1).position(|b| *b == 0).ok_or(t!("saluto del server non valido"))? + 1;
            let caps_at = nul + 1 + 4 + 8 + 1;
            let caps = greet.get(caps_at..caps_at + 2).map(|c| u16::from_le_bytes([c[0], c[1]])).ok_or(t!("saluto del server non valido"))?;
            if caps & 0x0800 == 0 {
                return Err(crate::i18n::tr(NO_TLS).into());
            }
            let flags: u32 = 0x0001 | 0x0200 | 0x0800 | 0x8000 | 0x0008_0000;
            let mut p = vec![32, 0, 0, 1];
            p.extend_from_slice(&flags.to_le_bytes());
            p.extend_from_slice(&0x0100_0000u32.to_le_bytes());
            p.push(45);
            p.extend_from_slice(&[0u8; 23]);
            tcp.write_all(&p).map_err(|e| e.to_string())?;
        }
        DriverKind::MongoDb => {}
        _ => return Err(t!("per SQL Server i dettagli del certificato non si possono leggere prima dell'accesso").into()),
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(NoVerify(provider)))
        .with_no_client_auth();
    let mut conn = rustls::ClientConnection::new(Arc::new(config), server_name(&host)?).map_err(|e| e.to_string())?;
    while conn.is_handshaking() {
        conn.complete_io(&mut tcp).map_err(|e| format!("TLS: {e}"))?;
    }
    Ok(conn.peer_certificates().and_then(|c| c.first()).ok_or(t!("il server non ha mandato un certificato"))?.as_ref().to_vec())
}

/// Whether "Fidati di questo certificato" is possible: PostgreSQL, and MongoDB on one server
/// (the direct client); the other drivers only take a CA file.
pub fn can_pin(cfg: &ConnectionConfig) -> bool {
    match cfg.kind {
        DriverKind::Postgres => true,
        DriverKind::MongoDb => super::mongo::target_from(cfg).map(|t| !t.srv && t.hosts.len() == 1 && t.replica_set.is_empty()).unwrap_or(false),
        _ => false,
    }
}

// ------------------------------------------------------------------------------------- PostgreSQL

/// PostgreSQL over rustls with one pinned certificate (the usual connections keep native TLS).
#[derive(Clone)]
pub struct PgRustls {
    pub config: Arc<rustls::ClientConfig>,
}

pub struct PgRustlsConnect {
    config: Arc<rustls::ClientConfig>,
    name: ServerName<'static>,
}

pub struct PgRustlsStream<S>(tokio_rustls::client::TlsStream<S>);

impl<S> ::postgres::tls::MakeTlsConnect<S> for PgRustls
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    type Stream = PgRustlsStream<S>;
    type TlsConnect = PgRustlsConnect;
    type Error = String;
    fn make_tls_connect(&mut self, domain: &str) -> Result<PgRustlsConnect, String> {
        Ok(PgRustlsConnect { config: self.config.clone(), name: server_name(domain)? })
    }
}

impl<S> ::postgres::tls::TlsConnect<S> for PgRustlsConnect
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    type Stream = PgRustlsStream<S>;
    type Error = std::io::Error;
    type Future = std::pin::Pin<Box<dyn std::future::Future<Output = std::io::Result<PgRustlsStream<S>>> + Send>>;
    fn connect(self, stream: S) -> Self::Future {
        let c = tokio_rustls::TlsConnector::from(self.config);
        Box::pin(async move { c.connect(self.name, stream).await.map(PgRustlsStream) })
    }
}

impl<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin> ::postgres::tls::TlsStream for PgRustlsStream<S> {
    fn channel_binding(&self) -> ::postgres::tls::ChannelBinding {
        ::postgres::tls::ChannelBinding::none()
    }
}

impl<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin> tokio::io::AsyncRead for PgRustlsStream<S> {
    fn poll_read(self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>, buf: &mut tokio::io::ReadBuf<'_>) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().0).poll_read(cx, buf)
    }
}

impl<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin> tokio::io::AsyncWrite for PgRustlsStream<S> {
    fn poll_write(self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>, buf: &[u8]) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.get_mut().0).poll_write(cx, buf)
    }
    fn poll_flush(self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().0).poll_flush(cx)
    }
    fn poll_shutdown(self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().0).poll_shutdown(cx)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A self-signed certificate (CN=db.example.test, SAN db.example.test and 127.0.0.1),
    /// made for this test only.
    pub(crate) fn sample_cert() -> Vec<u8> {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.decode(SAMPLE_PEM.lines().filter(|l| !l.starts_with("-----")).collect::<String>()).unwrap()
    }

    // self-signed certificate and key generated only for the tests (see tests/data/README.md)
    const SAMPLE_PEM: &str = include_str!("../../tests/data/sample-cert.pem");

    #[test]
    fn reads_a_certificate() {
        let der = sample_cert();
        let info = describe(&der, "db.example.test");
        assert!(info.subject.contains("CN=db.example.test"), "{info:?}");
        assert!(info.self_signed, "{info:?}");
        assert!(info.names.iter().any(|n| n == "db.example.test"), "{info:?}");
        assert!(info.names.iter().any(|n| n == "127.0.0.1"), "{info:?}");
        assert_eq!(info.sha256.len(), 64 + 31);
        assert!(info.valid_until.starts_with("20"), "{info:?}");
        // damaged bytes never panic
        for cut in [0, 1, 5, 40, der.len() / 2] {
            let _ = describe(&der[..cut], "x");
        }
        let _ = describe(&[0x30, 0x84, 0xff, 0xff, 0xff, 0xff], "x");
    }

    #[test]
    fn fingerprints_compare_whatever_the_format() {
        let fp = fingerprint(b"abc");
        assert!(same_fingerprint(&fp, &fp.replace(':', "").to_lowercase()));
        assert!(!same_fingerprint(&fp, &fingerprint(b"abd")));
        assert!(!same_fingerprint("", ""), "an empty pin never matches");
    }

    #[test]
    fn certificate_errors_are_recognised() {
        for e in [
            "error performing TLS handshake: certificate verify failed: self signed certificate",
            "La catena di certificati è stata emessa da un'autorità non disponibile come attendibile. (os error -2146762487)",
            "invalid peer certificate: UnknownIssuer",
            "The certificate is not trusted",
        ] {
            assert!(is_cert_error(e), "{e}");
        }
        assert!(!is_cert_error("password authentication failed for user \"app\""));
        assert!(!is_cert_error("Connection refused (os error 10061)"));
    }

    #[test]
    fn pinned_certificate_is_the_only_one_accepted() {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let der = sample_cert();
        let name = server_name("db.example.test").unwrap();
        let pin = PinVerify { provider: provider.clone(), sha256: fingerprint(&der) };
        assert!(pin.verify_server_cert(&CertificateDer::from(der.clone()), &[], &name, &[], UnixTime::now()).is_ok());
        let other = PinVerify { provider, sha256: fingerprint(b"another certificate") };
        assert!(other.verify_server_cert(&CertificateDer::from(der), &[], &name, &[], UnixTime::now()).is_err());
    }

    /// A local TLS server with the test certificate: `pg` first answers PostgreSQL's SSLRequest.
    pub(crate) fn tls_server(pg: bool) -> u16 {
        use base64::Engine;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let key_pem = include_str!("../../tests/data/sample-key.pem");
        let key = base64::engine::general_purpose::STANDARD.decode(key_pem.lines().filter(|l| !l.starts_with("-----")).collect::<String>()).unwrap();
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![CertificateDer::from(sample_cert())], rustls::pki_types::PrivateKeyDer::Pkcs8(key.into()))
            .unwrap();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            if pg {
                let mut req = [0u8; 8];
                s.read_exact(&mut req).unwrap();
                s.write_all(b"S").unwrap();
            }
            let mut conn = rustls::ServerConnection::new(Arc::new(config)).unwrap();
            while conn.is_handshaking() {
                if conn.complete_io(&mut s).is_err() {
                    return;
                }
            }
        });
        port
    }

    #[test]
    fn probe_reads_the_server_certificate() {
        for (kind, pg) in [(DriverKind::Postgres, true), (DriverKind::MongoDb, false)] {
            let port = tls_server(pg);
            let cfg = ConnectionConfig { kind, host: "127.0.0.1".into(), port, connect_timeout_ms: 3000, ..Default::default() };
            let info = probe(&cfg).unwrap_or_else(|e| panic!("{kind:?}: {e}"));
            assert_eq!(info.sha256, fingerprint(&sample_cert()), "{kind:?}");
            assert!(info.subject.contains("db.example.test"));
            assert_eq!(info.can_pin, true, "{kind:?}");
        }
    }

    #[test]
    fn the_certificate_window_reads_through_the_tunnel() {
        // the certificate window reads it through the tunnel too, with the real name
        let port = tls_server(true);
        let via = Some(std::net::SocketAddr::from(([127, 0, 0, 1], port)));
        let cfg = ConnectionConfig { kind: DriverKind::Postgres, host: "db.example.test".into(), port: 5432, via, connect_timeout_ms: 3000, ..Default::default() };
        let info = probe(&cfg).unwrap();
        assert_eq!(info.host, "db.example.test");
        assert_eq!(info.sha256, fingerprint(&sample_cert()));
    }

    #[test]
    fn new_connections_check_certificates() {
        let c = ConnectionConfig::for_driver(crate::model::driver("postgres"));
        assert!(!c.trust_server_cert, "a new connection must verify the server's certificate");
        assert!(!ConnectionConfig::default().trust_server_cert);
        for d in ["mysql", "sqlserver", "mongodb", "azuresql", "cosmos"] {
            assert!(!ConnectionConfig::for_driver(crate::model::driver(d)).trust_server_cert, "{d}");
        }
        // settings written by older versions keep what they had
        let old: ConnectionConfig = serde_json::from_str(r#"{"name": "Docker", "kind": "SqlServer", "trust_server_cert": true}"#).unwrap();
        assert!(old.trust_server_cert && old.insecure_tls());
        assert_eq!(old.cert_sha256, None);
    }

    /// Dates of a certificate made up on purpose (characters of more than one byte) don't crash.
    #[test]
    fn odd_certificate_dates_do_not_panic() {
        assert_eq!(time_text(0x17, b"261127120000Z"), "2026-11-27");
        assert_eq!(time_text(0x18, b"20261127120000Z"), "2026-11-27");
        for v in ["1é3456Z".as_bytes(), "2026é1127Z".as_bytes(), &[0x31, 0xff, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37]] {
            let _ = time_text(0x17, v);
            let _ = time_text(0x18, v);
        }
    }
}
