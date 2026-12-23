//! MySQL through the SSH tunnel: the TLS of the connection is done here, inside the tunnel, with
//! the database's real name. The `mysql` driver can only check the certificate against the
//! address it connects to (the tunnel's 127.0.0.1), so this bridge stands between the two and
//! speaks the protocol's SSL request on both sides:
//!
//! 1. the server's greeting (in clear, as always in MySQL): without TLS the connection stops
//!    when TLS is required, before anything of the login; otherwise it goes on in clear (marked);
//! 2. the driver's SSL request goes to the server as it is, then TLS with the real name and the
//!    configured checks, with the system's TLS like the driver itself (system authorities, CA
//!    file, or any certificate when asked);
//! 3. the driver does its own TLS with the bridge (a certificate made at start, never checked:
//!    the driver is told to accept it, it's this program on 127.0.0.1), and from then on the
//!    bytes pass from one TLS to the other as they are (login, compression, commands).
//!
//! So the certificate is checked on the same TLS session that carries the login, the driver
//! sees an encrypted connection (it sends what it would send to the server directly, e.g. the
//! password inside TLS for caching_sha2_password), and every connection through the tunnel
//! (KILL QUERY's too) goes through the same check.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const CLIENT_SSL: u32 = 0x0800;
/// Greetings and SSL requests are small: anything bigger isn't one.
const MAX_PACKET: usize = 1 << 16;

/// What stops a connection that must be encrypted (the words "TLS:" make it a TLS problem).
pub const NO_TLS: &str =
    tn!("TLS: il server MySQL non offre connessioni cifrate e la connessione cifrata è obbligatoria: interrotta prima dell'accesso, nome utente e password non sono stati inviati");

/// How the tunnel does MySQL's TLS for one connection.
#[derive(Clone)]
pub struct Setup {
    pub connector: tokio_native_tls::TlsConnector,
    /// the database's real name, as written in the connection
    pub name: String,
    /// "Obbligatoria": a server without TLS is an error ("Se disponibile": in clear, marked)
    pub required: bool,
}

struct Packet {
    seq: u8,
    payload: Vec<u8>,
}

async fn read_packet<R: AsyncRead + Unpin>(r: &mut R) -> io::Result<Packet> {
    let mut h = [0u8; 4];
    r.read_exact(&mut h).await?;
    let len = h[0] as usize | (h[1] as usize) << 8 | (h[2] as usize) << 16;
    if len > MAX_PACKET {
        return Err(io::Error::new(io::ErrorKind::InvalidData, t!("pacchetto MySQL troppo grande prima della cifratura")));
    }
    let mut payload = vec![0; len];
    r.read_exact(&mut payload).await?;
    Ok(Packet { seq: h[3], payload })
}

async fn write_packet<W: AsyncWrite + Unpin>(w: &mut W, p: &Packet) -> io::Result<()> {
    let len = p.payload.len();
    let mut b = Vec::with_capacity(4 + len);
    b.extend_from_slice(&[len as u8, (len >> 8) as u8, (len >> 16) as u8, p.seq]);
    b.extend_from_slice(&p.payload);
    w.write_all(&b).await?;
    w.flush().await
}

/// The capability flags (lower 16 bits) of a protocol 10 greeting (MySQL and MariaDB); None when
/// it isn't one.
pub fn greeting_caps(g: &[u8]) -> Option<u16> {
    if g.first() != Some(&10) {
        return None;
    }
    let nul = g.iter().skip(1).position(|b| *b == 0)? + 1;
    // version NUL, connection id (4), first part of the nonce (8), filler (1)
    let at = nul + 1 + 4 + 8 + 1;
    g.get(at..at + 2).map(|c| u16::from_le_bytes([c[0], c[1]]))
}

/// The driver's first packet is an SSL request (32 bytes, CLIENT_SSL), not a login in clear.
fn is_ssl_request(p: &[u8]) -> bool {
    p.len() == 32 && u32::from_le_bytes([p[0], p[1], p[2], p[3]]) & CLIENT_SSL != 0
}

