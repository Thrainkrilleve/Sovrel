// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The browser page. It controls Docker on this computer, so it is locked down:
//!
//! - The docker run line publishes it on 127.0.0.1 only. Inside the container it also refuses
//!   any Host header that isn't localhost, which stops DNS rebinding.
//! - It works only after opening the link printed in the terminal. That link carries a random
//!   token; opening it sets a session cookie (HttpOnly, SameSite=Strict).
//! - Every API call needs that cookie and a custom header, and a change also needs an Origin
//!   that matches the page. A page on another site can send neither.
//! - One task runs at a time. Quitting the page, or Ctrl+C, stops the installer.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::Mutex;

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, Request, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::docker::{Ctx, Res};
use crate::report::{Job, JobHandle};
use crate::{doctor, history, ops, restore, update};

const INDEX: &str = include_str!("page/index.html");
const APP_JS: &str = include_str!("page/app.js");
const APP_CSS: &str = include_str!("page/app.css");
const COOKIE: &str = "sovrel_installer";

struct App {
    ctx: Arc<Ctx>,
    token: String,
    session: String,
    job: Mutex<Option<JobHandle>>,
}

fn random_hex(bytes: usize) -> String {
    use rand::Rng;
    let mut buf = vec![0u8; bytes];
    rand::rng().fill_bytes(&mut buf);
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/// The host port Docker publishes this container's `port` on, if it can be read.
fn published_port(port: u16) -> Option<u16> {
    let id = std::fs::read_to_string("/etc/hostname").ok()?;
    let format = format!(
        "{{{{range $p, $b := .HostConfig.PortBindings}}}}{{{{if eq $p \"{port}/tcp\"}}}}{{{{range $b}}}}{{{{.HostPort}}}} {{{{end}}}}{{{{end}}}}{{{{end}}}}"
    );
    let out = crate::docker::capture(std::process::Command::new("docker").args([
        "inspect",
        "--format",
        &format,
        id.trim(),
    ]))
    .ok()?;
    out.split_whitespace().find_map(|p| p.parse().ok())
}

pub fn serve(ctx: &Ctx) -> Res<()> {
    let port: u16 = std::env::var("SOVREL_UI_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(9000);
    // The port the operator published (`-p 127.0.0.1:9009:9000` when 9000 is taken), read from
    // this container's own settings, so the printed link works without a second setting.
    let shown_port = std::env::var("SOVREL_UI_PUBLIC_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .or_else(|| published_port(port))
        .unwrap_or(port);
    let app = Arc::new(App {
        ctx: Arc::new(Ctx::new()),
        token: random_hex(32),
        session: random_hex(32),
        job: Mutex::new(None),
    });
    let _ = ctx;
    let link = format!("http://localhost:{shown_port}/?t={}", app.token);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(async move {
        let listener = tokio::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port)))
            .await
            .map_err(|e| format!("can't listen on port {port}: {e}"))?;
        println!();
        println!("  Sovrel installer page. Open this link in a browser on this computer:");
        println!();
        println!("    \x1b[1;4m{link}\x1b[0m");
        println!();
        println!("  No browser here (a server without a screen)? From your PC, run");
        println!("    ssh -L {shown_port}:localhost:{shown_port} <you>@<this server>");
        println!("  and open the same link there. The installer stops when you press Ctrl+C or");
        println!("  choose Quit on the page.");
        println!();
        let api = Router::new()
            .route("/state", get(state))
            .route("/status", get(status))
            .route("/logs", get(logs))
            .route("/plan", get(plan))
            .route("/job", get(job))
            .route("/install", post(install))
            .route("/start", post(start))
            .route("/backup", post(backup))
            .route("/backup-key", post(backup_key))
            .route("/update", post(run_update))
            .route("/backups", get(backups))
            .route("/restore", post(run_restore))
            .route("/doctor", get(run_doctor))
            .route("/rollback", get(rollback_plan).post(run_rollback))
            .route("/quit", post(quit))
            .layer(middleware::from_fn_with_state(app.clone(), guard));
        let router = Router::new()
            .route("/", get(index))
            .route(
                "/app.js",
                get(|| async { asset(APP_JS, "text/javascript; charset=utf-8") }),
            )
            .route(
                "/app.css",
                get(|| async { asset(APP_CSS, "text/css; charset=utf-8") }),
            )
            .nest("/api", api)
            .layer(middleware::from_fn(host_only))
            .with_state(app);
        axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await
            .map_err(|e| e.to_string())
    })
}

fn secure(mut res: Response) -> Response {
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
        ),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    res
}

fn asset(body: &'static str, kind: &'static str) -> Response {
    secure(([(header::CONTENT_TYPE, kind)], body).into_response())
}

