// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Live updates for connected apps: a signed `POST` when a pilot's State, groups or access to
//! the app changes, so an app (or a chat-server bridge) doesn't have to ask again and again.
//! The app's side is in `docs/wiki/Connecting-Apps.md`, the choices in `docs/design/read-api.md`.
//!
//! - **Opt-in twice.** An admin sets an address on the app, and each pilot agrees on its consent
//!   screen (`oidc_grants.live_updates`). It carries nothing the `groups` scope doesn't.
//! - **Fail closed.** An account the app's access rules refuse is sent as `app_access: false`,
//!   with no State and no groups. So is one that revoked the app or was deleted.
//! - **The difference, not a queue.** Every [`TICK`] Sovrel compares each account with what the
//!   app was last told (`oidc_webhook_seen`), whatever changed it. A failed delivery leaves that
//!   row as it was, so it is tried again with what is true by then.
//! - **Signed** the [Standard Webhooks](https://www.standardwebhooks.com) way: HMAC-SHA256 over
//!   `id.timestamp.body`.
//! - **Public https addresses only,** checked after DNS and pinned; redirects aren't followed.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{post, put},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use hmac::{Hmac, KeyInit, Mac};
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use url::Url;
use uuid::Uuid;

use super::{manifest, model, registry};
use crate::{
    AppState,
    admin::{self, AdminError, audit, bad, db_error},
    client_ip::ClientIp,
    mfa,
    session::CurrentAccount,
    vault::TokenVault,
};

const TICK: Duration = Duration::from_secs(30);
const TIMEOUT: Duration = Duration::from_secs(10);
/// One run stops here and goes on at the next tick; [`LEASE_SECS`] must be longer.
const MAX_RUN: Duration = Duration::from_secs(4 * 60);
const LEASE_SECS: f64 = 6.0 * 60.0;
/// A run stops after this many accounts failed, so an app that is down isn't hammered.
const MAX_FAILED: usize = 3;
const MAX_URL: usize = 500;
const SECRET_PREFIX: &str = "whsec_";

pub fn admin_router(state: &AppState) -> Router<AppState> {
    crate::rbac::require_perm(
        state,
        &[registry::PERMISSION],
        Router::new()
            .route("/admin/oidc/clients/{id}/webhook", put(save).delete(remove))
            .route("/admin/oidc/clients/{id}/webhook/test", post(test)),
    )
}

// ---- What to send ------------------------------------------------------------------------

/// One account as the app was told or should be told.
#[derive(sqlx::FromRow, Debug, Clone)]
struct Row {
    account_id: Uuid,
    /// The pilot's grant is there, includes `groups`, and agrees to live updates.
    agreed: bool,
    active: bool,
    blacklisted: bool,
    superadmin: bool,
    rule_count: i64,
    matches_rule: bool,
    state: Option<String>,
    groups: Vec<String>,
    seen_access: Option<bool>,
    seen_state: Option<String>,
    seen_groups: Option<Vec<String>>,
    /// When the app was last told the State, or the pilot agreed. Part of the message id.
    state_since: DateTime<Utc>,
    /// The same for the groups.
    groups_since: DateTime<Utc>,
}

#[derive(Debug, PartialEq, Clone)]
struct View {
    app_access: bool,
    state: Option<String>,
    groups: Vec<String>,
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Kind {
    State,
    Groups,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::State => "account.state_changed",
            Kind::Groups => "account.groups_changed",
        }
    }
}

/// What the app may know about the account now. Nothing but "no access" unless the pilot
/// agreed and the app's rules let them in.
fn view(r: &Row) -> View {
    let app_access = r.agreed
        && model::access_allowed(
            r.active,
            r.blacklisted,
            r.superadmin,
            r.rule_count,
            r.matches_rule,
        );
    if app_access {
        View {
            app_access,
            state: r.state.clone(),
            groups: r.groups.clone(),
        }
    } else {
        View {
            app_access,
            state: None,
            groups: Vec::new(),
        }
    }
}

/// The messages an account needs: its access or State differs, its groups differ. An account
/// the app was never told about gets both, which is how a new app catches up.
fn due(r: &Row, now: &View) -> Vec<Kind> {
    let mut out = Vec::new();
    if r.seen_access != Some(now.app_access) || r.seen_state != now.state {
        out.push(Kind::State);
    }
    if r.seen_groups.as_ref() != Some(&now.groups) {
        out.push(Kind::Groups);
    }
    out
}

fn body(kind: Kind, account: Uuid, now: &View, at: DateTime<Utc>) -> String {
    json!({
        "type": kind.name(),
        "timestamp": at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        "data": {
            "sub": account,
            "app_access": now.app_access,
            "state": now.state,
            "groups": now.groups,
        },
    })
    .to_string()
}

