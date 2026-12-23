//! Network helpers shared by the drivers.
//!
//! "localhost": Windows resolves it to ::1 first, and a database in Docker inside WSL2 often
//! listens only on IPv4, so the connection hangs until it times out. Both addresses are tried
//! at the same time and the first that answers is used (the connection keeps "localhost" as its
//! name, also for TLS where the driver allows it).

use super::own;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::mpsc::channel;
use std::time::Duration;

/// How long each of 127.0.0.1 and ::1 gets to answer.
pub const LOCALHOST_TIMEOUT: Duration = Duration::from_secs(2);

pub fn is_localhost(host: &str) -> bool {
    host.trim().trim_matches(['[', ']']).eq_ignore_ascii_case("localhost")
}

/// This computer, as written: "localhost", 127.x.x.x, ::1 (also as ::ffff:127.0.0.1). A name
/// that other computers' DNS points here doesn't count: only what is written is trusted.
pub fn is_loopback_host(host: &str) -> bool {
    let h = host.trim().trim_matches(['[', ']']);
    is_localhost(h) || h.parse::<IpAddr>().is_ok_and(|ip| ip.to_canonical().is_loopback())
}

/// A connection accepted on a local port (`peer`: where it comes from, `server`: the port it
/// reached) was opened by this process: Some(true) yes, Some(false) another program (or another
/// user's), None when the system can't tell.
/// - Windows: the system's TCP table with the owning process of each connection;
/// - macOS / Linux: one of this process's own sockets has `peer` as its local address.
pub fn peer_is_this_process(peer: SocketAddr, server: SocketAddr) -> Option<bool> {
    #[cfg(target_os = "windows")]
    return windows_owner(peer, server).map(|pid| pid == std::process::id());
    #[cfg(unix)]
    {
        let _ = server;
        return own_socket_at(peer);
    }
    #[allow(unreachable_code)]
    {
        let _ = (peer, server);
        None
    }
}

/// The process that owns the IPv4 connection from `peer` to `server`.
#[cfg(target_os = "windows")]
fn windows_owner(peer: SocketAddr, server: SocketAddr) -> Option<u32> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_CONNECTIONS};
    let (SocketAddr::V4(peer), SocketAddr::V4(server)) = (peer, server) else { return None };
    const AF_INET: u32 = 2;
    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
    let mut size: u32 = 0;
    let mut buf: Vec<u32> = Vec::new();
    // the table can grow between the two calls: a few tries
    for _ in 0..4 {
        let r = unsafe { GetExtendedTcpTable(buf.as_mut_ptr().cast(), &mut size, 0, AF_INET, TCP_TABLE_OWNER_PID_CONNECTIONS, 0) };
        if r == 0 && !buf.is_empty() {
            let n = buf[0] as usize;
            let rows = unsafe { std::slice::from_raw_parts(buf.as_ptr().add(1).cast::<MIB_TCPROW_OWNER_PID>(), n) };
            // addresses and ports are in network order
            let port = |p: u32| u16::from_be((p & 0xffff) as u16);
            let ip = |a: u32| Ipv4Addr::from(a.to_ne_bytes());
            return rows
                .iter()
                .find(|r| ip(r.dwLocalAddr) == *peer.ip() && port(r.dwLocalPort) == peer.port() && port(r.dwRemotePort) == server.port())
                .map(|r| r.dwOwningPid);
        }
        if r != ERROR_INSUFFICIENT_BUFFER && r != 0 {
            return None;
        }
        buf = vec![0u32; (size as usize).div_ceil(4) + 64];
        size = (buf.len() * 4) as u32;
    }
    None
}

/// One of this process's sockets has `addr` as its own address (the other end of a connection
/// accepted here). The open files are listed in /proc/self/fd (Linux) or /dev/fd (macOS).
#[cfg(unix)]
fn own_socket_at(addr: SocketAddr) -> Option<bool> {
    let SocketAddr::V4(addr) = addr else { return None };
    let dir = if cfg!(target_os = "linux") { "/proc/self/fd" } else { "/dev/fd" };
    let fds: Vec<i32> = std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok()).collect();
    if fds.is_empty() {
        return None;
    }
    for fd in fds {
        let mut ss: libc::sockaddr_storage = unsafe { std::mem::zeroed() };
        let mut len = std::mem::size_of::<libc::sockaddr_storage>() as libc::socklen_t;
        if unsafe { libc::getsockname(fd, (&mut ss as *mut libc::sockaddr_storage).cast(), &mut len) } != 0 {
            continue;
        }
        if ss.ss_family as i32 != libc::AF_INET {
            continue;
        }
        let sin = unsafe { &*(&ss as *const libc::sockaddr_storage).cast::<libc::sockaddr_in>() };
        let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
        if ip == *addr.ip() && u16::from_be(sin.sin_port) == addr.port() {
            return Some(true);
        }
    }
    Some(false)
}