/// Only names that mean this computer. A DNS name pointed at 127.0.0.1 by someone else's site
/// arrives with that name as the Host, and is refused.
async fn host_only(req: Request<axum::body::Body>, next: Next) -> Response {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let name = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']')
            .next()
            .map(|n| format!("[{n}]"))
            .unwrap_or_default()
    } else {
        host.split(':').next().unwrap_or_default().to_string()
    };
    if !matches!(name.as_str(), "localhost" | "127.0.0.1" | "[::1]") {
        return (StatusCode::FORBIDDEN, "Open the installer at localhost.").into_response();
    }
    next.run(req).await
}

fn has_session(app: &App, headers: &HeaderMap) -> bool {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|c| {
            c.trim()
                .strip_prefix(&format!("{COOKIE}="))
                .map(str::to_string)
        })
        .any(|v| same(&v, &app.session))
}

async fn guard(
    State(app): State<Arc<App>>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let headers = req.headers();
    if !has_session(&app, headers) || headers.get("x-sovrel-installer").is_none() {
        return (
            StatusCode::UNAUTHORIZED,
            "Open the link printed in the terminal.",
        )
            .into_response();
    }
    if req.method() != axum::http::Method::GET {
        let host = headers
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .unwrap_or_default();
        let origin = headers.get(header::ORIGIN).and_then(|h| h.to_str().ok());
        if origin != Some(format!("http://{host}").as_str()) {
            return (StatusCode::FORBIDDEN, "Wrong origin.").into_response();
        }
    }
    secure(next.run(req).await)
}

#[derive(Deserialize)]
struct Token {
    t: Option<String>,
}

async fn index(
    State(app): State<Arc<App>>,
    Query(q): Query<Token>,
    headers: HeaderMap,
) -> Response {
    if let Some(t) = q.t {
        if same(&t, &app.token) {
            let cookie = format!(
                "{COOKIE}={}; HttpOnly; SameSite=Strict; Path=/",
                app.session
            );
            let mut res = Redirect::to("/").into_response();
            res.headers_mut().insert(
                header::SET_COOKIE,
                HeaderValue::from_str(&cookie).expect("ascii cookie"),
            );
            return secure(res);
        }
        return secure((StatusCode::FORBIDDEN, "That link is from another run of the installer. Use the link it printed this time.").into_response());
    }
    if !has_session(&app, &headers) {
        return secure(
            (
                StatusCode::UNAUTHORIZED,
                Html("<p>Open the link the installer printed in the terminal.</p>"),
            )
                .into_response(),
        );
    }
    secure(Html(INDEX).into_response())
}

fn err(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "error": msg.into() }))).into_response()
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.expect("task panicked")
}

async fn state(State(app): State<Arc<App>>) -> Response {
    let ctx = app.ctx.clone();
    let st = blocking(move || ops::state(&ctx)).await;
    Json(json!({
        "installer_version": st.installer_version,
        "mounted": st.mounted,
        "installed": st.installed,
        "git_checkout": st.git_checkout,
        "current_version": st.current_version,
        "update_available": st.update_available,
        "docker_error": st.docker.err(),
        "backup_key": st.backup_key,
    }))
    .into_response()
}

async fn status(State(app): State<Arc<App>>) -> Response {
    let ctx = app.ctx.clone();
    match blocking(move || ops::status(&ctx)).await {
        Ok(s) => Json(s).into_response(),
        Err(e) => err(StatusCode::CONFLICT, e),
    }
}

async fn logs(State(app): State<Arc<App>>) -> Response {
    let ctx = app.ctx.clone();
    match blocking(move || ops::logs(&ctx, 300)).await {
        Ok(t) => Json(json!({ "text": t })).into_response(),
        Err(e) => err(StatusCode::CONFLICT, e),
    }
}

async fn plan(State(app): State<Arc<App>>) -> Response {
    let ctx = app.ctx.clone();
    match blocking(move || update::plan(&ctx)).await {
        Ok(p) => Json(p).into_response(),
        Err(e) => err(StatusCode::CONFLICT, e),
    }
}

#[derive(Deserialize)]
struct From {
    #[serde(default)]
    from: usize,
}

async fn job(State(app): State<Arc<App>>, Query(q): Query<From>) -> Response {
    let handle = app.job.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(handle) = handle else {
        return Json(json!({ "events": [], "next": 0, "done": null })).into_response();
    };
    let mut j = handle.0.lock().unwrap_or_else(|e| e.into_inner());
    let from = q.from.min(j.events.len());
    let events = j.events[from..].to_vec();
    let next = j.events.len();
    let done = j.done;
    // Secrets are handed over once, then forgotten.
    let result = if done.is_some() {
        j.result.take()
    } else {
        None
    };
    Json(json!({ "events": events, "next": next, "done": done, "result": result })).into_response()
}