/// The same for every retry of one message, so an app can drop a repeat; different once what is
/// true changes, or the app has been told something since.
fn message_id(hook: &Hook, kind: Kind, r: &Row, now: &View) -> String {
    let since = match kind {
        Kind::State => r.state_since,
        Kind::Groups => r.groups_since,
    };
    let mut h = Sha256::new();
    h.update(
        json!([
            hook.client_id,
            hook.set_at.timestamp_micros(),
            kind.name(),
            r.account_id,
            since.timestamp_micros(),
            now.app_access,
            now.state,
            now.groups,
        ])
        .to_string(),
    );
    format!("msg_{}", hex::encode(&h.finalize()[..16]))
}

// ---- Signing -----------------------------------------------------------------------------

fn new_secret() -> String {
    format!(
        "{SECRET_PREFIX}{}",
        STANDARD.encode(rand::random::<[u8; 32]>())
    )
}

/// `webhook-signature` for one message: `v1,` and the base64 of HMAC-SHA256 over
/// `id.timestamp.body`, keyed with the bytes behind `whsec_`.
fn signature(secret: &str, id: &str, timestamp: i64, body: &str) -> Option<String> {
    let key = STANDARD.decode(secret.strip_prefix(SECRET_PREFIX)?).ok()?;
    let mut mac = Hmac::<Sha256>::new_from_slice(&key).ok()?;
    mac.update(format!("{id}.{timestamp}.{body}").as_bytes());
    Some(format!(
        "v1,{}",
        STANDARD.encode(mac.finalize().into_bytes())
    ))
}

fn aad(client: Uuid) -> Vec<u8> {
    format!("sovrel:oidc:webhook:{client}").into_bytes()
}

// ---- Sending -----------------------------------------------------------------------------

fn check_url(raw: &str, dev: bool) -> Result<Url, AdminError> {
    let raw = raw.trim();
    if raw.len() > MAX_URL {
        return Err(bad(format!(
            "The address is longer than {MAX_URL} characters"
        )));
    }
    let url = Url::parse(raw).map_err(|_| bad("That isn't a web address"))?;
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return Err(bad("The address must not contain a username or a fragment"));
    }
    let local = url.host_str().is_some_and(manifest::is_loopback_host);
    match url.scheme() {
        "https" => Ok(url),
        "http" if dev && local => Ok(url),
        _ => Err(bad("The address must start with https://")),
    }
}

/// A client that can only talk to the address's host as it resolves now, and only when that is
/// a public address (or localhost on a development install).
async fn connect(url: &Url, dev: bool) -> Result<reqwest::Client, String> {
    let host = url
        .host_str()
        .unwrap_or_default()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs: Vec<SocketAddr> =
        tokio::time::timeout(TIMEOUT, tokio::net::lookup_host((host.as_str(), port)))
            .await
            .map_err(|_| format!("Looking up {host} took too long"))?
            .map_err(|_| format!("Couldn't find {host}"))?
            .collect();
    let Some(addr) = addrs.first().copied() else {
        return Err(format!("Couldn't find {host}"));
    };
    let local_ok = dev && manifest::is_loopback_host(&host);
    if !local_ok && addrs.iter().any(|a| !manifest::public_ip(a.ip())) {
        return Err(format!(
            "{host} is on a private network; Sovrel only sends to public addresses"
        ));
    }
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .resolve(&host, addr)
        .user_agent(concat!("Sovrel/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| "The network isn't available right now".into())
}

/// Sends one message. Any 2xx answer means the app has it.
async fn send(
    http: &reqwest::Client,
    url: &Url,
    secret: &str,
    id: &str,
    body: String,
) -> Result<(), String> {
    let at = Utc::now().timestamp();
    let signature = signature(secret, id, at, &body)
        .ok_or("The signing secret can't be read; make a new one")?;
    let answer = http
        .post(url.clone())
        .header("content-type", "application/json")
        .header("webhook-id", id)
        .header("webhook-timestamp", at.to_string())
        .header("webhook-signature", signature)
        .body(body)
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                "The app didn't answer within 10 seconds".to_string()
            } else {
                "Couldn't reach the app".to_string()
            }
        })?
        .status();
    if answer.is_success() {
        Ok(())
    } else if answer.is_redirection() {
        Err(format!(
            "The app answered {} (a redirect, which isn't followed)",
            answer.as_u16()
        ))
    } else {
        Err(format!("The app answered {}", answer.as_u16()))
    }
}

// ---- The background run ------------------------------------------------------------------

#[derive(sqlx::FromRow, Debug)]
struct Hook {
    client_id: Uuid,
    url: String,
    ciphertext: Vec<u8>,
    nonce: Vec<u8>,
    key_version: i16,
    failures: i32,
    set_at: DateTime<Utc>,
}

/// Takes the webhooks that are due, for one run each.
async fn claim(db: &PgPool) -> Result<Vec<Hook>, sqlx::Error> {
    sqlx::query_as(
        "UPDATE oidc_webhooks w SET next_run_at = NOW() + make_interval(secs => $1)
         FROM oidc_clients c
         WHERE c.id = w.client_id AND w.enabled AND c.enabled
           AND 'groups' = ANY(c.allowed_scopes) AND w.next_run_at <= NOW()
         RETURNING w.client_id, w.url, w.ciphertext, w.nonce, w.key_version, w.failures,
                   w.set_at",
    )
    .bind(LEASE_SECS)
    .fetch_all(db)
    .await
}

pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match claim(&state.db).await {
                Ok(hooks) => {
                    for hook in hooks {
                        let state = state.clone();
                        tokio::spawn(async move {
                            let dev = manifest::dev(&state);
                            if let Err(e) = run(&state.db, &state.vault, &hook, dev).await {
                                tracing::warn!(error = %e, client = %hook.client_id,
                                    "Live updates for an app stopped");
                            }
                        });
                    }
                }
                Err(e) => tracing::warn!(error = %e, "Could not look for live updates"),
            }
        }
    });
}

/// Every account the app hears about: those who agreed, and those it was told about before.
async fn rows(db: &PgPool, client: Uuid) -> Result<Vec<Row>, sqlx::Error> {
    sqlx::query_as(concat!(
        "WITH who AS (
             SELECT account_id FROM oidc_grants
             WHERE client_id = $1 AND live_updates AND 'groups' = ANY(scopes)
             UNION
             SELECT account_id FROM oidc_webhook_seen WHERE client_id = $1
         )
         SELECT who.account_id,
                COALESCE(g.live_updates AND 'groups' = ANY(g.scopes), FALSE) AS agreed,
                COALESCE(a.is_active, FALSE) AS active,
                a.blacklisted_at IS NOT NULL AS blacklisted,
                COALESCE(a.is_superadmin, FALSE) AS superadmin,
                ",
        model::rule_columns!(),
        ",
                s.slug AS state,
                ARRAY(SELECT gr.slug FROM group_memberships m JOIN groups gr ON gr.id = m.group_id
                      WHERE m.account_id = a.id ORDER BY gr.slug) AS groups,
                seen.app_access AS seen_access, seen.state AS seen_state,
                seen.groups AS seen_groups,
                COALESCE(seen.state_sent_at, g.granted_at, 'epoch') AS state_since,
                COALESCE(seen.groups_sent_at, g.granted_at, 'epoch') AS groups_since
         FROM who
         LEFT JOIN accounts a ON a.id = who.account_id
         LEFT JOIN states s ON s.id = a.state_id
         LEFT JOIN oidc_grants g ON g.client_id = $1 AND g.account_id = who.account_id
         LEFT JOIN oidc_webhook_seen seen
             ON seen.client_id = $1 AND seen.account_id = who.account_id"
    ))
    .bind(client)
    .fetch_all(db)
    .await
}

/// The signing secret; sealed again under the current vault key when it was under an older one.
async fn open_secret(db: &PgPool, vault: &TokenVault, hook: &Hook) -> Result<String, String> {
    let aad = aad(hook.client_id);
    let secret = vault
        .decrypt(hook.key_version, &hook.ciphertext, &hook.nonce, &aad)
        .map_err(|_| "The signing secret can't be read; make a new one".to_string())?
        .to_string();
    if let Ok(sealed) = vault.encrypt(&secret, &aad)
        && sealed.key_version != hook.key_version
    {
        let _ = sqlx::query(
            "UPDATE oidc_webhooks SET ciphertext = $2, nonce = $3, key_version = $4
             WHERE client_id = $1 AND ciphertext = $5",
        )
        .bind(hook.client_id)
        .bind(sealed.ciphertext)
        .bind(sealed.nonce)
        .bind(sealed.key_version)
        .bind(&hook.ciphertext)
        .execute(db)
        .await;
    }
    Ok(secret)
}

async fn run(db: &PgPool, vault: &TokenVault, hook: &Hook, dev: bool) -> Result<(), sqlx::Error> {
    let mut todo: Vec<Row> = rows(db, hook.client_id).await?;
    // Accounts the app has been told the end of.
    let done: Vec<Uuid> = todo
        .iter()
        .filter(|r| !r.agreed && due(r, &view(r)).is_empty())
        .map(|r| r.account_id)
        .collect();
    if !done.is_empty() {
        forget(db, hook.client_id, &done).await?;
    }
    todo.retain(|r| !due(r, &view(r)).is_empty());
    if todo.is_empty() {
        return finish(db, hook, 0, None).await;
    }
    // One account the app can't take must not hold up the others for good.
    todo.shuffle(&mut rand::rng());

    let ready = async {
        let url = Url::parse(&hook.url).map_err(|_| "The address isn't valid".to_string())?;
        let secret = open_secret(db, vault, hook).await?;
        let http = connect(&url, dev).await?;
        Ok::<_, String>((url, secret, http))
    };
    let (url, secret, http) = match ready.await {
        Ok(r) => r,
        Err(e) => return finish(db, hook, 0, Some(e)).await,
    };

    let started = Instant::now();
    let (mut sent, mut failed, mut error) = (0usize, 0usize, None);
    for r in &todo {
        if failed == MAX_FAILED || started.elapsed() > MAX_RUN {
            break;
        }
        let now = view(r);
        for kind in due(r, &now) {
            let id = message_id(hook, kind, r, &now);
            let text = body(kind, r.account_id, &now, Utc::now());
            if let Err(e) = send(&http, &url, &secret, &id, text).await {
                failed += 1;
                error = Some(e);
                break;
            }
            if !told(db, hook, kind, r.account_id, &now).await? {
                // The address changed or the webhook went while this ran.
                return Ok(());
            }
            sent += 1;
        }
    }
    finish(db, hook, sent, error).await
}