/// The TLS the bridge offers the driver on 127.0.0.1: a certificate made once per run, never
/// written anywhere (the driver is told to accept it: it is only this program).
fn local_tls() -> Result<Arc<rustls::ServerConfig>, String> {
    static CONFIG: OnceLock<Result<Arc<rustls::ServerConfig>, String>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let key = rcgen::KeyPair::generate().map_err(|e| e.to_string())?;
            let cert = rcgen::CertificateParams::new(vec!["localhost".to_string()]).and_then(|p| p.self_signed(&key)).map_err(|e| e.to_string())?;
            let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|e| e.to_string())?
                .with_no_client_auth()
                .with_single_cert(vec![cert.der().clone()], rustls::pki_types::PrivateKeyDer::Pkcs8(key.serialize_der().into()))
                .map_err(|e| e.to_string())?;
            Ok(Arc::new(config))
        })
        .clone()
}

/// One connection of the driver (`client`, the tunnel's local port) to the server (`server`, the
/// SSH channel). An error before the login can leave is returned (TLS, a server without TLS when
/// it is required, a driver that doesn't ask for TLS): the caller records it before `client` is
/// closed, so the driver's error can be explained. `plain`: set when it goes on without TLS.
pub async fn bridge<C, S>(client: &mut C, mut server: S, setup: Setup, plain: &AtomicBool) -> Result<(), String>
where
    C: AsyncRead + AsyncWrite + Unpin,
    S: AsyncRead + AsyncWrite + Unpin,
{
    let greet = read_packet(&mut server).await.map_err(|e| tf!("saluto del server MySQL non letto: {errore}", errore = e))?;
    // the server refuses at once (too many connections, host blocked): its message to the driver
    if greet.payload.first() == Some(&0xff) {
        write_packet(client, &greet).await.map_err(|e| e.to_string())?;
        let _ = tokio::io::copy_bidirectional(client, &mut server).await;
        return Ok(());
    }
    let caps = greeting_caps(&greet.payload).ok_or(t!("saluto del server MySQL non valido"))?;
    if caps as u32 & CLIENT_SSL == 0 {
        if setup.required {
            return Err(crate::i18n::tr(NO_TLS).into());
        }
        // "Se disponibile": in clear, as the driver alone would do (the connection says so)
        plain.store(true, Ordering::SeqCst);
        write_packet(client, &greet).await.map_err(|e| e.to_string())?;
        let _ = tokio::io::copy_bidirectional(client, &mut server).await;
        return Ok(());
    }
    let local = local_tls()?;
    write_packet(client, &greet).await.map_err(|e| e.to_string())?;
    let request = read_packet(client).await.map_err(|e| tf!("richiesta SSL del driver non letta: {errore}", errore = e))?;
    if !is_ssl_request(&request.payload) {
        // a login in clear: it never leaves this computer
        return Err(t!("TLS: il driver MySQL non ha chiesto la cifratura: accesso fermato").into());
    }
    write_packet(&mut server, &request).await.map_err(|e| e.to_string())?;
    let mut remote = setup.connector.connect(&setup.name, server).await.map_err(|e| format!("TLS: {e}"))?;
    let mut near = tokio_rustls::TlsAcceptor::from(local).accept(client).await.map_err(|e| tf!("TLS verso il driver: {errore}", errore = e))?;
    let _ = tokio::io::copy_bidirectional(&mut near, &mut remote).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::time::Duration;

    const T: Duration = Duration::from_secs(10);
    const USER: &str = "utente_prova";
    const PASS: &str = "Segreta-di-prova-1";
    const NATIVE: &[u8] = b"mysql_native_password";
    const SHA2: &[u8] = b"caching_sha2_password";
    const CLIENT_COMPRESS: u32 = 0x0020;

    /// How the fake server goes through the login, after the driver's answer.
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Login {
        /// mysql_native_password: OK at once
        Native,
        /// caching_sha2_password, password in the server's cache: "fast auth" then OK
        Sha2Fast,
        /// caching_sha2_password full authentication: on an encrypted connection the driver sends
        /// the password itself (as a real server expects there; asking for the RSA key would fail)
        Sha2Full,
        /// the server switches from caching_sha2_password to mysql_native_password
        Switch,
        /// the password is wrong: ERR
        Refused,
    }

    #[derive(Clone, Copy)]
    struct Server {
        tls: bool,
        login: Login,
        compress: bool,
        mariadb: bool,
    }

    fn server(tls: bool, login: Login) -> Server {
        Server { tls, login, compress: false, mariadb: false }
    }

    /// What the fake server saw.
    #[derive(Debug, Default)]
    struct Seen {
        /// the SSL request came in clear, with CLIENT_SSL, as packet 1
        ssl_request: bool,
        /// the login answer came inside TLS as packet 2, with CLIENT_SSL and the user name
        login_in_tls: bool,
        /// bytes received in clear after the greeting (besides the SSL request)
        clear_after_greeting: Vec<u8>,
        /// the steps of the login it went through, in order
        steps: Vec<String>,
        /// a command after the login (COM_PING or COM_QUERY), with the packet number it had
        ping: Option<u8>,
        command: Vec<u8>,
        error: Option<String>,
    }

    fn le3(n: usize) -> [u8; 3] {
        [n as u8, (n >> 8) as u8, (n >> 16) as u8]
    }

    fn greeting(s: &Server) -> Vec<u8> {
        let mut caps: u32 = 0x0001 | 0x0004 | 0x0008 | 0x0200 | 0x2000 | 0x8000 | 0x0008_0000 | 0x0010_0000;
        if s.tls {
            caps |= CLIENT_SSL;
        }
        if s.compress {
            caps |= CLIENT_COMPRESS;
        }
        if s.mariadb {
            // MariaDB: no CLIENT_MYSQL (bit 0), the extended capabilities in the last 4 reserved bytes
            caps &= !0x0001;
        }
        let version: &[u8] = if s.mariadb { b"5.5.5-10.11.6-MariaDB-prova" } else { b"8.4.0-prova" };
        let plugin = if s.login == Login::Native { NATIVE } else { SHA2 };
        let mut g = vec![10];
        g.extend_from_slice(version);
        g.push(0);
        g.extend_from_slice(&7u32.to_le_bytes());
        g.extend_from_slice(b"abcdefgh");
        g.push(0);
        g.extend_from_slice(&(caps as u16).to_le_bytes());
        g.push(45);
        g.extend_from_slice(&2u16.to_le_bytes());
        g.extend_from_slice(&((caps >> 16) as u16).to_le_bytes());
        g.push(21);
        g.extend_from_slice(&[0u8; 6]);
        g.extend_from_slice(&(if s.mariadb { 0x0000_0004u32 } else { 0 }).to_le_bytes());
        g.extend_from_slice(b"ijklmnopqrst");
        g.push(0);
        g.extend_from_slice(plugin);
        g.push(0);
        g
    }

    fn send<W: Write>(w: &mut W, seq: u8, payload: &[u8]) {
        let mut b = le3(payload.len()).to_vec();
        b.push(seq);
        b.extend_from_slice(payload);
        w.write_all(&b).unwrap();
        w.flush().unwrap();
    }

    fn recv<R: Read>(r: &mut R) -> std::io::Result<(u8, Vec<u8>)> {
        let mut h = [0u8; 4];
        r.read_exact(&mut h)?;
        let len = h[0] as usize | (h[1] as usize) << 8 | (h[2] as usize) << 16;
        let mut p = vec![0; len];
        r.read_exact(&mut p)?;
        Ok((h[3], p))
    }

    fn ok_packet() -> Vec<u8> {
        vec![0x00, 0, 0, 0x02, 0, 0, 0]
    }

    /// A fake MySQL / MariaDB server on one connection: greeting, SSL request and TLS (with the
    /// test certificate for db.example.test), then the login steps of `s.login`, checking every
    /// packet number; after the OK, one COM_PING (compressed when negotiated).
    fn fake_server(s: Server) -> (u16, mpsc::Receiver<Seen>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        // one connection after the other (the driver's, then KILL QUERY's), each reported
        std::thread::spawn(move || loop {
            let Ok((mut tcp, _)) = l.accept() else { return };
            let mut seen = Seen::default();
            tcp.set_read_timeout(Some(T)).unwrap();
            send(&mut tcp, 0, &greeting(&s));
            let r = (|| -> Result<(), String> {
                if !s.tls {
                    // nothing should come; the bridge either stops or passes the bytes
                    let mut b = [0u8; 256];
                    tcp.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
                    while let Ok(n) = tcp.read(&mut b) {
                        if n == 0 {
                            break;
                        }
                        seen.clear_after_greeting.extend_from_slice(&b[..n]);
                    }
                    return Ok(());
                }
                let (seq, req) = recv(&mut tcp).map_err(|e| format!("SSL request: {e}"))?;
                let caps = u32::from_le_bytes([req[0], req[1], req[2], req[3]]);
                seen.ssl_request = seq == 1 && req.len() == 32 && caps & CLIENT_SSL != 0;
                let mut conn = rustls::ServerConnection::new(server_tls()).unwrap();
                let mut tls = rustls::Stream::new(&mut conn, &mut tcp);
                let (seq, login) = recv(&mut tls).map_err(|e| format!("accesso: {e}"))?;
                let caps = u32::from_le_bytes([login[0], login[1], login[2], login[3]]);
                seen.login_in_tls = seq == 2 && caps & CLIENT_SSL != 0 && login.windows(USER.len()).any(|w| w == USER.as_bytes());
                let compress = s.compress && caps & CLIENT_COMPRESS != 0;
                let expect = |got: u8, want: u8, what: &str| if got == want { Ok(()) } else { Err(format!("{what}: pacchetto {got}, atteso {want}")) };
                let mut next = 3u8;
                match s.login {
                    Login::Native => {}
                    Login::Sha2Fast => {
                        send(&mut tls, next, &[0x01, 0x03]);
                        next += 1;
                        seen.steps.push("fast".into());
                    }
                    Login::Sha2Full => {
                        send(&mut tls, next, &[0x01, 0x04]);
                        let (seq, p) = recv(&mut tls).map_err(|e| e.to_string())?;
                        expect(seq, next + 1, "password")?;
                        let mut want = PASS.as_bytes().to_vec();
                        want.push(0);
                        if p != want {
                            return Err(format!("la password attesa dentro TLS, arrivato {p:?}"));
                        }
                        seen.steps.push("password dentro TLS".into());
                        next += 2;
                    }
                    Login::Switch => {
                        let mut sw = vec![0xfe];
                        sw.extend_from_slice(NATIVE);
                        sw.push(0);
                        sw.extend_from_slice(b"12345678901234567890");
                        sw.push(0);
                        send(&mut tls, next, &sw);
                        let (seq, p) = recv(&mut tls).map_err(|e| e.to_string())?;
                        expect(seq, next + 1, "risposta al cambio di metodo")?;
                        if p.len() != 20 {
                            return Err(format!("risposta native di {} byte", p.len()));
                        }
                        seen.steps.push("cambio di metodo".into());
                        next += 2;
                    }
                    Login::Refused => {
                        let mut e = vec![0xff, 0x15, 0x04, b'#'];
                        e.extend_from_slice(b"28000Access denied for user");
                        send(&mut tls, next, &e);
                        seen.steps.push("rifiutato".into());
                        return Ok(());
                    }
                }
                send(&mut tls, next, &ok_packet());
                // a command: COM_PING (0x0e) as packet 0, inside the compressed framing if any
                let (seq, p) = if compress {
                    let mut h = [0u8; 7];
                    tls.read_exact(&mut h).map_err(|e| format!("ping compresso: {e}"))?;
                    let clen = h[0] as usize | (h[1] as usize) << 8 | (h[2] as usize) << 16;
                    let ulen = h[4] as usize | (h[5] as usize) << 8 | (h[6] as usize) << 16;
                    if ulen != 0 {
                        return Err("ping compresso con zlib: non previsto per un pacchetto così piccolo".into());
                    }
                    let mut inner = vec![0; clen];
                    tls.read_exact(&mut inner).map_err(|e| e.to_string())?;
                    seen.steps.push(format!("compresso {}", h[3]));
                    recv(&mut inner.as_slice()).map_err(|e| e.to_string())?
                } else {
                    recv(&mut tls).map_err(|e| format!("ping: {e}"))?
                };
                // COM_PING (0x0e) or COM_QUERY (0x03, KILL QUERY's)
                if !matches!(p.first(), Some(0x0e) | Some(0x03)) {
                    return Err(format!("COM_PING o COM_QUERY attesi, arrivato {p:?}"));
                }
                seen.ping = Some(seq);
                seen.command = p;
                let mut ok = le3(7).to_vec();
                ok.push(1);
                ok.extend_from_slice(&ok_packet());
                if compress {
                    let mut c = le3(ok.len()).to_vec();
                    c.push(1);
                    c.extend_from_slice(&[0, 0, 0]);
                    c.extend_from_slice(&ok);
                    tls.write_all(&c).map_err(|e| e.to_string())?;
                } else {
                    tls.write_all(&ok).map_err(|e| e.to_string())?;
                }
                tls.flush().map_err(|e| e.to_string())?;
                // until the driver closes
                let mut b = [0u8; 64];
                while matches!(tls.read(&mut b), Ok(n) if n > 0) {}
                Ok(())
            })();
            seen.error = r.err();
            if tx.send(seen).is_err() {
                return;
            }
        });
        (port, rx)
    }

    fn pem_der(pem: &str) -> Vec<u8> {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.decode(pem.lines().filter(|l| !l.starts_with("-----")).collect::<String>()).unwrap()
    }

    /// The fake server's TLS: a certificate for db.example.test (and 127.0.0.1) issued by the test
    /// authority (both made only for the tests, see tests/data/README.md).
    fn server_tls() -> Arc<rustls::ServerConfig> {
        let cert = pem_der(include_str!("../../tests/data/test-server-cert.pem"));
        let key = pem_der(include_str!("../../tests/data/test-server-key.pem"));
        Arc::new(
            rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(vec![rustls::pki_types::CertificateDer::from(cert)], rustls::pki_types::PrivateKeyDer::Pkcs8(key.into()))
                .unwrap(),
        )
    }

    /// Verified as in the app: the system's authorities plus a CA file, here the test authority.
    fn connector(ca: &std::path::Path) -> tokio_native_tls::TlsConnector {
        let cfg = crate::model::ConnectionConfig { ca_file: ca.to_string_lossy().into(), ..Default::default() };
        tokio_native_tls::TlsConnector::from(super::super::tls::native_connector(&cfg).unwrap())
    }

    fn setup(name: &str, required: bool) -> Setup {
        // written once: the tests run side by side
        static CA: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
        let ca = CA.get_or_init(|| {
            let p = std::env::temp_dir().join(format!("dbnova-mysql-tls-ca-{}.pem", std::process::id()));
            std::fs::write(&p, include_str!("../../tests/data/test-ca.pem")).unwrap();
            p
        });
        Setup { connector: connector(ca), name: name.into(), required }
    }

    /// The bridge on a local port, towards the fake server: what it returned, and the "in clear" mark.
    fn bridge_to(server_port: u16, setup: Setup) -> (u16, mpsc::Receiver<(Result<(), String>, bool)>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            rt.block_on(async move {
                l.set_nonblocking(true).unwrap();
                let l = tokio::net::TcpListener::from_std(l).unwrap();
                let (mut sock, _) = l.accept().await.unwrap();
                let server = tokio::net::TcpStream::connect(("127.0.0.1", server_port)).await.unwrap();
                let plain = AtomicBool::new(false);
                let r = bridge(&mut sock, server, setup, &plain).await;
                let _ = tx.send((r, plain.load(Ordering::SeqCst)));
            });
        });
        (port, rx)
    }

    /// The real `mysql` driver towards the bridge, as through the tunnel: TLS with the bridge,
    /// whose certificate it accepts.
    fn driver(port: u16, compress: bool) -> Result<::mysql::Conn, String> {
        let o = ::mysql::OptsBuilder::new()
            .ip_or_hostname(Some("127.0.0.1"))
            .tcp_port(port)
            .user(Some(USER))
            .pass(Some(PASS))
            .prefer_socket(false)
            // no SELECT @@max_allowed_packet after the login: the fake server only knows COM_PING
            .max_allowed_packet(Some(16 << 20))
            .tcp_connect_timeout(Some(T))
            .read_timeout(Some(T))
            .compress(compress.then(::mysql::Compression::fast))
            .ssl_opts(Some(::mysql::SslOpts::default().with_danger_accept_invalid_certs(true).with_danger_skip_domain_validation(true)));
        ::mysql::Conn::new(o).map_err(|e| e.to_string())
    }

    /// One connection of the real driver, through the bridge, to the fake server.
    struct Run {
        conn: Result<::mysql::Conn, String>,
        /// what the bridge returned, and the "in clear" mark (once the connection ends)
        bridge: mpsc::Receiver<(Result<(), String>, bool)>,
        /// what the fake server saw (once the connection ends)
        seen: mpsc::Receiver<Seen>,
    }

    fn run(s: Server, name: &str, required: bool) -> Run {
        let (sport, seen) = fake_server(s);
        let (bport, bridge) = bridge_to(sport, setup(name, required));
        let mut conn = driver(bport, s.compress);
        if let Ok(c) = conn.as_mut() {
            c.ping().unwrap_or_else(|e| panic!("{:?}: ping: {e}", s.login));
        }
        Run { conn, bridge, seen }
    }

    /// Every login shape the driver can go through: the packet numbers hold up to the OK, the
    /// command after it passes (also compressed), and the login only ever travels inside TLS.
    #[test]
    fn logins_go_inside_tls_with_the_real_name() {
        let cases = [
            (server(true, Login::Native), vec![]),
            (server(true, Login::Sha2Fast), vec!["fast"]),
            (server(true, Login::Sha2Full), vec!["password dentro TLS"]),
            (server(true, Login::Switch), vec!["cambio di metodo"]),
            (Server { compress: true, ..server(true, Login::Native) }, vec!["compresso 0"]),
            (Server { compress: true, ..server(true, Login::Sha2Full) }, vec!["password dentro TLS", "compresso 0"]),
            (Server { mariadb: true, ..server(true, Login::Native) }, vec![]),
            (Server { mariadb: true, ..server(true, Login::Switch) }, vec!["cambio di metodo"]),
        ];
        for (s, steps) in cases {
            let what = format!("{:?} compress={} mariadb={}", s.login, s.compress, s.mariadb);
            let r = run(s, "db.example.test", true);
            let conn = match r.conn {
                Ok(c) => c,
                Err(e) => panic!("{what}: {e}\nserver: {:?}\nbridge: {:?}", r.seen.recv_timeout(T), r.bridge.recv_timeout(T)),
            };
            drop(conn);
            let seen = r.seen.recv_timeout(T).unwrap();
            assert_eq!(seen.error, None, "{what}: {seen:?}");
            assert!(seen.ssl_request && seen.login_in_tls, "{what}: {seen:?}");
            assert_eq!(seen.steps, steps, "{what}");
            assert_eq!(seen.ping, Some(0), "{what}: commands start again from 0");
            assert_eq!(r.bridge.recv_timeout(T).unwrap(), (Ok(()), false), "{what}");
        }
    }

    /// A wrong password: the server's ERR reaches the driver as its error.
    #[test]
    fn a_refused_login_reaches_the_driver() {
        let r = run(server(true, Login::Refused), "db.example.test", true);
        let e = r.conn.err().expect("refused");
        assert!(e.contains("Access denied"), "{e}");
        let seen = r.seen.recv_timeout(T).unwrap();
        assert_eq!(seen.steps, vec!["rifiutato"]);
        assert!(seen.login_in_tls);
    }

    /// A valid certificate for another name: TLS stops, the login never leaves.
    #[test]
    fn a_certificate_for_another_name_stops_before_the_login() {
        let r = run(server(true, Login::Native), "altro.example.test", true);
        assert!(r.conn.is_err());
        let (b, _) = r.bridge.recv_timeout(T).unwrap();
        let e = b.expect_err("certificate refused");
        // refused (the chain itself is trusted: it is the name), in the certificate window's words
        assert!(super::super::tls::is_cert_error(&e), "{e}");
        let seen = r.seen.recv_timeout(T).unwrap();
        assert!(seen.ssl_request && !seen.login_in_tls, "{seen:?}");
    }

    /// No TLS on the server: with TLS required nothing goes after the greeting; "Se disponibile"
    /// goes on in clear and says so.
    #[test]
    fn a_server_without_tls() {
        let r = run(server(false, Login::Native), "db.example.test", true);
        assert!(r.conn.is_err());
        assert_eq!(r.bridge.recv_timeout(T).unwrap(), (Err(NO_TLS.to_string()), false));
        let seen = r.seen.recv_timeout(T).unwrap();
        assert!(seen.clear_after_greeting.is_empty(), "nothing sent: {:?}", seen.clear_after_greeting);
        // "Se disponibile": the greeting passes (marked as in clear); the driver, asking for TLS,
        // stops by itself without sending anything (the app then connects again without TLS)
        let r = run(server(false, Login::Native), "db.example.test", false);
        let e = r.conn.err().expect("no TLS on the server");
        assert!(e.contains("does not have this capability"), "{e}");
        assert_eq!(r.bridge.recv_timeout(T).unwrap(), (Ok(()), true), "marked as in clear");
        let seen = r.seen.recv_timeout(T).unwrap();
        // at most the driver's COM_QUIT as it closes: no login, no user name
        let sent = &seen.clear_after_greeting;
        assert!(sent.is_empty() || sent == &[1, 0, 0, 0, 1], "only COM_QUIT: {sent:?}");
    }

    /// Through the real tunnel (the test SSH server), as the app opens it from the connection's
    /// settings: TLS with db.example.test on the connection of the login, and the same on a second
    /// connection to the same local port (KILL QUERY's way).
    #[test]
    fn through_the_tunnel_every_connection_is_verified() {
        use crate::model::{ConnectionConfig, DriverKind};
        let (ssh_port, _logins, _stop) = super::super::ssh::tests::start_server(super::super::ssh::tests::HOST_A, false);
        let (db_port, seen) = fake_server(Server { login: Login::Sha2Full, ..server(true, Login::Native) });
        let ca = std::env::temp_dir().join(format!("dbnova-mysql-tunnel-ca-{}.pem", std::process::id()));
        std::fs::write(&ca, include_str!("../../tests/data/test-ca.pem")).unwrap();
        let cfg = |host: &str, ssl: &str| {
            let mut c = ConnectionConfig { kind: DriverKind::MySql, host: host.into(), port: db_port, ssl_mode: ssl.into(), ca_file: ca.to_string_lossy().into(), connect_timeout_ms: 5000, ..Default::default() };
            c.ssh = super::super::ssh::tests::tunnel_cfg(ssh_port);
            c
        };
        let open = |c: &ConnectionConfig| {
            let t = super::super::ssh::open_for(c, false).map_err(|e| e.text).unwrap();
            let via = t.local_addr();
            (t, via)
        };
        let (t, via) = open(&cfg("db.example.test", "require"));
        for what in ["accesso", "KILL QUERY"] {
            let mut c = driver(via.port(), false).unwrap_or_else(|e| panic!("{what}: {e}"));
            if what == "KILL QUERY" {
                use ::mysql::prelude::Queryable;
                c.query_drop("KILL QUERY 7").unwrap();
            } else {
                c.ping().unwrap();
            }
            drop(c);
            let s = seen.recv_timeout(T).unwrap();
            assert!(s.ssl_request && s.login_in_tls && s.error.is_none(), "{what}: {s:?}");
            assert_eq!(s.steps, vec!["password dentro TLS"], "{what}");
        }
        assert!(!t.went_plain());
        assert_eq!(t.take_error(), None);
        drop(t);
        // the tunnel to a name the certificate isn't for: refused, in the certificate window's words
        let (t, via) = open(&cfg("altro.example.test", "require"));
        let e = driver(via.port(), false).err().expect("refused");
        let s = seen.recv_timeout(T).unwrap();
        assert!(!s.login_in_tls, "{s:?}");
        let text = t.explain(e);
        assert!(super::super::tls::is_cert_error(&text), "{text}");
    }

    #[test]
    fn greetings_and_ssl_requests() {
        let g = greeting(&server(true, Login::Native));
        assert!(greeting_caps(&g).unwrap() as u32 & CLIENT_SSL != 0);
        assert!(greeting_caps(&greeting(&server(false, Login::Native))).unwrap() as u32 & CLIENT_SSL == 0);
        assert!(greeting_caps(&greeting(&Server { mariadb: true, ..server(true, Login::Native) })).unwrap() as u32 & CLIENT_SSL != 0);
        assert_eq!(greeting_caps(&[9, b'x', 0]), None, "protocol 9");
        assert_eq!(greeting_caps(&[10, b'x']), None, "cut short");
        let mut r = vec![0u8; 32];
        r[..4].copy_from_slice(&(0x0205 | CLIENT_SSL).to_le_bytes());
        assert!(is_ssl_request(&r));
        r[..4].copy_from_slice(&0x0205u32.to_le_bytes());
        assert!(!is_ssl_request(&r), "no CLIENT_SSL");
        let mut login = vec![0u8; 60];
        login[..4].copy_from_slice(&(0x0205 | CLIENT_SSL).to_le_bytes());
        assert!(!is_ssl_request(&login), "a whole login answer");
    }
}