/// Tries 127.0.0.1 and ::1 at once on `port`; the first that accepts wins. The test connections
/// are closed at once. Writes in the log which one was used.
pub fn race_localhost(port: u16, timeout: Duration) -> Result<IpAddr, String> {
    let (tx, rx) = channel();
    for ip in [IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)] {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let r = TcpStream::connect_timeout(&SocketAddr::new(ip, port), timeout).map(|_| ());
            let _ = tx.send((ip, r));
        });
    }
    drop(tx);
    let mut failed: Vec<(IpAddr, String)> = Vec::new();
    // each attempt gives up by itself after `timeout`; a little margin for the threads
    while let Ok((ip, r)) = rx.recv_timeout(timeout + Duration::from_millis(500)) {
        match r {
            Ok(()) => {
                let other = if ip.is_ipv4() { "::1" } else { "127.0.0.1" };
                let note = if failed.is_empty() { format!("{other} più lento") } else { format!("{other} non risponde") }; // i18n:ok (log)
                crate::applog::write(&format!("localhost:{port} risolto in {ip} ({note})"));
                return Ok(ip);
            }
            Err(e) => failed.push((ip, e.to_string())),
        }
        if failed.len() == 2 {
            break;
        }
    }
    crate::applog::write(&format!("localhost:{port}: né 127.0.0.1 né ::1 rispondono"));
    let why = failed.first().map(|f| f.1.clone()).unwrap_or_else(|| crate::i18n::tr(own::TIMED_OUT).into());
    Err(own::fill(own::NO_LOCALHOST, &[("porta", &port), ("motivo", &why)]))
}

/// The address to open for `host:port`: for "localhost" the one that answers first, otherwise
/// the first the system gives.
pub fn connect_addr(host: &str, port: u16, timeout: Duration) -> Result<SocketAddr, String> {
    if is_localhost(host) {
        return race_localhost(port, timeout.min(LOCALHOST_TIMEOUT)).map(|ip| SocketAddr::new(ip, port));
    }
    (host.trim_matches(['[', ']']), port)
        .to_socket_addrs()
        .map_err(|e| tf!("Indirizzo non valido {host}:{porta}: {errore}", host = host, porta = port, errore = e))?
        .next()
        .ok_or_else(|| own::fill(own::NOT_FOUND, &[("host", &host)]))
}

/// For "localhost": the address that answers (None for other hosts, left to the driver).
pub fn local_ip(host: &str, port: u16) -> Result<Option<IpAddr>, String> {
    if !is_localhost(host) {
        return Ok(None);
    }
    race_localhost(port, LOCALHOST_TIMEOUT).map(Some)
}

/// An address as it goes in a URL ("127.0.0.1", "[::1]").
pub fn url_host(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v) => v.to_string(),
        IpAddr::V6(v) => format!("[{v}]"),
    }
}

/// `mongodb://` addresses: every "localhost" host becomes the address that answers.
/// `mongodb+srv://` (a DNS name by definition) and other hosts are left alone.
pub fn localize_mongo_uri(uri: &str, resolve: impl Fn(u16) -> Result<IpAddr, String>) -> Result<String, String> {
    let t = uri.trim();
    let Some(rest) = t.strip_prefix("mongodb://") else { return Ok(t.to_string()) };
    let host_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(host_end);
    let (userinfo, hosts) = match authority.rsplit_once('@') {
        Some((u, h)) => (Some(u), h),
        None => (None, authority),
    };
    let mut out = Vec::new();
    for h in hosts.split(',') {
        let (name, port) = match h.rsplit_once(':') {
            Some((n, p)) if !n.ends_with(']') || h.starts_with('[') => (n, p.parse::<u16>().unwrap_or(27017)),
            _ => (h, 27017),
        };
        if is_localhost(name) {
            out.push(format!("{}:{port}", url_host(resolve(port)?)));
        } else {
            out.push(h.to_string());
        }
    }
    let auth = userinfo.map(|u| format!("{u}@")).unwrap_or_default();
    Ok(format!("mongodb://{auth}{}{tail}", out.join(",")))
}