/// Records what the app now knows. False when this webhook isn't the one that was read.
async fn told(
    db: &PgPool,
    hook: &Hook,
    kind: Kind,
    account: Uuid,
    now: &View,
) -> Result<bool, sqlx::Error> {
    let n = sqlx::query(
        "INSERT INTO oidc_webhook_seen AS seen
             (client_id, account_id, app_access, state, groups, groups_sent_at)
         SELECT client_id, $2, $3, $4, CASE WHEN $7 THEN $5::TEXT[] END,
                CASE WHEN $7 THEN NOW() END
         FROM oidc_webhooks WHERE client_id = $1 AND url = $6
         ON CONFLICT (client_id, account_id) DO UPDATE SET
             app_access = CASE WHEN $7 THEN seen.app_access ELSE EXCLUDED.app_access END,
             state = CASE WHEN $7 THEN seen.state ELSE EXCLUDED.state END,
             state_sent_at = CASE WHEN $7 THEN seen.state_sent_at ELSE NOW() END,
             groups = CASE WHEN $7 THEN EXCLUDED.groups ELSE seen.groups END,
             groups_sent_at = CASE WHEN $7 THEN NOW() ELSE seen.groups_sent_at END",
    )
    .bind(hook.client_id)
    .bind(account)
    .bind(now.app_access)
    .bind(&now.state)
    .bind(&now.groups)
    .bind(&hook.url)
    .bind(kind == Kind::Groups)
    .execute(db)
    .await?
    .rows_affected();
    Ok(n > 0)
}

async fn forget(db: &PgPool, client: Uuid, accounts: &[Uuid]) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM oidc_webhook_seen WHERE client_id = $1 AND account_id = ANY($2)")
        .bind(client)
        .bind(accounts)
        .execute(db)
        .await?;
    Ok(())
}

/// How long to wait after `failures` failed runs in a row: 1, 2, 4 … 60 minutes.
fn backoff_secs(failures: i32) -> f64 {
    let doubled = 60.0 * 2f64.powi(failures.clamp(1, 7) - 1);
    doubled.min(3600.0)
}

async fn finish(
    db: &PgPool,
    hook: &Hook,
    sent: usize,
    error: Option<String>,
) -> Result<(), sqlx::Error> {
    // Some got through: the app is up, so the rest are tried again soon.
    let failures = match (&error, sent) {
        (None, _) => 0,
        (Some(_), 0) => hook.failures.saturating_add(1),
        (Some(_), _) => 1,
    };
    let wait = if failures == 0 {
        0.0
    } else {
        backoff_secs(failures)
    };
    sqlx::query(
        "UPDATE oidc_webhooks
         SET failures = $2, next_run_at = NOW() + make_interval(secs => $3),
             last_ok_at = CASE WHEN $4 THEN NOW() ELSE last_ok_at END,
             last_error = $5, last_error_at = CASE WHEN $5::TEXT IS NOT NULL THEN NOW() END
         WHERE client_id = $1 AND url = $6",
    )
    .bind(hook.client_id)
    .bind(failures)
    .bind(wait)
    .bind(sent > 0)
    .bind(error)
    .bind(&hook.url)
    .execute(db)
    .await?;
    Ok(())
}

// ---- Admin -------------------------------------------------------------------------------

/// An app's webhook as the admin page shows it. Never the secret.
#[derive(Serialize, sqlx::FromRow)]
pub(super) struct WebhookOut {
    #[serde(skip)]
    pub client_id: Uuid,
    url: String,
    enabled: bool,
    last_ok_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    last_error_at: Option<DateTime<Utc>>,
    /// Pilots who agreed to live updates for this app.
    pilots: i64,
}

