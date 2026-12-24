// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Changing an installed Sovrel's settings in one place: `sovrel setup --public-url ...`, or the
//! setting in `sovrel.env` and then `sovrel setup`. Everything setup makes from a setting (the
//! listeners, Caddy's site, the tunnel's route, the services) follows it.

use sovrel_setup::{Ask, HTTPS, Https, PUBLIC_URL, Question, envfile, trim_url, url_host};

use super::cmd::Res;
use super::flow::{Options, given_value};
use super::site::{KEY_HTTPS, KEY_PORT, Site, TUNNEL_METRICS};

/// What the options change on the installed Sovrel. Empty on a plain repair and a first install.
#[derive(Default, Clone)]
pub struct Change {
    /// The settings as they were.
    pub was: Option<Site>,
    /// One line per changed setting, for the plan.
    pub lines: Vec<String>,
    /// Settings that don't fit together, probably after an edit of `sovrel.env`.
    pub warnings: Vec<String>,
    /// What setup can't change, for the operator.
    pub by_hand: Vec<String>,
    /// A new EVE Secret Key.
    pub eve_secret: Option<String>,
}

/// An option given for this run. Never the environment: a repair in the shell of the first
/// install would otherwise take its old answers for changes.
fn option(o: &Options, key: &str) -> Option<String> {
    o.given
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn port_of(url: &str) -> Option<u16> {
    url::Url::parse(url).ok()?.port()
}

/// Whether this address can be reached the chosen way.
pub fn check_address(public_url: &str, https: Https) -> Res<()> {
    let url = url::Url::parse(public_url).map_err(|e| format!("PUBLIC_URL: {e}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("PUBLIC_URL must start with http:// or https://".into());
    }
    if matches!(https, Https::Caddy | Https::Tunnel) {
        if url.scheme() != "https" || url.port().is_some() || url.path() != "/" {
            return Err(format!(
                "with {}, PUBLIC_URL must be https://<host> with no port or path",
                https.as_str()
            ));
        }
        if matches!(url.host_str(), Some("localhost" | "127.0.0.1")) {
            return Err(format!(
                "with {}, PUBLIC_URL must be a real host name",
                https.as_str()
            ));
        }
    }
    Ok(())
}

/// The installed site with this run's options applied.
pub fn decide(o: &Options, was: Site, ask: &mut dyn Ask) -> Res<(Site, Change)> {
    let mut s = was.clone();
    let mut c = Change::default();
    if let Some(p) = o.port {
        s.port = p;
    }
    match option(o, PUBLIC_URL) {
        Some(u) => {
            s.public_url = trim_url(&u);
            // With "this host only", the port in the address is the one Sovrel listens on.
            if o.port.is_none()
                && s.public_url.starts_with("http://")
                && let Some(p) = port_of(&s.public_url)
            {
                s.port = p;
            }
        }
        None if o.port.is_some()
            && was.https == Https::None
            && port_of(&was.public_url) == Some(was.port) =>
        {
            let mut u = url::Url::parse(&was.public_url).map_err(|e| format!("PUBLIC_URL: {e}"))?;
            let _ = u.set_port(o.port);
            s.public_url = trim_url(u.as_str());
        }
        None => {}
    }
    s.host = url_host(&s.public_url);
    let secure = |u: &str| u.starts_with("https://");
    s.https = match option(o, HTTPS) {
        Some(h) => Https::parse(&h)?,
        // Plain http behind the operator's own proxy (a LAN name, say) is theirs to choose.
        None if !secure(&s.public_url) && was.https == Https::Proxy && !secure(&was.public_url) => {
            Https::Proxy
        }
        None if !secure(&s.public_url) => Https::None,
        // From trying it on this computer to a real address: how pilots reach it is a choice.
        None if was.https == Https::None && !secure(&was.public_url) => {
            Https::parse(&ask.ask(&Question {
                key: HTTPS,
                prompt: "HTTPS: tunnel (Cloudflare Tunnel), caddy (built-in Caddy), proxy (your own)",
                note: None,
                default: None,
                optional: false,
                secret: false,
            })?)?
        }
        None => was.https,
    };
    if let Some(id) = option(o, sovrel_setup::EVE_CLIENT_ID) {
        s.eve_client_id = id;
    }
    c.eve_secret = option(o, sovrel_setup::EVE_CLIENT_SECRET);
    if c.eve_secret.is_none() && s.eve_client_id != was.eve_client_id {
        // Another application has another key.
        c.eve_secret = Some(match given_value(&[], sovrel_setup::EVE_CLIENT_SECRET) {
            Some(v) => v,
            None => ask.ask(&Question {
                key: sovrel_setup::EVE_CLIENT_SECRET,
                prompt: "The new EVE application's Secret Key (not shown as you paste it)",
                note: None,
                default: None,
                optional: false,
                secret: true,
            })?,
        });
    }
    for (key, field) in [
        (sovrel_setup::SITE_OPERATOR, &mut s.site_operator),
        (sovrel_setup::SITE_CONTACT, &mut s.site_contact),
    ] {
        if let Some(v) = option(o, key) {
            *field = sovrel_setup::check_site_text(key, &v)?;
        }
    }
    check_address(&s.public_url, s.https)?;
    if s.https == Https::None && secure(&s.public_url) {
        c.warnings.push(format!(
            "{} is an https address, but HTTPS is set to none, so nothing here answers it; choose with --https",
            s.public_url
        ));
    }
    if s.https == Https::None && port_of(&s.public_url).is_some_and(|p| p != s.port) {
        c.warnings.push(format!(
            "{} names another port than the one Sovrel listens on, {}; change it with --port",
            s.public_url, s.port
        ));
    }

    let mut line = |what: &str, a: &str, b: &str| {
        if a != b {
            c.lines.push(format!("{what}: {a} → {b}"));
        }
    };
    line("address", &was.public_url, &s.public_url);
    line("HTTPS", was.https.as_str(), s.https.as_str());
    line("local port", &was.port.to_string(), &s.port.to_string());
    line("EVE Client ID", &was.eve_client_id, &s.eve_client_id);
    line("who runs the site", &was.site_operator, &s.site_operator);
    line("contact", &was.site_contact, &s.site_contact);
    if c.eve_secret.is_some() {
        c.lines.push("a new EVE Secret Key".into());
    }
    if s.public_url != was.public_url || s.eve_client_id != was.eve_client_id {
        c.by_hand.push(format!(
            "EVE application (developers.eveonline.com): the callback must be {}/sso/callback",
            s.public_url
        ));
    }
    if s.public_url != was.public_url {
        c.by_hand.push(format!(
            "Discord application, if you connected one: the redirect must be {}/discord/callback",
            s.public_url
        ));
        c.by_hand.push(
            "apps that sign in through Sovrel, if any: give them the new address as the issuer"
                .into(),
        );
    }
    if s.https == Https::Caddy && (s.host != was.host || was.https != Https::Caddy) {
        c.by_hand.push(format!(
            "DNS: {} must point at this server, with ports 80 and 443 open to it",
            s.host
        ));
    }
    if s.https == Https::Proxy
        && (s.public_url != was.public_url || was.https != Https::Proxy || s.port != was.port)
    {
        c.by_hand.push(format!(
            "your proxy: send {} to http://127.0.0.1:{}",
            s.public_url, s.port
        ));
    }
    // On Linux the tunnel ends in a socket, whatever the port is.
    if cfg!(windows) && s.https == Https::Tunnel && s.tunnel_from_token && s.port != was.port {
        c.by_hand.push(
            "Cloudflare dashboard: the tunnel's service has another port now (sovrel doctor shows the address it must have)"
                .into(),
        );
    }
    if s.host != was.host {
        if s.https == Https::Tunnel && was.https == Https::Tunnel && s.tunnel_from_token {
            c.by_hand.push(format!(
                "Cloudflare dashboard: route {} to the same place as {}",
                s.host, was.host
            ));
        }
        c.by_hand.push(
            "passkeys belong to the old address and stop working: each owner adds a new one, or an administrator runs sovrel mfa-reset for them"
                .into(),
        );
    }
    if !c.lines.is_empty() {
        c.was = Some(was);
    }
    Ok((s, c))
}

/// `sovrel.env` with everything that follows from the site's settings brought in line; the rest
/// of the file stays as it is. The second value is false when `LISTEN` isn't one setup writes:
/// somebody set it by hand, so it is kept.
pub fn follow(text: &str, site: &Site, listen: impl Fn(&Site) -> String) -> (String, bool) {
    let mut out = text.to_string();
    let mut set = |key: &str, value: &str| {
        if envfile::get(&out, key).unwrap_or_default() != value {
            out = envfile::set(&out, key, value);
        }
    };
    set(KEY_HTTPS, site.https.as_str());
    set(KEY_PORT, &site.port.to_string());
    set(PUBLIC_URL, &site.public_url);
    set(sovrel_setup::EVE_CLIENT_ID, &site.eve_client_id);
    set(sovrel_setup::SITE_OPERATOR, &site.site_operator);
    set(sovrel_setup::SITE_CONTACT, &site.site_contact);

    let now = envfile::get(text, "LISTEN").unwrap_or_default();
    let port = now
        .rsplit_once("127.0.0.1:")
        .and_then(|(_, r)| r.split('?').next())
        .and_then(|p| p.parse().ok());
    let ours = now.is_empty()
        || port.is_some_and(|port| {
            [Https::None, Https::Proxy, Https::Caddy, Https::Tunnel]
                .into_iter()
                .any(|https| {
                    listen(&Site {
                        https,
                        port,
                        ..site.clone()
                    }) == now
                })
        });
    if ours {
        set("LISTEN", &listen(site));
    }

    let metrics = format!("http://{TUNNEL_METRICS}");
    if site.https == Https::Tunnel {
        if envfile::get(&out, "TUNNEL_METRICS_URL").is_none() {
            out = envfile::set(&out, "TUNNEL_METRICS_URL", &metrics);
        }
    } else if envfile::get(&out, "TUNNEL_METRICS_URL").as_deref() == Some(&metrics) {
        out = envfile::remove(&out, "TUNNEL_METRICS_URL");
    }
    if site.https == Https::Tunnel && site.tunnel_from_token {
        if envfile::get(&out, "TUNNEL_CONNECTOR").as_deref() != Some("external") {
            out = envfile::set(&out, "TUNNEL_CONNECTOR", "external");
        }
    } else if envfile::get(&out, "TUNNEL_CONNECTOR").is_some() {
        out = envfile::remove(&out, "TUNNEL_CONNECTOR");
    }
    (out, ours)
}

#[cfg(test)]
mod tests {
    use super::super::winrender as w;
    use super::*;

    /// Answers in order, and refuses to be asked more.
    struct Script(Vec<&'static str>);
    impl Ask for Script {
        fn ask(&mut self, q: &Question) -> Result<String, String> {
            if self.0.is_empty() {
                return Err(format!("asked {}", q.key));
            }
            Ok(self.0.remove(0).into())
        }
    }

    fn site(url: &str, https: Https) -> Site {
        Site {
            public_url: url.into(),
            host: url_host(url),
            eve_client_id: "id".into(),
            https,
            port: 8080,
            pg_port: 0,
            pg_major: super::super::site::PG_MAJOR,
            tunnel_from_token: false,
            site_operator: String::new(),
            site_contact: String::new(),
        }
    }

    fn opts(given: &[(&str, &str)]) -> Options {
        Options {
            given: given
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            ..Options::default()
        }
    }

    const LOCAL: &str = "http://localhost:8080";
    const REAL: &str = "https://auth.example.com";

    #[test]
    fn no_option_changes_nothing() {
        for (u, h) in [
            (LOCAL, Https::None),
            (REAL, Https::Caddy),
            (REAL, Https::Tunnel),
        ] {
            let was = site(u, h);
            let (s, c) = decide(&opts(&[]), was.clone(), &mut Script(vec![])).unwrap();
            assert_eq!(s, was);
            assert!(c.lines.is_empty() && c.by_hand.is_empty() && c.was.is_none());
            let env = w::sovrel_env(&s);
            assert_eq!(follow(&env, &s, w::listen), (env, true));
        }
    }

    #[test]
    fn a_new_address_is_the_only_answer_needed() {
        let o = opts(&[(PUBLIC_URL, "https://new.example.com/")]);
        let (s, c) = decide(&o, site(REAL, Https::Caddy), &mut Script(vec![])).unwrap();
        assert_eq!(
            (s.public_url.as_str(), s.host.as_str(), s.https),
            ("https://new.example.com", "new.example.com", Https::Caddy)
        );
        assert_eq!(
            c.lines,
            [format!("address: {REAL} → https://new.example.com")]
        );
        assert!(c.by_hand[0].contains("https://new.example.com/sso/callback"));
        assert!(c.by_hand.iter().any(|l| l.contains("passkeys")));
        // Back to this computer: nothing stands in front any more.
        let o = opts(&[(PUBLIC_URL, "http://localhost:8099")]);
        let (s, _) = decide(&o, site(REAL, Https::Caddy), &mut Script(vec![])).unwrap();
        assert_eq!((s.https, s.port), (Https::None, 8099));
    }

    #[test]
    fn from_localhost_to_a_real_address_asks_how() {
        let o = opts(&[(PUBLIC_URL, REAL)]);
        let was = site(LOCAL, Https::None);
        let (s, _) = decide(&o, was.clone(), &mut Script(vec!["caddy"])).unwrap();
        assert_eq!(s.https, Https::Caddy);
        assert!(decide(&o, was.clone(), &mut Script(vec![])).is_err());
        let o = opts(&[(PUBLIC_URL, REAL), (HTTPS, "proxy")]);
        let (s, _) = decide(&o, was.clone(), &mut Script(vec![])).unwrap();
        assert_eq!(s.https, Https::Proxy);
        // An address that can't work that way is refused before anything changes.
        assert!(decide(&opts(&[(HTTPS, "caddy")]), was, &mut Script(vec![])).is_err());
    }

    #[test]
    fn a_repair_keeps_an_odd_but_working_install() {
        let was = site("http://sovrel.lan", Https::Proxy);
        let (s, c) = decide(&opts(&[]), was.clone(), &mut Script(vec![])).unwrap();
        assert_eq!(s, was);
        assert!(c.lines.is_empty() && c.warnings.is_empty());
        // The address edited in the file alone: said, never guessed.
        let was = site(REAL, Https::None);
        let (s, c) = decide(&opts(&[]), was.clone(), &mut Script(vec![])).unwrap();
        assert_eq!(s, was);
        assert!(c.warnings[0].contains("--https"));
        let was = site("http://localhost:9090", Https::None);
        let (_, c) = decide(&opts(&[]), was, &mut Script(vec![])).unwrap();
        assert!(c.warnings[0].contains("--port"));
    }

    #[test]
    fn a_new_port_moves_the_local_address() {
        let mut o = opts(&[]);
        o.port = Some(9090);
        let (s, _) = decide(&o, site(LOCAL, Https::None), &mut Script(vec![])).unwrap();
        assert_eq!(s.public_url, "http://localhost:9090");
        let (s, _) = decide(&o, site(REAL, Https::Caddy), &mut Script(vec![])).unwrap();
        assert_eq!((s.public_url.as_str(), s.port), (REAL, 9090));
    }

    #[test]
    fn a_new_eve_application_needs_its_key() {
        let o = opts(&[("EVE_CLIENT_ID", "other"), ("EVE_CLIENT_SECRET", "key")]);
        let (s, c) = decide(&o, site(REAL, Https::Caddy), &mut Script(vec![])).unwrap();
        assert_eq!(s.eve_client_id, "other");
        assert_eq!(c.eve_secret.as_deref(), Some("key"));
        assert!(!c.lines.iter().any(|l| l.contains("key\"")));
    }

    #[test]
    fn the_settings_file_follows() {
        let get = |t: &str, k: &str| envfile::get(t, k);
        let mut env = w::sovrel_env(&site(LOCAL, Https::None));
        env.push_str("# mine\nRUST_LOG=debug\n");
        for https in [Https::Caddy, Https::Tunnel, Https::Proxy, Https::None] {
            let s = site(if https == Https::None { LOCAL } else { REAL }, https);
            let (new, ours) = follow(&env, &s, w::listen);
            assert!(ours);
            assert_eq!(get(&new, "LISTEN"), Some(w::listen(&s)));
            assert_eq!(get(&new, "PUBLIC_URL").as_deref(), Some(&*s.public_url));
            assert_eq!(
                get(&new, "TUNNEL_METRICS_URL").is_some(),
                https == Https::Tunnel
            );
            assert!(new.contains("# mine\nRUST_LOG=debug\n"));
            env = new;
        }
        // Somebody's own listeners stay.
        let own = envfile::set(&env, "LISTEN", "0.0.0.0:8080?trust=none");
        let (new, ours) = follow(&own, &site(REAL, Https::Caddy), w::listen);
        assert!(!ours);
        assert_eq!(
            get(&new, "LISTEN").as_deref(),
            Some("0.0.0.0:8080?trust=none")
        );
        // A connector token from the dashboard is noted, and the note goes with the tunnel.
        let mut s = site(REAL, Https::Tunnel);
        s.tunnel_from_token = true;
        let (new, _) = follow(&env, &s, w::listen);
        assert_eq!(get(&new, "TUNNEL_CONNECTOR").as_deref(), Some("external"));
        let (new, _) = follow(&new, &site(REAL, Https::Caddy), w::listen);
        assert_eq!(get(&new, "TUNNEL_CONNECTOR"), None);
    }
}
