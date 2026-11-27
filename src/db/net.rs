//! Network helpers shared by the drivers.
//!
//! "localhost": Windows resolves it to ::1 first, and a database in Docker inside WSL2 often
//! listens only on IPv4, so the connection hangs until it times out. Both addresses are tried
//! at the same time and the first that answers is used (the connection keeps "localhost" as its
//! name, also for TLS where the driver allows it).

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
                let note = if failed.is_empty() { format!("{other} più lento") } else { format!("{other} non risponde") };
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
    let why = failed.first().map(|f| f.1.clone()).unwrap_or_else(|| "tempo scaduto".into());
    Err(format!("Nessuna risposta su localhost:{port} (provati 127.0.0.1 e ::1): {why}"))
}

/// The address to open for `host:port`: for "localhost" the one that answers first, otherwise
/// the first the system gives.
pub fn connect_addr(host: &str, port: u16, timeout: Duration) -> Result<SocketAddr, String> {
    if is_localhost(host) {
        return race_localhost(port, timeout.min(LOCALHOST_TIMEOUT)).map(|ip| SocketAddr::new(ip, port));
    }
    (host.trim_matches(['[', ']']), port)
        .to_socket_addrs()
        .map_err(|e| format!("Indirizzo non valido {host}:{port}: {e}"))?
        .next()
        .ok_or_else(|| format!("Indirizzo non trovato: {host}"))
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