/// Starts a task, unless one is still running.
fn spawn(
    app: &Arc<App>,
    task: impl FnOnce(&Ctx, &JobHandle) -> Res<Option<Value>> + Send + 'static,
) -> Response {
    let mut slot = app.job.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(h) = slot.as_ref()
        && h.0.lock().unwrap_or_else(|e| e.into_inner()).done.is_none()
    {
        return err(StatusCode::CONFLICT, "another task is still running");
    }
    let handle = JobHandle(Arc::new(Mutex::new(Job::default())));
    *slot = Some(handle.clone());
    let ctx = app.ctx.clone();
    tokio::task::spawn_blocking(move || {
        use crate::report::Report;
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| task(&ctx, &handle)))
            .unwrap_or_else(|_| Err("the installer hit an internal error".into()));
        let ok = match &res {
            Ok(_) => true,
            Err(e) => {
                handle.error(e);
                false
            }
        };
        let mut j = handle.0.lock().unwrap_or_else(|e| e.into_inner());
        j.result = res.ok().flatten();
        j.done = Some(ok);
    });
    Json(json!({ "started": true })).into_response()
}

async fn install(State(app): State<Arc<App>>, Json(a): Json<ops::InstallAnswers>) -> Response {
    spawn(&app, move |ctx, r| {
        let s = ops::install(ctx, &a, r)?;
        Ok(Some(json!(s)))
    })
}

async fn start(State(app): State<Arc<App>>) -> Response {
    spawn(&app, |ctx, r| ops::start(ctx, r).map(|_| None))
}

async fn backup(State(app): State<Arc<App>>) -> Response {
    spawn(&app, |ctx, r| ops::backup_now(ctx, r).map(|_| None))
}

async fn backup_key(State(app): State<Arc<App>>) -> Response {
    spawn(&app, |ctx, r| {
        ops::make_backup_key(ctx, r).map(|s| Some(json!({ "backup_key": s })))
    })
}

async fn run_update(State(app): State<Arc<App>>, Json(a): Json<update::Answers>) -> Response {
    spawn(&app, move |ctx, r| {
        let plan = update::plan(ctx)?;
        let outcome = update::run(ctx, &plan, &a, r)?;
        Ok(Some(json!(outcome)))
    })
}

async fn backups(State(app): State<Arc<App>>) -> Response {
    let ctx = app.ctx.clone();
    match blocking(move || restore::list(&ctx)).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(StatusCode::CONFLICT, e),
    }
}

#[derive(Deserialize)]
struct RestoreRequest {
    name: String,
    #[serde(default)]
    key: String,
    /// The page asks the operator to confirm; a request without it does nothing.
    #[serde(default)]
    confirm: bool,
}

async fn run_restore(State(app): State<Arc<App>>, Json(a): Json<RestoreRequest>) -> Response {
    if !a.confirm {
        return err(StatusCode::BAD_REQUEST, "confirm the restore first");
    }
    spawn(&app, move |ctx, r| {
        let key = Some(a.key.as_str()).filter(|k| !k.trim().is_empty());
        let outcome = restore::run(ctx, &a.name, key, r)?;
        Ok(Some(json!(outcome)))
    })
}

async fn run_doctor(State(app): State<Arc<App>>) -> Response {
    let ctx = app.ctx.clone();
    Json(blocking(move || doctor::run(&ctx)).await).into_response()
}

async fn rollback_plan(State(app): State<Arc<App>>) -> Response {
    let ctx = app.ctx.clone();
    match blocking(move || history::rollback_plan(&ctx)).await {
        Ok(p) => Json(p).into_response(),
        Err(e) => err(StatusCode::CONFLICT, e),
    }
}

#[derive(Deserialize)]
struct RollbackRequest {
    #[serde(default)]
    key: String,
    /// The page asks the operator to confirm; a request without it does nothing.
    #[serde(default)]
    confirm: bool,
}

async fn run_rollback(State(app): State<Arc<App>>, Json(a): Json<RollbackRequest>) -> Response {
    if !a.confirm {
        return err(StatusCode::BAD_REQUEST, "confirm the rollback first");
    }
    spawn(&app, move |ctx, r| {
        let key = Some(a.key.as_str()).filter(|k| !k.trim().is_empty());
        history::rollback(ctx, key, r).map(|_| None)
    })
}

async fn quit() -> Response {
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        std::process::exit(0);
    });
    Json(json!({ "bye": true })).into_response()
}
