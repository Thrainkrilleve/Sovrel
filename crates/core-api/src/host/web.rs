// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `sovrel setup --web`: the same questions and the same plan, on a page in the browser.
//!
//! It listens on 127.0.0.1 only; from another computer, `ssh -L 9000:127.0.0.1:9000 <host>`.
//! The link setup prints carries a one-time token that becomes a cookie, so another local user
//! can't drive the page. Requests must name 127.0.0.1 or localhost as their host (no DNS
//! rebinding), and every POST carries a custom header and, when the browser sends one, a
//! matching Origin, so no other site can post to it.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sovrel_setup::{Ask, Question};

use super::flow::{self, Options, Out, Outcome};
use super::platform;

const COOKIE: &str = "sovrel_setup";
const POST_HEADER: &str = "x-sovrel-setup";

#[derive(Clone, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
enum Status {
    Idle,
    Running,
    Done { outcome: Outcome },
    Failed { error: String },
}

struct Web {
    token: String,
    port: u16,
    opts: Options,
    log: Arc<Mutex<Vec<String>>>,
    status: Mutex<Status>,
}

type Shared = Arc<Web>;

/// Answers from the page. Empty fields are left out, so the environment and the defaults apply.
#[derive(Deserialize, Default)]
struct Form {
    #[serde(default)]
    eve_client_id: String,
    #[serde(default)]
    eve_client_secret: String,
    #[serde(default)]
    public_url: String,
    #[serde(default)]
    https: String,
    #[serde(default)]
    tunnel_token: String,
    #[serde(default)]
    cloudflare_api_token: String,
    #[serde(default)]
    port: String,
    #[serde(default)]
    replace_dns: bool,
    #[serde(default)]
    site_operator: String,
    #[serde(default)]
    site_contact: String,
}

impl Form {
    fn options(&self, base: &Options) -> Result<Options, String> {
        let mut o = base.clone();
        o.replace_dns |= self.replace_dns;
        if !self.port.trim().is_empty() {
            o.port = Some(
                self.port
                    .trim()
                    .parse()
                    .ok()
                    .filter(|p| *p > 0)
                    .ok_or("the port must be a number from 1 to 65535")?,
            );
        }
        for (key, v) in [
            (sovrel_setup::EVE_CLIENT_ID, &self.eve_client_id),
            (sovrel_setup::EVE_CLIENT_SECRET, &self.eve_client_secret),
            (sovrel_setup::PUBLIC_URL, &self.public_url),
            (sovrel_setup::HTTPS, &self.https),
            (sovrel_setup::CLOUDFLARE_TUNNEL_TOKEN, &self.tunnel_token),
            ("CLOUDFLARE_API_TOKEN", &self.cloudflare_api_token),
            (sovrel_setup::SITE_OPERATOR, &self.site_operator),
            (sovrel_setup::SITE_CONTACT, &self.site_contact),
        ] {
            if !v.trim().is_empty() {
                o.given.push((key.to_string(), v.trim().to_string()));
            }
        }
        Ok(o)
    }
}

/// The page asks everything up front: a question still open here is a field left empty.
struct FromForm;

impl Ask for FromForm {
    fn ask(&mut self, q: &Question) -> Result<String, String> {
        if let Some(d) = &q.default {
            return Ok(d.clone());
        }
        if q.optional {
            return Ok(String::new());
        }
        Err(format!("{} is needed", q.prompt))
    }
}

#[derive(Serialize)]
struct Plan {
    first: bool,
    plan: Vec<String>,
    warnings: Vec<String>,
    errors: Vec<String>,
}