/// `mongodb://` address through the SSH tunnel: the one server becomes `via`, with
/// directConnection=true. TLS settings are taken out: the tunnel does TLS with the real name.
pub fn tunnel_mongo_uri(uri: &str, via: SocketAddr) -> String {
    let t = uri.trim();
    let rest = t.strip_prefix("mongodb://").unwrap_or(t);
    let host_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(host_end);
    let auth = authority.rsplit_once('@').map(|(u, _)| format!("{u}@")).unwrap_or_default();
    let (path, query) = match tail.split_once('?') {
        Some((p, q)) => (p, q),
        None => (tail, ""),
    };
    const DROP: &[&str] = &[
        "tls",
        "ssl",
        "tlsallowinvalidcertificates",
        "tlsallowinvalidhostnames",
        "tlsinsecure",
        "tlscafile",
        "tlscertificatekeyfile",
        "tlscertificatekeyfilepassword",
        "tlsdisableocspendpointcheck",
        "tlsdisablecertificaterevocationcheck",
        "directconnection",
        "replicaset",
    ];
    let mut params: Vec<&str> = query.split('&').filter(|p| !p.is_empty() && !DROP.contains(&p.split('=').next().unwrap_or("").to_lowercase().as_str())).collect();
    params.push("directConnection=true");
    let path = if path.is_empty() { "/" } else { path };
    format!("mongodb://{auth}{}{path}?{}", url_host(via.ip()) + ":" + &via.port().to_string(), params.join("&"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A free port with listeners on IPv4 and/or IPv6 (None when this computer has no IPv6).
    fn listeners(v4: bool, v6: bool) -> Option<(u16, Vec<TcpListener>)> {
        for _ in 0..20 {
            let probe = TcpListener::bind("127.0.0.1:0").ok()?;
            let port = probe.local_addr().ok()?.port();
            drop(probe);
            let mut ls = Vec::new();
            if v4 {
                match TcpListener::bind(("127.0.0.1", port)) {
                    Ok(l) => ls.push(l),
                    Err(_) => continue,
                }
            }
            if v6 {
                match TcpListener::bind(("::1", port)) {
                    Ok(l) => ls.push(l),
                    Err(_) if !v4 => return None,
                    Err(_) => continue,
                }
            }
            return Some((port, ls));
        }
        None
    }

    #[test]
    fn localhost_uses_the_address_that_answers() {
        let t = Duration::from_millis(1500);
        let (port, _l) = listeners(true, false).unwrap();
        assert_eq!(race_localhost(port, t).unwrap(), IpAddr::V4(Ipv4Addr::LOCALHOST), "only IPv4");
        if let Some((port, _l)) = listeners(false, true) {
            assert_eq!(race_localhost(port, t).unwrap(), IpAddr::V6(Ipv6Addr::LOCALHOST), "only IPv6");
        }
        if let Some((port, _l)) = listeners(true, true) {
            assert!(race_localhost(port, t).is_ok(), "both");
        }
        let (port, l) = listeners(true, false).unwrap();
        drop(l);
        let start = std::time::Instant::now();
        assert!(race_localhost(port, t).is_err(), "none");
        assert!(start.elapsed() < Duration::from_secs(4), "gives up quickly");
        // other names are left to the system
        assert!(!is_localhost("127.0.0.1") && is_localhost("LocalHost") && is_localhost("[localhost]"));
    }

    #[test]
    fn mongodb_addresses_through_the_tunnel() {
        let via: SocketAddr = "127.0.0.1:50123".parse().unwrap();
        assert_eq!(
            tunnel_mongo_uri("mongodb://u:p%40@db.example:27018/shop?authSource=admin&tls=true&tlsCAFile=c.pem&replicaSet=rs0", via),
            "mongodb://u:p%40@127.0.0.1:50123/shop?authSource=admin&directConnection=true"
        );
        assert_eq!(tunnel_mongo_uri("mongodb://db.example", via), "mongodb://127.0.0.1:50123/?directConnection=true");
        assert_eq!(tunnel_mongo_uri("mongodb://db.example:1?directConnection=false&ssl=true", via), "mongodb://127.0.0.1:50123/?directConnection=true");
    }

    #[test]
    fn mongodb_addresses_change_only_localhost() {
        let r = |_p: u16| Ok(IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_eq!(localize_mongo_uri("mongodb://u:p@localhost:27018/db?x=1", r).unwrap(), "mongodb://u:p@127.0.0.1:27018/db?x=1");
        assert_eq!(localize_mongo_uri("mongodb://localhost", r).unwrap(), "mongodb://127.0.0.1:27017");
        assert_eq!(localize_mongo_uri("mongodb://a.example:1,localhost:2/?rs=x", r).unwrap(), "mongodb://a.example:1,127.0.0.1:2/?rs=x");
        assert_eq!(localize_mongo_uri("mongodb+srv://localhost/db", r).unwrap(), "mongodb+srv://localhost/db");
        assert_eq!(localize_mongo_uri("mongodb://db.example:27017", r).unwrap(), "mongodb://db.example:27017");
        let v6 = |_p: u16| Ok(IpAddr::V6(Ipv6Addr::LOCALHOST));
        assert_eq!(localize_mongo_uri("mongodb://localhost:5/", v6).unwrap(), "mongodb://[::1]:5/");
    }
}
