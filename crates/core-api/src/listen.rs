// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Where Sovrel listens, and whose forwarding headers each listener believes (bare-metal
//! slice 3, docs/design/bare-metal.md).
//!
//! `LISTEN` is a comma-separated list. Each entry is an address and an optional `?trust=`:
//!
//! - `127.0.0.1:8080` or `tcp:[::1]:8080`: a TCP port. Default trust `proxies`.
//! - `unix:/run/sovrel/caddy.sock`: a Unix socket (Linux). Default trust `none`; `mode=660` (octal)
//!   sets its permissions, 660 by default.
//!
//! Trust:
//!
//! - `proxies`: today's rules. Forwarding headers count only when the TCP peer is in
//!   `TRUSTED_PROXIES` (or a Cloudflare edge with `TRUST_CLOUDFLARE_IPS`), and `CF-Connecting-IP`
//!   only from Cloudflare, loopback or `CF_HEADER_PEERS`.
//! - `none`: no forwarding header counts; the client is the peer (or this machine, on a socket).
//! - `xff`: the client comes from `X-Forwarded-For` (and the scheme from `X-Forwarded-Proto`),
//!   for a reverse proxy such as Caddy. `CF-Connecting-IP` is ignored.
//! - `cf`: the client comes from `CF-Connecting-IP`, for the Cloudflare tunnel connector.
//!   `X-Forwarded-For` is ignored.
//!
//! On one host every local program connects from 127.0.0.1, so trusting a header by address
//! would let any of them choose its own client IP. A socket per edge, each readable only by
//! that edge's group, keeps them apart. `xff` and `cf` on TCP are allowed on loopback only
//! (Windows has no Unix-socket listener in Tokio), where any local program could still connect.
//!
//! Without `LISTEN`, Sovrel listens on `BIND_ADDR` with `proxies` trust, as before.