fn plan_for(o: &Options) -> Result<(flow::Decided, Plan), String> {
    let quiet = Out {
        lines: Some(Arc::new(Mutex::new(Vec::new()))),
    };
    let mut d = flow::decide(o, &mut FromForm, &quiet)?;
    let c = flow::check(&d, false);
    d.codename = c.codename.clone();
    flow::print_plan(&d, &quiet);
    let lines = quiet.lines.expect("set above");
    let plan = lines.lock().expect("plan lock").clone();
    Ok((
        d,
        Plan {
            first: !platform::installed(),
            plan,
            warnings: c.warnings,
            errors: c.errors,
        },
    ))
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/// The request names this server (no DNS rebinding) and carries the cookie; a POST also the
/// custom header and, if any, a same-origin Origin.
fn guard(w: &Web, h: &HeaderMap, post: bool) -> Result<(), StatusCode> {
    let host = h
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let ours = [
        format!("127.0.0.1:{}", w.port),
        format!("localhost:{}", w.port),
    ];
    if !ours.iter().any(|o| o == host) {
        return Err(StatusCode::MISDIRECTED_REQUEST);
    }
    let cookie_ok = h
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|c| c.trim().split_once('='))
        .any(|(k, v)| k == COOKIE && same(v, &w.token));
    if !cookie_ok {
        return Err(StatusCode::FORBIDDEN);
    }
    if post {
        if h.get(POST_HEADER).is_none() {
            return Err(StatusCode::FORBIDDEN);
        }
        if let Some(origin) = h.get(header::ORIGIN).and_then(|v| v.to_str().ok())
            && origin != format!("http://{host}")
        {
            return Err(StatusCode::FORBIDDEN);
        }
    }
    Ok(())
}

#[derive(Deserialize)]
struct TokenQuery {
    token: Option<String>,
}

async fn page(State(w): State<Shared>, Query(q): Query<TokenQuery>, h: HeaderMap) -> Response {
    if let Some(t) = q.token {
        if !same(&t, &w.token) {
            return (
                StatusCode::FORBIDDEN,
                "This link isn't valid; use the one sovrel setup printed.",
            )
                .into_response();
        }
        let cookie = format!("{COOKIE}={}; HttpOnly; SameSite=Strict; Path=/", w.token);
        return ([(header::SET_COOKIE, cookie)], Redirect::to("/")).into_response();
    }
    if let Err(s) = guard(&w, &h, false) {
        return (s, "Open the link sovrel setup printed in the terminal.").into_response();
    }
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'",
            ),
        ],
        Html(PAGE),
    )
        .into_response()
}

#[derive(Serialize)]
struct StateView {
    first: bool,
    /// The settings now, for the fields that change them. Nothing secret.
    now: Option<Now>,
    status: Status,
    log: Vec<String>,
}

#[derive(Serialize)]
struct Now {
    eve_client_id: String,
    public_url: String,
    https: &'static str,
    port: u16,
    site_operator: String,
    site_contact: String,
}

impl Now {
    fn read() -> Option<Now> {
        if !platform::installed() {
            return None;
        }
        let s = platform::installed_site().ok()?;
        Some(Now {
            eve_client_id: s.eve_client_id,
            public_url: s.public_url,
            https: s.https.as_str(),
            port: s.port,
            site_operator: s.site_operator,
            site_contact: s.site_contact,
        })
    }
}

async fn state(State(w): State<Shared>, h: HeaderMap) -> Response {
    if let Err(s) = guard(&w, &h, false) {
        return s.into_response();
    }
    Json(StateView {
        first: !platform::installed(),
        now: Now::read(),
        status: w.status.lock().expect("status lock").clone(),
        log: w.log.lock().expect("log lock").clone(),
    })
    .into_response()
}

async fn plan(State(w): State<Shared>, h: HeaderMap, Json(f): Json<Form>) -> Response {
    if let Err(s) = guard(&w, &h, true) {
        return s.into_response();
    }
    let result = f
        .options(&w.opts)
        .and_then(|o| tokio::task::block_in_place(|| plan_for(&o)));
    match result {
        Ok((_, p)) => Json(p).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, e).into_response(),
    }
}