pub(super) async fn list(db: &PgPool) -> Result<Vec<WebhookOut>, sqlx::Error> {
    sqlx::query_as(
        "SELECT w.client_id, w.url, w.enabled, w.last_ok_at, w.last_error, w.last_error_at,
                (SELECT COUNT(*) FROM oidc_grants g WHERE g.client_id = w.client_id
                   AND g.live_updates AND 'groups' = ANY(g.scopes)) AS pilots
         FROM oidc_webhooks w",
    )
    .fetch_all(db)
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveInput {
    url: String,
    #[serde(default = "yes")]
    enabled: bool,
    /// Replace the signing secret. A new webhook always gets one.
    #[serde(default)]
    new_secret: bool,
}

fn yes() -> bool {
    true
}

#[derive(Serialize)]
struct Saved {
    /// Shown once, when it was just made.
    #[serde(skip_serializing_if = "Option::is_none")]
    webhook_secret: Option<String>,
}

/// `PUT /admin/oidc/clients/{id}/webhook`: sets the address, turns it on or off, or makes a new
/// signing secret.
async fn save(
    State(state): State<AppState>,
    account: CurrentAccount,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
    Path(id): Path<Uuid>,
    Json(input): Json<SaveInput>,
) -> Result<Json<Saved>, AdminError> {
    registry::require_write(&state, &account, &headers)?;
    let url = check_url(&input.url, manifest::dev(&state))?.to_string();
    let client: Option<(Vec<String>, Option<String>)> = sqlx::query_as(
        "SELECT c.allowed_scopes, w.url FROM oidc_clients c
         LEFT JOIN oidc_webhooks w ON w.client_id = c.id WHERE c.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(db_error)?;
    let Some((scopes, before)) = client else {
        return Err(admin::not_found("Client"));
    };
    if !scopes.iter().any(|s| s == "groups") {
        return Err(bad(
            "Live updates carry the State and groups, so give the app the groups scope first",
        ));
    }
    mfa::require_step_up(&state, &account, mfa::Level::WebAuthn, "oidc.webhook_set").await?;
    let secret = (before.is_none() || input.new_secret).then(new_secret);
    let mut tx = state.db.begin().await.map_err(db_error)?;
    if let Some(secret) = &secret {
        let sealed = state
            .vault
            .encrypt(secret, &aad(id))
            .map_err(|e| bad(format!("Could not store the signing secret: {e}")))?;
        sqlx::query(
            "INSERT INTO oidc_webhooks (client_id, url, ciphertext, nonce, key_version)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (client_id) DO UPDATE SET ciphertext = EXCLUDED.ciphertext,
                 nonce = EXCLUDED.nonce, key_version = EXCLUDED.key_version",
        )
        .bind(id)
        .bind(&url)
        .bind(sealed.ciphertext)
        .bind(sealed.nonce)
        .bind(sealed.key_version)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    }
    sqlx::query(
        "UPDATE oidc_webhooks SET url = $2, enabled = $3, set_by = $4, set_at = NOW(),
             failures = 0, next_run_at = NOW(), last_error = NULL, last_error_at = NULL
         WHERE client_id = $1",
    )
    .bind(id)
    .bind(&url)
    .bind(input.enabled)
    .bind(account.account_id)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    let moved = before.as_ref().is_some_and(|b| *b != url);
    if moved {
        // Whatever listens at the new address knows nothing yet.
        sqlx::query("DELETE FROM oidc_webhook_seen WHERE client_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
    }
    audit(
        &mut tx,
        account.account_id,
        ip,
        "oidc.webhook_set",
        "oidc_client",
        id,
        json!({ "url": url, "enabled": input.enabled, "new_secret": secret.is_some() }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(Json(Saved {
        webhook_secret: secret,
    }))
}

/// `DELETE /admin/oidc/clients/{id}/webhook`.
async fn remove(
    State(state): State<AppState>,
    account: CurrentAccount,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AdminError> {
    registry::require_write(&state, &account, &headers)?;
    let mut tx = state.db.begin().await.map_err(db_error)?;
    let gone = sqlx::query("DELETE FROM oidc_webhooks WHERE client_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?
        .rows_affected();
    if gone == 0 {
        return Err(admin::not_found("Webhook"));
    }
    audit(
        &mut tx,
        account.account_id,
        ip,
        "oidc.webhook_removed",
        "oidc_client",
        id,
        json!({}),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /admin/oidc/clients/{id}/webhook/test`: sends a signed `webhook.test` with no pilot in
/// it, and says what the app answered.
async fn test(
    State(state): State<AppState>,
    account: CurrentAccount,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AdminError> {
    registry::require_write(&state, &account, &headers)?;
    let hook: Option<Hook> = sqlx::query_as(
        "SELECT client_id, url, ciphertext, nonce, key_version, failures, set_at
         FROM oidc_webhooks WHERE client_id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(db_error)?;
    let Some(hook) = hook else {
        return Err(admin::not_found("Webhook"));
    };
    let dev = manifest::dev(&state);
    let url = check_url(&hook.url, dev)?;
    let secret = open_secret(&state.db, &state.vault, &hook)
        .await
        .map_err(bad)?;
    let http = connect(&url, dev).await.map_err(bad)?;
    let text = json!({
        "type": "webhook.test",
        "timestamp": Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        "data": {},
    })
    .to_string();
    let msg = format!("msg_{}", hex::encode(rand::random::<[u8; 16]>()));
    send(&http, &url, &secret, &msg, text).await.map_err(bad)?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    fn row() -> Row {
        Row {
            account_id: Uuid::from_u128(1),
            agreed: true,
            active: true,
            blacklisted: false,
            superadmin: false,
            rule_count: 1,
            matches_rule: true,
            state: Some("member".into()),
            groups: vec!["fc".into()],
            seen_access: None,
            seen_state: None,
            seen_groups: None,
            state_since: DateTime::UNIX_EPOCH,
            groups_since: DateTime::UNIX_EPOCH,
        }
    }

    fn hook(client_id: Uuid) -> Hook {
        Hook {
            client_id,
            url: String::new(),
            ciphertext: vec![],
            nonce: vec![],
            key_version: 1,
            failures: 0,
            set_at: DateTime::UNIX_EPOCH,
        }
    }

    /// The example the Standard Webhooks libraries test themselves with, so any of them can
    /// check Sovrel's signatures.
    #[test]
    fn signatures_match_standard_webhooks() {
        assert_eq!(
            signature(
                "whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw",
                "msg_p5jXN8AQM9LWM0D4loKWxJek",
                1_614_265_330,
                r#"{"test": 2432232314}"#,
            )
            .unwrap(),
            "v1,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE="
        );
        assert!(signature("nope", "m", 1, "{}").is_none());
        let a = new_secret();
        assert!(signature(&a, "m", 1, "{}").is_some());
        assert_ne!(a, new_secret());
    }

    #[test]
    fn no_access_sends_no_state_or_groups() {
        let open = view(&row());
        assert!(open.app_access && open.state.is_some() && !open.groups.is_empty());
        let closed: [fn(&mut Row); 5] = [
            |r| r.agreed = false,
            |r| r.active = false,
            |r| r.blacklisted = true,
            |r| r.matches_rule = false,
            |r| r.rule_count = 0,
        ];
        for change in closed {
            let mut r = row();
            change(&mut r);
            assert_eq!(
                view(&r),
                View {
                    app_access: false,
                    state: None,
                    groups: vec![]
                }
            );
        }
    }

    #[test]
    fn only_what_changed_is_sent() {
        let mut r = row();
        let now = view(&r);
        assert_eq!(due(&r, &now), [Kind::State, Kind::Groups], "never told");
        r.seen_access = Some(true);
        r.seen_state = Some("member".into());
        assert_eq!(due(&r, &now), [Kind::Groups], "the groups weren't sent yet");
        r.seen_groups = Some(vec!["fc".into()]);
        assert!(due(&r, &now).is_empty());
        r.state = Some("ally".into());
        assert_eq!(due(&r, &view(&r)), [Kind::State]);
        r.blacklisted = true;
        assert_eq!(due(&r, &view(&r)), [Kind::State, Kind::Groups]);
    }

    #[test]
    fn a_retry_keeps_its_id_and_a_new_change_gets_another() {
        let h = hook(Uuid::from_u128(9));
        let r = row();
        let now = view(&r);
        let id = message_id(&h, Kind::State, &r, &now);
        assert_eq!(id, message_id(&h, Kind::State, &r, &now));
        assert_ne!(id, message_id(&h, Kind::Groups, &r, &now));
        // member → ally → member again is a new message, not a repeat of the first.
        let mut later = row();
        later.state_since = DateTime::UNIX_EPOCH + chrono::Duration::seconds(5);
        assert_ne!(id, message_id(&h, Kind::State, &later, &now));
        assert_eq!(
            message_id(&h, Kind::Groups, &r, &now),
            message_id(&h, Kind::Groups, &later, &now),
            "telling the State doesn't renumber a groups message that is still being retried"
        );
    }

    #[test]
    fn addresses_are_https_except_localhost_on_a_dev_install() {
        assert!(check_url("https://app.example.com/hooks?x=1", false).is_ok());
        assert!(check_url("http://localhost:9000/hook", true).is_ok());
        for (url, dev) in [
            ("http://localhost:9000/hook", false),
            ("http://app.example.com/", true),
            ("https://user@app.example.com/", false),
            ("https://app.example.com/#x", false),
            ("ftp://app.example.com/", false),
            ("app.example.com", false),
        ] {
            assert!(check_url(url, dev).is_err(), "{url}");
        }
    }

    #[tokio::test]
    async fn private_addresses_are_refused() {
        for url in [
            "https://127.0.0.1/",
            "https://10.0.0.8/",
            "https://169.254.169.254/latest",
            "https://[::1]/",
            "https://localhost/",
        ] {
            let e = connect(&Url::parse(url).unwrap(), false).await.unwrap_err();
            assert!(e.contains("private network"), "{url}: {e}");
        }
    }

    #[test]
    fn failures_wait_longer_up_to_an_hour() {
        assert_eq!(backoff_secs(1), 60.0);
        assert_eq!(backoff_secs(3), 240.0);
        assert_eq!(backoff_secs(50), 3600.0);
    }

    // ---- With a database and an app that listens ----

    #[derive(Clone, Default)]
    struct App {
        got: Arc<Mutex<Vec<(HeaderMap, String)>>>,
        answer: Arc<Mutex<u16>>,
    }

    impl App {
        async fn listen() -> (Self, String) {
            let app = App {
                answer: Arc::new(Mutex::new(204)),
                ..Default::default()
            };
            let on = app.clone();
            let router = Router::new().route(
                "/hook",
                post(move |headers: HeaderMap, body: String| async move {
                    on.got.lock().unwrap().push((headers, body));
                    StatusCode::from_u16(*on.answer.lock().unwrap()).unwrap()
                }),
            );
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
            (app, format!("http://127.0.0.1:{port}/hook"))
        }

        /// The messages since the last call, checked against `secret`, ordered by type.
        fn take(&self, secret: &str) -> Vec<(String, serde_json::Value)> {
            let mut out: Vec<(String, serde_json::Value)> = self
                .got
                .lock()
                .unwrap()
                .drain(..)
                .map(|(h, body)| {
                    let get = |n: &str| h[n].to_str().unwrap().to_string();
                    let at: i64 = get("webhook-timestamp").parse().unwrap();
                    assert_eq!(
                        get("webhook-signature"),
                        signature(secret, &get("webhook-id"), at, &body).unwrap()
                    );
                    (get("webhook-id"), serde_json::from_str(&body).unwrap())
                })
                .collect();
            out.sort_by_key(|m| m.1["type"].to_string());
            out
        }

        fn answers(&self, status: u16) {
            *self.answer.lock().unwrap() = status;
        }
    }

    async fn sweep(db: &PgPool, vault: &TokenVault, client: Uuid) {
        let h: Hook = sqlx::query_as(
            "SELECT client_id, url, ciphertext, nonce, key_version, failures, set_at
             FROM oidc_webhooks WHERE client_id = $1",
        )
        .bind(client)
        .fetch_one(db)
        .await
        .unwrap();
        run(db, vault, &h, true).await.unwrap();
    }

    async fn new_state(db: &PgPool, n: u32, name: &str) -> (Uuid, String) {
        let slug = format!("hook-{name}-{n}");
        let id = sqlx::query_scalar(
            "INSERT INTO states (slug, name, priority) VALUES ($1, $1, $2) RETURNING id",
        )
        .bind(&slug)
        .bind((n % 1_000_000) as i32 + 1000)
        .fetch_one(db)
        .await
        .unwrap();
        (id, slug)
    }

    #[tokio::test]
    async fn an_app_hears_about_changes_once_and_about_the_end() {
        let Ok(url) = std::env::var("DATABASE_URL") else {
            assert!(
                std::env::var("CI").is_err(),
                "DATABASE_URL must be set in CI"
            );
            eprintln!("DATABASE_URL not set; skipping");
            return;
        };
        let _lock = crate::exclusive_db_test(&url).await;
        let db = PgPool::connect(&url).await.unwrap();
        sqlx::migrate!("../../migrations").run(&db).await.unwrap();
        let vault = TokenVault::from_env_str(
            "1:00000000000000000000000000000000000000000000000000000000000000aa",
        )
        .unwrap();
        let n = rand::random::<u32>();
        let (member, member_slug) = new_state(&db, n, "member").await;
        let (ally, _) = new_state(&db, n.wrapping_add(1), "ally").await;
        let account = |state: Uuid| {
            let db = db.clone();
            async move {
                sqlx::query_scalar::<_, Uuid>(
                    "INSERT INTO accounts (state_id) VALUES ($1) RETURNING id",
                )
                .bind(state)
                .fetch_one(&db)
                .await
                .unwrap()
            }
        };
        let pilot = account(member).await;
        let silent = account(member).await;
        let client: Uuid = sqlx::query_scalar(
            "INSERT INTO oidc_clients (client_id, name, kind, redirect_uris, allowed_scopes)
             VALUES ($1, 'Bridge', 'public', '{https://app.example.com/cb}', '{openid,groups}')
             RETURNING id",
        )
        .bind(format!("svc_hook{n}"))
        .fetch_one(&db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO oidc_client_rules (client_id, state_id) VALUES ($1, $2)")
            .bind(client)
            .bind(member)
            .execute(&db)
            .await
            .unwrap();
        // `silent` uses the app but never agreed to live updates.
        for (a, live) in [(pilot, true), (silent, false)] {
            sqlx::query(
                "INSERT INTO oidc_grants (account_id, client_id, scopes, live_updates)
                 VALUES ($1, $2, '{groups,openid}', $3)",
            )
            .bind(a)
            .bind(client)
            .bind(live)
            .execute(&db)
            .await
            .unwrap();
        }
        let (app, address) = App::listen().await;
        let secret = new_secret();
        let sealed = vault.encrypt(&secret, &aad(client)).unwrap();
        sqlx::query(
            "INSERT INTO oidc_webhooks (client_id, url, ciphertext, nonce, key_version)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(client)
        .bind(&address)
        .bind(sealed.ciphertext)
        .bind(sealed.nonce)
        .bind(sealed.key_version)
        .execute(&db)
        .await
        .unwrap();

        // Catching up: both messages for the pilot who agreed, none for the other.
        sweep(&db, &vault, client).await;
        let first = app.take(&secret);
        assert_eq!(first.len(), 2);
        assert_eq!(first[0].1["type"], "account.groups_changed");
        assert_eq!(first[1].1["type"], "account.state_changed");
        for (_, m) in &first {
            assert_eq!(m["data"]["sub"], pilot.to_string());
            assert_eq!(m["data"]["app_access"], true);
            assert_eq!(m["data"]["state"], member_slug);
        }
        sweep(&db, &vault, client).await;
        assert!(app.take(&secret).is_empty(), "nothing changed");

        // A group: one message. While the app is down it is kept, and keeps its id.
        let group: Uuid =
            sqlx::query_scalar("INSERT INTO groups (slug, name) VALUES ($1, $1) RETURNING id")
                .bind(format!("hook-group-{n}"))
                .fetch_one(&db)
                .await
                .unwrap();
        sqlx::query("INSERT INTO group_memberships (group_id, account_id) VALUES ($1, $2)")
            .bind(group)
            .bind(pilot)
            .execute(&db)
            .await
            .unwrap();
        app.answers(500);
        sweep(&db, &vault, client).await;
        let failed = app.take(&secret);
        assert_eq!(failed.len(), 1);
        let (error, failures, waits): (Option<String>, i32, bool) = sqlx::query_as(
            "SELECT last_error, failures, next_run_at > NOW() + INTERVAL '30 seconds'
             FROM oidc_webhooks WHERE client_id = $1",
        )
        .bind(client)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(error.as_deref(), Some("The app answered 500"));
        assert!(failures == 1 && waits);
        app.answers(200);
        sweep(&db, &vault, client).await;
        let retried = app.take(&secret);
        assert_eq!(retried.len(), 1);
        assert_eq!(retried[0].0, failed[0].0, "a retry keeps its id");
        assert_eq!(
            retried[0].1["data"]["groups"],
            json!([format!("hook-group-{n}")])
        );
        let error: Option<String> =
            sqlx::query_scalar("SELECT last_error FROM oidc_webhooks WHERE client_id = $1")
                .bind(client)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(error, None);

        // A State the app isn't open to: access ends, and the new State isn't told.
        sqlx::query("UPDATE accounts SET state_id = $2 WHERE id = $1")
            .bind(pilot)
            .bind(ally)
            .execute(&db)
            .await
            .unwrap();
        sweep(&db, &vault, client).await;
        let lost = app.take(&secret);
        assert_eq!(lost.len(), 2);
        for (_, m) in &lost {
            assert_eq!(m["data"]["app_access"], false);
            assert!(m["data"]["state"].is_null());
            assert_eq!(m["data"]["groups"], json!([]));
        }

        // Back in, then the account is deleted: the app is told once, and the row goes.
        sqlx::query("UPDATE accounts SET state_id = $2 WHERE id = $1")
            .bind(pilot)
            .bind(member)
            .execute(&db)
            .await
            .unwrap();
        sweep(&db, &vault, client).await;
        assert_eq!(app.take(&secret).len(), 2);
        sqlx::query("DELETE FROM accounts WHERE id = $1")
            .bind(pilot)
            .execute(&db)
            .await
            .unwrap();
        sweep(&db, &vault, client).await;
        assert!(
            app.take(&secret)
                .iter()
                .all(|(_, m)| m["data"]["app_access"] == false)
        );
        sweep(&db, &vault, client).await;
        assert!(app.take(&secret).is_empty());
        let left: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM oidc_webhook_seen WHERE client_id = $1")
                .bind(client)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(left, 0);

        // A disabled app, or one without the groups scope, isn't picked up at all.
        sqlx::query("UPDATE oidc_webhooks SET next_run_at = NOW() WHERE client_id = $1")
            .bind(client)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("UPDATE oidc_clients SET allowed_scopes = '{openid}' WHERE id = $1")
            .bind(client)
            .execute(&db)
            .await
            .unwrap();
        assert!(
            claim(&db)
                .await
                .unwrap()
                .iter()
                .all(|h| h.client_id != client)
        );
        sqlx::query("UPDATE oidc_clients SET allowed_scopes = '{openid,groups}' WHERE id = $1")
            .bind(client)
            .execute(&db)
            .await
            .unwrap();
        assert!(
            claim(&db)
                .await
                .unwrap()
                .iter()
                .any(|h| h.client_id == client)
        );
        assert!(
            claim(&db)
                .await
                .unwrap()
                .iter()
                .all(|h| h.client_id != client),
            "one run at a time"
        );

        sqlx::query("DELETE FROM oidc_clients WHERE id = $1")
            .bind(client)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("DELETE FROM accounts WHERE id = $1")
            .bind(silent)
            .execute(&db)
            .await
            .unwrap();
        for (table, id) in [("groups", group), ("states", member), ("states", ally)] {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "DELETE FROM {table} WHERE id = $1"
            )))
            .bind(id)
            .execute(&db)
            .await
            .unwrap();
        }
    }
}