use axum::{Extension, Router};
use std::{fmt, io, net::SocketAddr, path::PathBuf, sync::Arc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trust {
    Proxies,
    None,
    ForwardedFor,
    Cloudflare,
}

impl Trust {
    fn parse(s: &str) -> Result<Self, String> {
        match s {
            "proxies" => Ok(Self::Proxies),
            "none" => Ok(Self::None),
            "xff" => Ok(Self::ForwardedFor),
            "cf" => Ok(Self::Cloudflare),
            other => Err(format!(
                "unknown trust={other}: use proxies, none, xff or cf"
            )),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Proxies => "proxies",
            Self::None => "none",
            Self::ForwardedFor => "xff",
            Self::Cloudflare => "cf",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Address {
    /// As given to `TcpListener::bind`, such as `127.0.0.1:8080` or `localhost:8080`.
    Tcp(String),
    Unix {
        path: PathBuf,
        mode: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listen {
    pub address: Address,
    pub trust: Trust,
}

impl fmt::Display for Listen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.address {
            Address::Tcp(a) => write!(f, "{a}")?,
            Address::Unix { path, mode } => write!(f, "unix:{} (mode {mode:o})", path.display())?,
        }
        write!(f, ", trust={}", self.trust.name())
    }
}

impl Listen {
    /// The listener for `BIND_ADDR` when `LISTEN` is not set.
    pub fn legacy(bind_addr: &str) -> Self {
        Self {
            address: Address::Tcp(bind_addr.to_string()),
            trust: Trust::Proxies,
        }
    }

    pub fn is_unix(&self) -> bool {
        matches!(self.address, Address::Unix { .. })
    }

    /// Where the Cloudflare connector should send traffic for this listener.
    pub fn tunnel_origin(&self) -> String {
        match &self.address {
            Address::Tcp(a) => crate::tunnel::origin_for(a),
            Address::Unix { path, .. } => format!("unix:{}", path.display()),
        }
    }
}

fn is_loopback_tcp(addr: &str) -> bool {
    match addr.parse::<SocketAddr>() {
        Ok(a) => a.ip().is_loopback(),
        Err(_) => addr
            .rsplit_once(':')
            .is_some_and(|(host, _)| host.eq_ignore_ascii_case("localhost")),
    }
}

/// One `LISTEN` entry.
pub fn parse(entry: &str) -> Result<Listen, String> {
    let entry = entry.trim();
    let (address, query) = entry.split_once('?').unwrap_or((entry, ""));
    let mut trust = None;
    let mut mode = None;
    for option in query.split('&').filter(|o| !o.is_empty()) {
        let (key, value) = option
            .split_once('=')
            .ok_or_else(|| format!("{entry}: expected key=value, got {option}"))?;
        match key {
            "trust" => trust = Some(Trust::parse(value).map_err(|e| format!("{entry}: {e}"))?),
            "mode" => {
                let m = u32::from_str_radix(value, 8)
                    .ok()
                    .filter(|m| *m <= 0o777)
                    .ok_or_else(|| format!("{entry}: mode must be octal permissions, like 660"))?;
                mode = Some(m);
            }
            other => return Err(format!("{entry}: unknown option {other} (trust, mode)")),
        }
    }
    if let Some(path) = address.strip_prefix("unix:") {
        if !cfg!(unix) {
            return Err(format!(
                "{entry}: Unix sockets need Linux; on Windows use one loopback port per edge"
            ));
        }
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return Err(format!("{entry}: the socket path must be absolute"));
        }
        let trust = trust.unwrap_or(Trust::None);
        if trust == Trust::Proxies {
            return Err(format!(
                "{entry}: trust=proxies needs a TCP peer address; a socket uses none, xff or cf"
            ));
        }
        return Ok(Listen {
            address: Address::Unix {
                path,
                mode: mode.unwrap_or(0o660),
            },
            trust,
        });
    }
    if mode.is_some() {
        return Err(format!("{entry}: mode is for Unix sockets only"));
    }
    let address = address.strip_prefix("tcp:").unwrap_or(address);
    if address
        .rsplit_once(':')
        .is_none_or(|(h, p)| h.is_empty() || p.parse::<u16>().is_err())
    {
        return Err(format!("{entry}: expected host:port or unix:/path"));
    }
    let trust = trust.unwrap_or(Trust::Proxies);
    if matches!(trust, Trust::ForwardedFor | Trust::Cloudflare) && !is_loopback_tcp(address) {
        return Err(format!(
            "{entry}: trust={} on TCP needs a loopback address, or anyone who reaches the port \
             picks their own client IP. For a proxy on another host, use trust=proxies and \
             TRUSTED_PROXIES",
            trust.name()
        ));
    }
    Ok(Listen {
        address: Address::Tcp(address.to_string()),
        trust,
    })
}

/// The whole `LISTEN` value: at least one entry, no address twice.
pub fn parse_list(value: &str) -> Result<Vec<Listen>, String> {
    let list = value
        .split(',')
        .filter(|e| !e.trim().is_empty())
        .map(parse)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("LISTEN: {e}"))?;
    if list.is_empty() {
        return Err("LISTEN is set but names no listener".into());
    }
    for (i, l) in list.iter().enumerate() {
        if list[..i].iter().any(|o| o.address == l.address) {
            return Err(format!("LISTEN names {} twice", l));
        }
    }
    Ok(list)
}

pub struct Bound {
    pub listen: Arc<Listen>,
    socket: Socket,
}

enum Socket {
    Tcp(tokio::net::TcpListener),
    #[cfg(unix)]
    Unix(tokio::net::UnixListener),
}

impl Bound {
    /// The TCP port, for a TCP listener.
    pub fn tcp_port(&self) -> Option<u16> {
        match &self.socket {
            Socket::Tcp(l) => l.local_addr().ok().map(|a| a.port()),
            #[cfg(unix)]
            Socket::Unix(_) => None,
        }
    }
}

pub async fn bind(listen: &Listen) -> io::Result<Bound> {
    let socket = match &listen.address {
        Address::Tcp(a) => Socket::Tcp(tokio::net::TcpListener::bind(a).await?),
        #[cfg(unix)]
        Address::Unix { path, mode } => Socket::Unix(bind_unix(path, *mode)?),
        #[cfg(not(unix))]
        Address::Unix { .. } => {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Unix sockets need Linux",
            ));
        }
    };
    Ok(Bound {
        listen: Arc::new(listen.clone()),
        socket,
    })
}