async fn install(State(w): State<Shared>, h: HeaderMap, Json(f): Json<Form>) -> Response {
    if let Err(s) = guard(&w, &h, true) {
        return s.into_response();
    }
    {
        let st = w.status.lock().expect("status lock");
        if matches!(*st, Status::Running) {
            return (StatusCode::CONFLICT, "setup is already running").into_response();
        }
    }
    let o = match f.options(&w.opts) {
        Ok(o) => o,
        Err(e) => return (StatusCode::BAD_REQUEST, e).into_response(),
    };
    let (d, p) = match tokio::task::block_in_place(|| plan_for(&o)) {
        Ok(x) => x,
        Err(e) => return (StatusCode::BAD_REQUEST, e).into_response(),
    };
    if !p.errors.is_empty() {
        return (StatusCode::BAD_REQUEST, p.errors.join("\n")).into_response();
    }
    *w.status.lock().expect("status lock") = Status::Running;
    w.log.lock().expect("log lock").clear();
    let w2 = w.clone();
    // A thread of its own: the steps make their own runtime for the Cloudflare calls.
    std::thread::spawn(move || {
        let out = Out {
            lines: Some(w2.log.clone()),
        };
        let st = match flow::execute(d, &out) {
            Ok(outcome) => {
                flow::finish(&outcome, &Out::default());
                Status::Done { outcome }
            }
            Err(e) => {
                out.say(format!("failed: {e}"));
                Status::Failed { error: e }
            }
        };
        *w2.status.lock().expect("status lock") = st;
        println!("\nThe page shows the result. Press Ctrl-C here when you're done with it.");
    });
    StatusCode::ACCEPTED.into_response()
}

fn new_token() -> String {
    let mut b = [0u8; 32];
    rand::fill(&mut b);
    hex::encode(b)
}

pub fn serve(o: Options) -> i32 {
    if !platform::is_admin() {
        eprintln!("sovrel setup: {}", platform::AS_ADMIN);
        return 1;
    }
    let w = Arc::new(Web {
        token: new_token(),
        port: o.web_port,
        opts: o,
        log: Arc::new(Mutex::new(Vec::new())),
        status: Mutex::new(Status::Idle),
    });
    let app = Router::new()
        .route("/", get(page))
        .route("/api/state", get(state))
        .route("/api/plan", post(plan))
        .route("/api/install", post(install))
        .with_state(w.clone());
    let rt = match tokio::runtime::Runtime::new() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("sovrel setup: {e}");
            return 1;
        }
    };
    rt.block_on(async move {
        let addr = SocketAddr::from(([127, 0, 0, 1], w.port));
        let listener = match tokio::net::TcpListener::bind(addr).await {
            Ok(l) => l,
            Err(e) => {
                eprintln!("sovrel setup: can't listen on {addr}: {e} (choose another with --web-port)");
                return 1;
            }
        };
        println!(
            "Open this in a browser on this machine:\n\n  http://127.0.0.1:{port}/?token={token}\n\n\
             From another computer, forward the port over SSH first, then open the same link there:\n\n  \
             ssh -L {port}:127.0.0.1:{port} <this host>\n\n\
             Press Ctrl-C to stop the page.",
            port = w.port,
            token = w.token
        );
        let stop = async {
            let _ = tokio::signal::ctrl_c().await;
        };
        match axum::serve(listener, app).with_graceful_shutdown(stop).await {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("sovrel setup: {e}");
                1
            }
        }
    })
}

const PAGE: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Sovrel setup</title>
<style>
  :root { color-scheme: light dark; --fg: #1d2330; --muted: #5d6675; --bg: #f6f7f9; --card: #fff; --line: #d9dde3; --accent: #2f6fde; --bad: #c43c3c; --warn: #a86b00; }
  @media (prefers-color-scheme: dark) { :root { --fg: #e6e9ef; --muted: #9aa3b2; --bg: #11141a; --card: #1a1e26; --line: #2c323d; --accent: #6b9cff; --bad: #ff7b7b; --warn: #e0a640; } }
  * { box-sizing: border-box; }
  body { margin: 0; font: 15px/1.5 system-ui, sans-serif; color: var(--fg); background: var(--bg); }
  main { max-width: 760px; margin: 0 auto; padding: 32px 20px 64px; }
  h1 { font-size: 24px; margin: 0 0 4px; }
  p.lead { color: var(--muted); margin: 0 0 24px; }
  section { background: var(--card); border: 1px solid var(--line); border-radius: 10px; padding: 20px; margin-bottom: 16px; }
  label { display: block; font-weight: 600; margin: 14px 0 4px; }
  label:first-child { margin-top: 0; }
  small { display: block; color: var(--muted); font-weight: 400; }
  input, select { width: 100%; padding: 8px 10px; font: inherit; color: inherit; background: var(--bg); border: 1px solid var(--line); border-radius: 6px; }
  input[type=checkbox] { width: auto; }
  button { font: inherit; font-weight: 600; padding: 9px 18px; border-radius: 6px; border: 1px solid var(--accent); background: var(--accent); color: #fff; cursor: pointer; margin-right: 8px; }
  button.secondary { background: transparent; color: var(--accent); }
  button:disabled { opacity: .5; cursor: default; }
  pre { white-space: pre-wrap; word-break: break-word; font: 13px/1.45 ui-monospace, monospace; background: var(--bg); border: 1px solid var(--line); border-radius: 6px; padding: 12px; margin: 0; }
  .bad { color: var(--bad); } .warn { color: var(--warn); }
  .hidden { display: none; }
  ul { margin: 8px 0 0; padding-left: 20px; }
</style>
</head>
<body>
<main>
  <h1>Sovrel setup</h1>
  <p class="lead" id="lead">Install Sovrel on this host as a service. Nothing changes until you press Install.</p>

  <section id="form">
    <p id="repair" class="hidden">Fill in only what you want to change. The rest stays, and everything that depends on a changed setting follows it. With nothing filled in, this repairs the install: services, folders, permissions and database access are put back.</p>
    <div id="answers">
      <label>EVE application Client ID <small>From developers.eveonline.com, with the callback https://&lt;your address&gt;/sso/callback.</small></label>
      <input id="eve_client_id" autocomplete="off">
      <label>EVE application Secret Key</label>
      <input id="eve_client_secret" type="password" autocomplete="off">
      <label>The address pilots use <small>For example https://auth.example.com</small></label>
      <input id="public_url" placeholder="https://auth.example.com" autocomplete="off">
      <label>HTTPS</label>
      <select id="https">
        <option value="">Choose from the address</option>
        <option value="tunnel">Cloudflare Tunnel: no open ports</option>
        <option value="caddy">Caddy: its own certificate, ports 80 and 443</option>
        <option value="proxy">A proxy I already run (to 127.0.0.1)</option>
        <option value="none">This host only, no HTTPS</option>
      </select>
      <div id="tunnel" class="hidden">
        <label>Cloudflare API token <small>Setup creates the tunnel and DNS record. Account: Cloudflare Tunnel Edit, also called Cloudflare One Connector: cloudflared Write; Zone: DNS Edit, Zone Read.</small></label>
        <input id="cloudflare_api_token" type="password" autocomplete="off">
        <label>Or a connector token from the Cloudflare dashboard</label>
        <input id="tunnel_token" type="password" autocomplete="off">
        <label><input id="replace_dns" type="checkbox"> Replace a DNS record that already has this name</label>
      </div>
      <label>Local port <small>Sovrel listens on 127.0.0.1 at this port. Leave empty for 8080.</small></label>
      <input id="port" inputmode="numeric" autocomplete="off">
      <label>Who runs this site <small>Optional. Shown on the privacy page, for example: the directors of Example Alliance.</small></label>
      <input id="site_operator" maxlength="160" autocomplete="off">
      <label>How pilots reach them about their data <small>Optional. An EVE character, a Discord server or an email address.</small></label>
      <input id="site_contact" maxlength="160" autocomplete="off">
    </div>
    <p style="margin-top:20px"><button id="check">Check and show the plan</button></p>
  </section>

  <section id="planbox" class="hidden">
    <div id="msgs"></div>
    <pre id="plan"></pre>
    <p style="margin-top:16px"><button id="go">Install</button><button class="secondary" id="back">Change answers</button></p>
  </section>

  <section id="runbox" class="hidden">
    <pre id="log"></pre>
  </section>

  <section id="donebox" class="hidden">
    <div id="done"></div>
  </section>
</main>
<script>
const $ = id => document.getElementById(id);
const fields = ["eve_client_id","eve_client_secret","public_url","https","tunnel_token","cloudflare_api_token","port","site_operator","site_contact"];
function form() {
  const f = {};
  for (const k of fields) f[k] = $(k).value;
  f.replace_dns = $("replace_dns").checked;
  return f;
}
async function call(path, body) {
  const r = await fetch(path, { method: "POST", headers: { "content-type": "application/json", "x-sovrel-setup": "1" }, body: JSON.stringify(body) });
  const text = await r.text();
  if (!r.ok) throw new Error(text || r.statusText);
  return text ? JSON.parse(text) : null;
}
function showTunnel() {
  const v = $("https").value, u = $("public_url").value;
  const tunnel = v === "tunnel" || (v === "" && u.startsWith("https://") && !/localhost|127\.0\.0\.1/.test(u));
  $("tunnel").classList.toggle("hidden", !tunnel);
}
$("https").onchange = showTunnel; $("public_url").oninput = showTunnel;
function list(cls, title, items) {
  if (!items.length) return "";
  const li = items.map(i => { const e = document.createElement("li"); e.textContent = i; return e.outerHTML; }).join("");
  return `<p class="${cls}"><b>${title}</b></p><ul class="${cls}">${li}</ul>`;
}
$("check").onclick = async () => {
  $("check").disabled = true;
  try {
    const p = await call("/api/plan", form());
    $("msgs").innerHTML = list("bad", "This host doesn't pass:", p.errors) + list("warn", "Warnings:", p.warnings);
    $("plan").textContent = p.plan.join("\n").trim();
    $("go").disabled = p.errors.length > 0;
    $("go").textContent = p.first ? "Install" : "Go ahead";
    $("form").classList.add("hidden");
    $("planbox").classList.remove("hidden");
  } catch (e) {
    alert(e.message);
  } finally {
    $("check").disabled = false;
  }
};
$("back").onclick = () => { $("planbox").classList.add("hidden"); $("form").classList.remove("hidden"); };
$("go").onclick = async () => {
  $("go").disabled = true;
  try {
    await call("/api/install", form());
    $("planbox").classList.add("hidden");
    $("runbox").classList.remove("hidden");
    poll();
  } catch (e) {
    alert(e.message);
    $("go").disabled = false;
  }
};
function pre(text) { const p = document.createElement("pre"); p.textContent = text; return p; }
async function poll() {
  const r = await fetch("/api/state");
  if (!r.ok) return;
  const s = await r.json();
  $("log").textContent = s.log.join("\n");
  if (s.status.state === "running") { setTimeout(poll, 1500); return; }
  if (s.status.state === "idle") return;
  const d = $("done");
  d.replaceChildren();
  $("donebox").classList.remove("hidden");
  if (s.status.state === "failed") {
    const h = document.createElement("p"); h.className = "bad";
    h.textContent = "Setup stopped. Fix what it says, then run it again: it picks up where it stopped.";
    d.append(h, pre(s.status.error));
    return;
  }
  const o = s.status.outcome;
  const h = document.createElement("p");
  h.innerHTML = o.doctor_ok ? "<b>Sovrel is installed and running.</b>" : "<b class=\"bad\">Installed, but the doctor found a problem:</b>";
  d.append(h, pre(o.doctor.join("\n")));
  if (o.by_hand.length) {
    const b = document.createElement("div");
    b.innerHTML = list("warn", "Now change these by hand:", o.by_hand);
    d.append(b);
  }
  if (o.save) d.append(pre(o.save));
  if (o.setup_link) {
    const p = document.createElement("p");
    p.textContent = "Open this link and sign in with EVE: that character becomes the superadmin. It works once.";
    const a = document.createElement("a"); a.href = o.setup_link; a.textContent = o.setup_link; a.rel = "noreferrer";
    d.append(p, a);
  }
}
(async () => {
  const r = await fetch("/api/state");
  if (!r.ok) return;
  const s = await r.json();
  if (!s.first) {
    $("repair").classList.remove("hidden");
    $("lead").textContent = "Sovrel is installed here: change its settings or repair it. Nothing changes until you have seen the plan.";
    for (const [k, v] of Object.entries(s.now || {})) {
      if (k === "https") $(k).options[0].textContent = "Keep: " + v;
      else $(k).placeholder = v === "" ? "" : "Now: " + v;
    }
  }
  if (s.status.state !== "idle") { $("form").classList.add("hidden"); $("runbox").classList.remove("hidden"); poll(); }
})();
</script>
</body>
</html>
"#;