/// Binds a socket, replacing one left by an earlier run. Anything else at the path is an error.
#[cfg(unix)]
fn bind_unix(path: &std::path::Path, mode: u32) -> io::Result<tokio::net::UnixListener> {
    use std::os::unix::fs::{FileTypeExt, PermissionsExt};
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_socket() => std::fs::remove_file(path)?,
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{} exists and is not a socket", path.display()),
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let listener = tokio::net::UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    Ok(listener)
}

/// Serves `app` on every listener, each request tagged with its listener. Returns when one
/// listener stops, which only happens on an error, or once `shutdown` completes: then no new
/// connections are taken, and open ones get up to ten seconds to finish (the Windows service
/// manager's stop; elsewhere `shutdown` never completes).
pub async fn serve(
    bound: Vec<Bound>,
    app: Router,
    shutdown: impl std::future::Future<Output = ()>,
) -> io::Result<()> {
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let mut tasks = tokio::task::JoinSet::new();
    for Bound { listen, socket } in bound {
        let app = app
            .clone()
            .layer(Extension(Arc::clone(&listen)))
            .layer(axum::middleware::from_fn(crate::drain::unread_bodies));
        let mut stopped = stopped.clone();
        let signal = async move {
            let _ = stopped.wait_for(|s| *s).await;
        };
        match socket {
            Socket::Tcp(l) => {
                tasks.spawn(async move {
                    axum::serve(l, app.into_make_service_with_connect_info::<SocketAddr>())
                        .with_graceful_shutdown(signal)
                        .await
                });
            }
            #[cfg(unix)]
            Socket::Unix(l) => {
                tasks.spawn(async move {
                    axum::serve(l, app.into_make_service())
                        .with_graceful_shutdown(signal)
                        .await
                });
            }
        }
    }
    tokio::select! {
        first = tasks.join_next() => return match first {
            Some(Ok(result)) => result,
            Some(Err(e)) => Err(io::Error::other(e)),
            None => Ok(()),
        },
        () = shutdown => {}
    }
    let _ = stop.send(true);
    let _ = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while tasks.join_next().await.is_some() {}
    })
    .await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tcp(a: &str, trust: Trust) -> Listen {
        Listen {
            address: Address::Tcp(a.into()),
            trust,
        }
    }

    #[test]
    fn tcp_entries() {
        assert_eq!(
            parse("127.0.0.1:8080").unwrap(),
            tcp("127.0.0.1:8080", Trust::Proxies)
        );
        assert_eq!(
            parse(" tcp:[::1]:8081?trust=cf ").unwrap(),
            tcp("[::1]:8081", Trust::Cloudflare)
        );
        assert_eq!(
            parse("localhost:8082?trust=xff").unwrap(),
            tcp("localhost:8082", Trust::ForwardedFor)
        );
        assert_eq!(
            parse("0.0.0.0:8080?trust=none").unwrap(),
            tcp("0.0.0.0:8080", Trust::None)
        );
    }

    #[test]
    fn header_trust_on_tcp_needs_loopback() {
        for bad in [
            "0.0.0.0:8080?trust=xff",
            "10.0.0.5:8080?trust=cf",
            "[::]:8080?trust=cf",
        ] {
            assert!(parse(bad).unwrap_err().contains("loopback"), "{bad}");
        }
    }

    #[test]
    fn bad_entries() {
        for bad in [
            "8080",
            ":8080",
            "127.0.0.1:http",
            "127.0.0.1:8080?trust=all",
            "127.0.0.1:8080?trust",
            "127.0.0.1:8080?mode=600",
            "127.0.0.1:8080?port=1",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(parse_list(" , ").is_err());
        assert!(
            parse_list("127.0.0.1:8080,127.0.0.1:8080?trust=none")
                .unwrap_err()
                .contains("twice")
        );
    }

    #[cfg(unix)]
    #[test]
    fn unix_entries() {
        let l = parse("unix:/run/sovrel/caddy.sock?trust=xff").unwrap();
        assert_eq!(
            l.address,
            Address::Unix {
                path: "/run/sovrel/caddy.sock".into(),
                mode: 0o660
            }
        );
        assert_eq!(l.trust, Trust::ForwardedFor);
        assert_eq!(l.tunnel_origin(), "unix:/run/sovrel/caddy.sock");
        assert_eq!(parse("unix:/s.sock?mode=600").unwrap().trust, Trust::None);
        assert!(parse("unix:relative.sock").is_err());
        assert!(parse("unix:/s.sock?trust=proxies").is_err());
        assert!(parse("unix:/s.sock?mode=999").is_err());
    }

    #[cfg(not(unix))]
    #[test]
    fn no_unix_sockets_here() {
        assert!(
            parse("unix:/run/sovrel/caddy.sock")
                .unwrap_err()
                .contains("Windows")
        );
    }

    #[test]
    fn display_names_trust() {
        assert_eq!(
            tcp("127.0.0.1:8080", Trust::Cloudflare).to_string(),
            "127.0.0.1:8080, trust=cf"
        );
    }

    /// Real listeners and real requests: each listener believes only its own header.
    mod served {
        use super::*;
        use crate::client_ip::{Edge, ProxyTrust};
        use axum::{http::HeaderMap, routing::get};
        use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

        async fn who(
            edge: Edge,
            Extension(trust): Extension<Arc<ProxyTrust>>,
            headers: HeaderMap,
        ) -> String {
            let ip = edge
                .client_ip(&trust, &headers)
                .map_or("none".into(), |i| i.to_string());
            let proto = edge.forwarded_proto(&trust, &headers).unwrap_or("-");
            format!("{ip} {proto}")
        }

        async fn ask(
            mut io: impl AsyncRead + AsyncWrite + Unpin,
            headers: &[(&str, &str)],
        ) -> String {
            let mut req = String::from("GET / HTTP/1.0\r\nHost: sovrel\r\n");
            for (k, v) in headers {
                req.push_str(&format!("{k}: {v}\r\n"));
            }
            req.push_str("\r\n");
            io.write_all(req.as_bytes()).await.unwrap();
            let mut out = String::new();
            io.read_to_string(&mut out).await.unwrap();
            out.split("\r\n\r\n").nth(1).unwrap_or_default().to_string()
        }

        const BOTH: &[(&str, &str)] = &[
            ("X-Forwarded-For", "203.0.113.1"),
            ("CF-Connecting-IP", "198.51.100.2"),
            ("X-Forwarded-Proto", "https"),
        ];

        fn app() -> Router {
            // Loopback is a trusted proxy (the default), Cloudflare ranges are not.
            let trust = Arc::new(ProxyTrust::new(&["127.0.0.1/32".into()], false, &[]).unwrap());
            Router::new().route("/", get(who)).layer(Extension(trust))
        }

        /// The Windows service's stop: serving ends, and the port is let go.
        #[tokio::test]
        async fn shutdown_stops_serving() {
            let b = bind(&parse("127.0.0.1:0").unwrap()).await.unwrap();
            let port = b.tcp_port().unwrap();
            let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
            let served = tokio::spawn(serve(vec![b], app(), async {
                let _ = stopped.await;
            }));
            let conn = tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .unwrap();
            assert_eq!(ask(conn, &[]).await, "127.0.0.1 -");
            stop.send(()).unwrap();
            let done = tokio::time::timeout(std::time::Duration::from_secs(5), served).await;
            assert!(
                matches!(done, Ok(Ok(Ok(())))),
                "serve didn't stop: {done:?}"
            );
            assert!(
                tokio::net::TcpStream::connect(("127.0.0.1", port))
                    .await
                    .is_err()
            );
        }

        #[tokio::test]
        async fn tcp_listeners() {
            let mut bound = Vec::new();
            let mut ports = Vec::new();
            for trust in ["proxies", "none", "xff", "cf"] {
                let b = bind(&parse(&format!("127.0.0.1:0?trust={trust}")).unwrap())
                    .await
                    .unwrap();
                ports.push((trust, b.tcp_port().unwrap()));
                bound.push(b);
            }
            tokio::spawn(serve(bound, app(), std::future::pending()));
            let connect = |port| tokio::net::TcpStream::connect(("127.0.0.1", port));
            for (trust, port) in &ports {
                let got = ask(connect(*port).await.unwrap(), BOTH).await;
                let want = match *trust {
                    // A trusted proxy's X-Forwarded-For; CF-Connecting-IP needs Cloudflare trust.
                    "proxies" | "xff" => "203.0.113.1 https",
                    "none" => "127.0.0.1 -",
                    _ => "198.51.100.2 https",
                };
                assert_eq!(got, want, "trust={trust}");
            }
            // The header the listener trusts is missing: the other one doesn't stand in for it.
            let (_, xff) = ports[2];
            let (_, cf) = ports[3];
            let only_cf = [("CF-Connecting-IP", "198.51.100.2")];
            let only_xff = [("X-Forwarded-For", "203.0.113.1")];
            assert_eq!(
                ask(connect(xff).await.unwrap(), &only_cf).await,
                "127.0.0.1 -"
            );
            assert_eq!(
                ask(connect(cf).await.unwrap(), &only_xff).await,
                "127.0.0.1 -"
            );
        }

        #[cfg(unix)]
        #[tokio::test]
        async fn unix_sockets() {
            use std::os::unix::fs::PermissionsExt;
            let dir = std::env::temp_dir().join(format!("sovrel-listen-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = |name: &str| dir.join(name).display().to_string();
            // A stale socket from an earlier run is replaced; a regular file is not.
            std::os::unix::net::UnixListener::bind(path("xff.sock")).unwrap();
            std::fs::write(path("file.sock"), "").unwrap();
            assert!(
                bind(&parse(&format!("unix:{}", path("file.sock"))).unwrap())
                    .await
                    .is_err()
            );

            let mut bound = Vec::new();
            for (name, query) in [
                ("xff.sock", "trust=xff"),
                ("cf.sock", "trust=cf&mode=600"),
                ("none.sock", ""),
            ] {
                bound.push(
                    bind(&parse(&format!("unix:{}?{query}", path(name))).unwrap())
                        .await
                        .unwrap(),
                );
            }
            let mode =
                |name: &str| std::fs::metadata(path(name)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode("xff.sock"), 0o660);
            assert_eq!(mode("cf.sock"), 0o600);
            tokio::spawn(serve(bound, app(), std::future::pending()));
            let connect = |name: &str| tokio::net::UnixStream::connect(path(name));
            assert_eq!(
                ask(connect("xff.sock").await.unwrap(), BOTH).await,
                "203.0.113.1 https"
            );
            assert_eq!(
                ask(connect("cf.sock").await.unwrap(), BOTH).await,
                "198.51.100.2 https"
            );
            // No header counts; the client is a program on this machine.
            assert_eq!(
                ask(connect("none.sock").await.unwrap(), BOTH).await,
                "127.0.0.1 -"
            );
            // A spoofed hop further left in X-Forwarded-For isn't believed.
            let spoofed = [("X-Forwarded-For", "6.6.6.6, 203.0.113.1")];
            assert_eq!(
                ask(connect("xff.sock").await.unwrap(), &spoofed).await,
                "203.0.113.1 -"
            );
            let only_xff = [("X-Forwarded-For", "203.0.113.1")];
            assert_eq!(
                ask(connect("cf.sock").await.unwrap(), &only_xff).await,
                "127.0.0.1 -"
            );
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}
