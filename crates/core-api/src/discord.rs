// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Discord sync.
//!
//! **Linking** (`/discord/link` → Discord OAuth2 → `/discord/callback`): the pilot authorizes
//! `identify guilds.join`; Sovrel stores their Discord user ID on the account and adds them to the
//! server with their roles. The OAuth access token is used once and never stored.
//!
//! **Role sync** ([`sync_account`], run as a job): a linked member gets the Discord role of their
//! State and of every group they're in. Only *managed* roles (those configured on some State or
//! group) are added or removed; every other role on the member is left alone. Optionally the
//! member's server nickname is set to their main character's name.
//!
//! Jobs are queued whenever State, group membership or role settings change ([`queue_sync`],
//! [`resync_everyone`]), and a sweep re-checks every linked account hourly so manual changes in
//! Discord are corrected.

use crate::{
    AppState,
    admin::{self, AdminError, Tx, audit, db_error},
    client_ip::ClientIp,
    config::DiscordConfig,
    session::{self, CurrentAccount},
};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::Redirect,
    routing::{get, post},
};
use axum_extra::extract::cookie::{Cookie, PrivateCookieJar, SameSite};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::Rng;
use reqwest::{Method, RequestBuilder, Response};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap},
    sync::Mutex,
    time::{Duration, Instant},
};
use uuid::Uuid;

const AUTHORIZE_URL: &str = "https://discord.com/oauth2/authorize";
const STATE_COOKIE: &str = "sovrel_discord_link";
/// Queue for one account's sync. Payload: `{"account_id": "..."}`.
pub const SYNC_QUEUE: &str = "discord.sync_account";
/// Hourly re-check of linked accounts.
pub const SWEEP_QUEUE: &str = "discord.sync_sweep";
const RESYNC_AFTER_SECS: f64 = 3600.0;
const SWEEP_LIMIT: i64 = 200;
/// Discord nicknames are at most 32 characters.
const MAX_NICK: usize = 32;
/// How long a refused nickname is left alone. Discord will refuse the same way until the
/// server owner changes or the bot's role moves, so a sweep must not PATCH it every hour.
const NICK_SKIP_FOR: Duration = Duration::from_secs(24 * 3600);
/// How often one account's avatar is re-read from Discord while the Services page is open.
const AVATAR_REFRESH_FOR: Duration = Duration::from_secs(10 * 60);

/// Routes under `/discord` (browser redirects).
pub fn oauth_router() -> Router<AppState> {
    Router::new()
        .route("/link", post(start_link))
        .route("/callback", get(callback))
}

/// Routes under `/api/v1`.
pub fn api_router(state: &AppState) -> Router<AppState> {
    let gated = crate::rbac::require_perm(
        state,
        &[admin::PERMISSION],
        Router::new().route("/admin/discord", get(admin_overview)),
    );
    Router::new()
        .route("/discord", get(status))
        .route("/discord/unlink", post(unlink))
        .route("/discord/sync", post(request_sync))
        .merge(gated)
}

fn config(state: &AppState) -> Result<&DiscordConfig, AdminError> {
    state.config.discord.as_ref().ok_or((
        StatusCode::SERVICE_UNAVAILABLE,
        "Discord isn't set up on this Sovrel".into(),
    ))
}

// ---------------------------------------------------------------------------
// Discord REST with rate-limit handling
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct RateLimited {
    retry_after: f64,
}

/// Sends a request, waiting out short 429s (Discord's per-route buckets). Longer waits are
/// returned as errors so the job is retried later instead of blocking the worker.
async fn send(build: impl Fn() -> RequestBuilder) -> Result<Response, String> {
    for _ in 0..3 {
        let res = build()
            .send()
            .await
            .map_err(|e| format!("Could not reach Discord: {e}"))?;
        if res.status() != StatusCode::TOO_MANY_REQUESTS {
            return Ok(res);
        }
        let wait = res
            .json::<RateLimited>()
            .await
            .map(|r| r.retry_after)
            .unwrap_or(1.0);
        if !(0.0..=10.0).contains(&wait) {
            return Err(format!("Discord rate limit: retry in {wait:.0}s"));
        }
        tokio::time::sleep(Duration::from_secs_f64(wait + 0.1)).await;
    }
    Err("Discord kept rate-limiting the request".into())
}

fn bot(state: &AppState, cfg: &DiscordConfig, method: Method, path: &str) -> RequestBuilder {
    state
        .http
        .request(method, cfg.api(path))
        .header("Authorization", format!("Bot {}", cfg.bot_token))
}

/// Discord's error message for a failed call, e.g. "Missing Permissions".
async fn discord_error(res: Response) -> String {
    let status = res.status();
    let body = res.text().await.unwrap_or_default();
    discord_error_text(status.as_u16(), &body)
}

fn discord_error_text(status: u16, body: &str) -> String {
    let message = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(str::to_owned));
    match message {
        Some(m) => format!("Discord said {status}: {m}"),
        None => format!("Discord returned {status}"),
    }
}

/// CDN URL for a Discord user avatar.
///
/// A hash is `https://cdn.discordapp.com/avatars/{id}/{hash}.png`, or `.gif` when the hash
/// starts with `a_` (an animated avatar). No hash means the default avatar. Discord's new
/// username system picks that picture with `(user_id >> 22) % 6`, not the old discriminator.
pub fn avatar_url(user_id: i64, avatar: Option<&str>) -> String {
    let id = user_id as u64;
    match avatar.map(str::trim).filter(|h| !h.is_empty()) {
        Some(hash) => {
            let ext = if hash.starts_with("a_") { "gif" } else { "png" };
            format!("https://cdn.discordapp.com/avatars/{id}/{hash}.{ext}?size=128")
        }
        None => {
            let index = default_avatar_index(id);
            format!("https://cdn.discordapp.com/embed/avatars/{index}.png")
        }
    }
}

/// Default-avatar index for a user on Discord's new username system.
fn default_avatar_index(user_id: u64) -> u64 {
    (user_id >> 22) % 6
}

/// Why a nickname change must not be sent. `nick:owner` and `nick:hierarchy` are stable
/// codes the web app translates. Discord never lets a bot rename the server owner, and it
/// also refuses when the member's highest role is at or above the bot's highest role.
pub fn nick_block(
    member_id: &str,
    owner_id: &str,
    member_roles: &[String],
    role_position: &std::collections::HashMap<String, i64>,
    bot_top: i64,
) -> Option<&'static str> {
    if !owner_id.is_empty() && member_id == owner_id {
        return Some("nick:owner");
    }
    let member_top = member_roles
        .iter()
        .filter_map(|id| role_position.get(id).copied())
        .max()
        .unwrap_or(0);
    if member_top >= bot_top {
        Some("nick:hierarchy")
    } else {
        None
    }
}

/// A nickname PATCH that Discord refused with missing permissions. The caller has already
/// ruled out the server owner, so what is left is the role order (or the bot missing
/// Manage Nicknames, which is the same fix: the bot's role).
pub fn nick_refusal(status: u16, body: &str) -> Option<&'static str> {
    let code = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("code").and_then(|c| c.as_i64()));
    if status == 403 || code == Some(50013) {
        Some("nick:hierarchy")
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Linking
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct LinkState {
    state: String,
    account_id: Uuid,
}

fn random_url_safe(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

fn state_cookie_removal() -> Cookie<'static> {
    Cookie::build(STATE_COOKIE).path("/discord").build()
}

/// POST /discord/link — sends the signed-in pilot to Discord's consent screen.
///
/// A GET would start the flow from a cross-site navigation that still carries the session
/// cookie. The response is a redirect to `https://discord.com`. Chrome applies `form-action`
/// to that hop, so the content security policy has to name that host. The state cookie is
/// `SameSite=Lax` (and `Secure` when `PUBLIC_URL` is https): the return from Discord is a
/// top-level GET, and `SameSite=Strict` would drop the cookie, so the callback would look
/// like the link had expired.
async fn start_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    account: Option<CurrentAccount>,
    jar: PrivateCookieJar,
) -> Result<(PrivateCookieJar, Redirect), AdminError> {
    session::require_same_origin(&headers, &state.config.public_origin())?;
    let cfg = config(&state)?;
    // The local admin account can't hold a Discord link.
    let account = account.filter(|a| !a.local);
    let Some(account) = account else {
        return Ok((jar, Redirect::to("/")));
    };
    let csrf = random_url_safe(24);
    let payload = serde_json::to_string(&LinkState {
        state: csrf.clone(),
        account_id: account.account_id,
    })
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not start linking".to_string(),
        )
    })?;
    let cookie = Cookie::build((STATE_COOKIE, payload))
        .path("/discord")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(state.config.is_https())
        .max_age(time::Duration::minutes(10))
        .build();
    let mut url = url::Url::parse(AUTHORIZE_URL).expect("valid URL");
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &cfg.client_id)
        .append_pair("redirect_uri", &state.config.discord_callback_url())
        .append_pair("scope", "identify guilds.join")
        .append_pair("state", &csrf)
        .append_pair("prompt", "none");
    Ok((jar.add(cookie), Redirect::to(url.as_str())))
}

#[derive(Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
}

#[derive(Deserialize)]
struct DiscordUser {
    id: String,
    username: String,
    global_name: Option<String>,
    avatar: Option<String>,
}

/// Where the pilot lands after linking, with an outcome the Services page explains.
fn back(outcome: &str) -> Redirect {
    Redirect::to(&format!("/services?discord={outcome}"))
}

/// GET /discord/callback — Discord sends the pilot back here.
async fn callback(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    account: Option<CurrentAccount>,
    jar: PrivateCookieJar,
    Query(q): Query<CallbackQuery>,
) -> Result<(PrivateCookieJar, Redirect), AdminError> {
    let account = account.filter(|a| !a.local);
    let cfg = config(&state)?.clone();
    let saved: Option<LinkState> = jar
        .get(STATE_COOKIE)
        .and_then(|c| serde_json::from_str(c.value()).ok());
    let jar = jar.remove(state_cookie_removal());

    if q.error.is_some() {
        return Ok((jar, back("cancelled")));
    }
    let (Some(code), Some(returned), Some(saved), Some(account)) =
        (q.code, q.state, saved, account)
    else {
        return Ok((jar, back("expired")));
    };
    // The link must finish in the same browser session, for the same account, that started it.
    if saved.state != returned || saved.account_id != account.account_id {
        return Err((
            StatusCode::FORBIDDEN,
            "Discord link check failed; try again".into(),
        ));
    }

    let outcome = match link_account(&state, &cfg, &account, ip, &code).await {
        Ok(outcome) => outcome,
        Err(e) => {
            tracing::warn!(error = %e, account = %account.account_id, "Discord link failed");
            "failed"
        }
    };
    Ok((jar, back(outcome)))
}

async fn link_account(
    state: &AppState,
    cfg: &DiscordConfig,
    account: &CurrentAccount,
    ip: Option<std::net::IpAddr>,
    code: &str,
) -> Result<&'static str, String> {
    let res = send(|| {
        state
            .http
            .post(cfg.api("/oauth2/token"))
            .basic_auth(&cfg.client_id, Some(&cfg.client_secret))
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", &state.config.discord_callback_url()),
            ])
    })
    .await?;
    if !res.status().is_success() {
        return Err(discord_error(res).await);
    }
    let token: TokenResponse = res.json().await.map_err(|e| e.to_string())?;

    let res = send(|| {
        state
            .http
            .get(cfg.api("/users/@me"))
            .bearer_auth(&token.access_token)
    })
    .await?;
    if !res.status().is_success() {
        return Err(discord_error(res).await);
    }
    let user: DiscordUser = res.json().await.map_err(|e| e.to_string())?;
    let discord_id: i64 = user
        .id
        .parse()
        .map_err(|_| "bad Discord user ID".to_string())?;
    let display = user
        .global_name
        .clone()
        .unwrap_or_else(|| user.username.clone());

    let mut tx = state.db.begin().await.map_err(|e| e.to_string())?;
    let owner: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM accounts WHERE discord_id = $1 FOR UPDATE")
            .bind(discord_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
    if owner.is_some_and(|o| o != account.account_id) {
        return Ok("taken");
    }
    sqlx::query(
        "UPDATE accounts SET discord_id = $2, discord_username = $3, discord_avatar = $4,
                discord_linked_at = NOW(), discord_synced_at = NULL, discord_sync_error = NULL,
                updated_at = NOW()
         WHERE id = $1",
    )
    .bind(account.account_id)
    .bind(discord_id)
    .bind(&display)
    .bind(&user.avatar)
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;
    audit(
        &mut tx,
        account.account_id,
        ip,
        "discord.linked",
        "account",
        account.account_id,
        serde_json::json!({ "discord_id": user.id, "username": user.username }),
    )
    .await
    .map_err(|(_, m)| m)?;
    tx.commit().await.map_err(|e| e.to_string())?;

    // Add them to the server (no-op if they're already in it), with roles and nickname, using
    // the one-time access token. Existing members get their roles from the sync below.
    let plan = plan_for(&state.db, account.account_id)
        .await
        .map_err(|e| e.to_string())?;
    let mut body = serde_json::json!({
        "access_token": token.access_token,
        "roles": plan.wanted.iter().map(|r| r.to_string()).collect::<Vec<_>>(),
    });
    if let (true, Some(nick)) = (cfg.set_nicknames, &plan.nick) {
        body["nick"] = serde_json::Value::String(nick.clone());
    }
    let path = format!("/guilds/{}/members/{}", cfg.guild_id, discord_id);
    let res = send(|| bot(state, cfg, Method::PUT, &path).json(&body)).await?;
    let joined = match res.status().as_u16() {
        201 => true,
        204 => false,
        _ => {
            let why = discord_error(res).await;
            record(
                &state.db,
                account.account_id,
                None,
                Some(&format!("Could not add you to the server: {why}")),
            )
            .await;
            return Ok("linked_not_joined");
        }
    };
    if joined {
        record(&state.db, account.account_id, Some(true), None).await;
    }
    queue_sync_now(&state.db, account.account_id).await;
    Ok(if joined { "joined" } else { "linked" })
}

/// Records sync status on the account (best effort; only used for display).
async fn record(db: &sqlx::PgPool, account: Uuid, in_guild: Option<bool>, error: Option<&str>) {
    let r = sqlx::query(
        "UPDATE accounts SET discord_in_guild = COALESCE($2, discord_in_guild),
                discord_sync_error = $3,
                discord_synced_at = CASE WHEN $3::text IS NULL THEN NOW() ELSE discord_synced_at END
         WHERE id = $1",
    )
    .bind(account)
    .bind(in_guild)
    .bind(error)
    .execute(db)
    .await;
    if let Err(e) = r {
        tracing::warn!(error = %e, "Could not record Discord sync status");
    }
}

// ---------------------------------------------------------------------------
// Status / unlink / manual sync (signed-in pilot)
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct StatusResponse {
    enabled: bool,
    linked: Option<LinkedView>,
}

#[derive(Serialize)]
struct LinkedView {
    discord_id: String,
    username: Option<String>,
    avatar_url: Option<String>,
    linked_at: Option<chrono::DateTime<chrono::Utc>>,
    synced_at: Option<chrono::DateTime<chrono::Utc>>,
    in_guild: Option<bool>,
    sync_error: Option<String>,
}

#[derive(sqlx::FromRow)]
struct LinkedRow {
    discord_id: i64,
    username: Option<String>,
    avatar: Option<String>,
    linked_at: Option<chrono::DateTime<chrono::Utc>>,
    synced_at: Option<chrono::DateTime<chrono::Utc>>,
    in_guild: Option<bool>,
    sync_error: Option<String>,
}

pub async fn status(
    State(state): State<AppState>,
    account: CurrentAccount,
) -> Result<Json<StatusResponse>, AdminError> {
    let mut row: Option<LinkedRow> = sqlx::query_as(
        "SELECT discord_id, discord_username AS username, discord_avatar AS avatar,
                discord_linked_at AS linked_at, discord_synced_at AS synced_at,
                discord_in_guild AS in_guild, discord_sync_error AS sync_error
         FROM accounts WHERE id = $1 AND discord_id IS NOT NULL",
    )
    .bind(account.account_id)
    .fetch_optional(&state.db)
    .await
    .map_err(db_error)?;
    if let Some(row) = row.as_mut()
        && state.config.discord.is_some()
        && claim_avatar_refresh(row.discord_id, Instant::now())
        && let Ok(Some((username, avatar))) = tokio::time::timeout(
            Duration::from_secs(3),
            refresh_discord_profile(&state, row.discord_id),
        )
        .await
    {
        row.username = username;
        row.avatar = avatar;
    }
    let linked = row.map(|row| LinkedView {
        avatar_url: Some(avatar_url(row.discord_id, row.avatar.as_deref())),
        discord_id: row.discord_id.to_string(),
        username: row.username,
        linked_at: row.linked_at,
        synced_at: row.synced_at,
        in_guild: row.in_guild,
        sync_error: row.sync_error,
    });
    Ok(Json(StatusResponse {
        enabled: state.config.discord.is_some(),
        linked,
    }))
}

/// Reads the member from Discord and stores the current username and avatar hash.
/// `None` when Discord can't be asked; the stored row is left as it is.
async fn refresh_discord_profile(
    state: &AppState,
    discord_id: i64,
) -> Option<(Option<String>, Option<String>)> {
    let cfg = state.config.discord.as_ref()?;
    let path = format!("/guilds/{}/members/{discord_id}", cfg.guild_id);
    let res = send(|| bot(state, cfg, Method::GET, &path)).await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    let member: Member = res.json().await.ok()?;
    let user = member.user?;
    let username = user
        .global_name
        .clone()
        .filter(|n| !n.is_empty())
        .or(user.username.filter(|n| !n.is_empty()));
    let saved = sqlx::query(
        "UPDATE accounts SET discord_avatar = $2,
                discord_username = COALESCE($3, discord_username)
         WHERE discord_id = $1",
    )
    .bind(discord_id)
    .bind(&user.avatar)
    .bind(&username)
    .execute(&state.db)
    .await;
    if let Err(e) = saved {
        tracing::warn!(error = %e, "Could not store the Discord avatar");
    }
    Some((username, user.avatar))
}

pub async fn unlink(
    State(state): State<AppState>,
    account: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
) -> Result<StatusCode, AdminError> {
    session::require_same_origin(&headers, &state.config.public_origin())?;
    let discord_id: Option<i64> =
        sqlx::query_scalar("SELECT discord_id FROM accounts WHERE id = $1")
            .bind(account.account_id)
            .fetch_one(&state.db)
            .await
            .map_err(db_error)?;
    let Some(discord_id) = discord_id else {
        return Err(admin::bad("No Discord account is linked"));
    };
    // Take away the roles Sovrel gave (best effort: they may have left the server already).
    if let Some(cfg) = &state.config.discord
        && let Err(e) = apply(&state, cfg, discord_id, &BTreeSet::new(), None).await
    {
        tracing::warn!(error = %e, "Could not remove Discord roles while unlinking");
    }
    let mut tx = state.db.begin().await.map_err(db_error)?;
    sqlx::query(
        "UPDATE accounts SET discord_id = NULL, discord_nick = NULL, discord_username = NULL,
                discord_avatar = NULL, discord_linked_at = NULL, discord_synced_at = NULL,
                discord_in_guild = NULL, discord_sync_error = NULL, updated_at = NOW()
         WHERE id = $1",
    )
    .bind(account.account_id)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        account.account_id,
        ip,
        "discord.unlinked",
        "account",
        account.account_id,
        serde_json::json!({ "discord_id": discord_id.to_string() }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Takes the roles Sovrel gave away from an account's linked Discord user, before the account
/// is deleted or merged into another. Best effort: they may have left the server already.
pub async fn strip_roles(state: &AppState, account: Uuid) {
    if state.config.discord.is_none() {
        return;
    }
    let discord_id: Option<i64> =
        sqlx::query_scalar("SELECT discord_id FROM accounts WHERE id = $1")
            .bind(account)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
            .flatten();
    if let Some(discord_id) = discord_id {
        strip_user(state, discord_id).await;
    }
}

/// Removes Sovrel's roles from one Discord user, for an account already gone (a merge reads
/// the ID first, then strips once the merge has committed).
pub async fn strip_user(state: &AppState, discord_id: i64) {
    let Some(cfg) = &state.config.discord else {
        return;
    };
    if let Err(e) = apply(state, cfg, discord_id, &BTreeSet::new(), None).await {
        tracing::warn!(error = %e, "Could not remove Discord roles from a removed account");
    }
}

/// POST /api/v1/discord/sync — "Sync now" on the Services page.
pub async fn request_sync(
    State(state): State<AppState>,
    account: CurrentAccount,
    headers: HeaderMap,
) -> Result<StatusCode, AdminError> {
    session::require_same_origin(&headers, &state.config.public_origin())?;
    config(&state)?;
    queue_sync_now(&state.db, account.account_id).await;
    Ok(StatusCode::ACCEPTED)
}

// ---------------------------------------------------------------------------
// Admin: the server's roles, for the role pickers
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct AdminOverview {
    enabled: bool,
    guild_name: Option<String>,
    roles: Vec<RoleView>,
    error: Option<String>,
    /// Link to add the bot to the server with the permissions it needs.
    invite_url: Option<String>,
}

#[derive(Serialize)]
struct RoleView {
    id: String,
    name: String,
    color: u32,
    position: i64,
    /// False for roles the bot can't hand out (above its own role, or managed by an integration).
    assignable: bool,
}

#[derive(Deserialize)]
struct GuildRole {
    id: String,
    name: String,
    color: u32,
    position: i64,
    #[serde(default)]
    managed: bool,
    #[serde(default)]
    mentionable: bool,
}

/// A server role a message can ping.
#[derive(Serialize)]
pub struct PingRole {
    pub id: String,
    pub name: String,
    pub color: u32,
    /// Anyone may mention it. Otherwise a webhook's ping only notifies when the channel lets
    /// it mention all roles.
    pub mentionable: bool,
}

/// The server's roles that can be pinged (all but @everyone and roles managed by an
/// integration), highest first. `None` when Discord isn't set up on this Sovrel.
pub async fn ping_roles(state: &AppState) -> Option<Result<Vec<PingRole>, String>> {
    let cfg = state.config.discord.clone()?;
    let res = match send(|| {
        bot(
            state,
            &cfg,
            Method::GET,
            &format!("/guilds/{}/roles", cfg.guild_id),
        )
    })
    .await
    {
        Ok(res) => res,
        Err(e) => return Some(Err(e)),
    };
    if !res.status().is_success() {
        return Some(Err(discord_error(res).await));
    }
    let roles: Vec<GuildRole> = match res.json().await {
        Ok(r) => r,
        Err(e) => return Some(Err(format!("Discord's role list didn't read: {e}"))),
    };
    Some(Ok(pingable(roles, cfg.guild_id)))
}

fn pingable(mut roles: Vec<GuildRole>, guild_id: u64) -> Vec<PingRole> {
    let everyone = guild_id.to_string();
    roles.retain(|r| r.id != everyone && !r.managed);
    roles.sort_by_key(|r| std::cmp::Reverse(r.position));
    roles
        .into_iter()
        .map(|r| PingRole {
            id: r.id,
            name: r.name,
            color: r.color,
            mentionable: r.mentionable,
        })
        .collect()
}

#[derive(Deserialize)]
struct Guild {
    name: String,
}

#[derive(Deserialize)]
struct MemberUser {
    username: Option<String>,
    global_name: Option<String>,
    avatar: Option<String>,
}

#[derive(Deserialize)]
struct Member {
    roles: Vec<String>,
    nick: Option<String>,
    #[serde(default)]
    user: Option<MemberUser>,
}

#[derive(Deserialize)]
struct GuildFactsBody {
    owner_id: String,
}

/// Guild owner and role positions, reused across a sweep.
struct GuildFacts {
    owner_id: String,
    positions: HashMap<String, i64>,
    bot_top: i64,
    at: Instant,
}

fn nick_skip() -> &'static Mutex<HashMap<i64, (&'static str, Instant)>> {
    static SKIP: std::sync::OnceLock<Mutex<HashMap<i64, (&'static str, Instant)>>> =
        std::sync::OnceLock::new();
    SKIP.get_or_init(Mutex::default)
}

fn avatar_refresh() -> &'static Mutex<HashMap<i64, Instant>> {
    static SEEN: std::sync::OnceLock<Mutex<HashMap<i64, Instant>>> = std::sync::OnceLock::new();
    SEEN.get_or_init(Mutex::default)
}

fn guild_facts_slot() -> &'static Mutex<Option<GuildFacts>> {
    static FACTS: std::sync::OnceLock<Mutex<Option<GuildFacts>>> = std::sync::OnceLock::new();
    FACTS.get_or_init(Mutex::default)
}

/// A nickname refusal remembered for this process. `None` when it is time to try again.
fn nick_skipped(discord_id: i64, now: Instant) -> Option<&'static str> {
    let guard = nick_skip().lock().unwrap_or_else(|e| e.into_inner());
    let (code, until) = guard.get(&discord_id)?;
    if now < *until { Some(*code) } else { None }
}

fn remember_nick_skip(discord_id: i64, code: &'static str, now: Instant) {
    let mut guard = nick_skip().lock().unwrap_or_else(|e| e.into_inner());
    guard.insert(discord_id, (code, now + NICK_SKIP_FOR));
}

fn claim_avatar_refresh(discord_id: i64, now: Instant) -> bool {
    let mut guard = avatar_refresh().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(at) = guard.get(&discord_id)
        && now.duration_since(*at) < AVATAR_REFRESH_FOR
    {
        return false;
    }
    guard.insert(discord_id, now);
    true
}

/// Manage Roles + Manage Nicknames + Create Instant Invite (needed to add members).
const BOT_PERMISSIONS: u64 = (1 << 28) | (1 << 27) | 1;

pub async fn admin_overview(
    State(state): State<AppState>,
    account: CurrentAccount,
) -> Result<Json<AdminOverview>, AdminError> {
    account
        .require(admin::PERMISSION)
        .map_err(|(s, m)| (s, m.to_string()))?;
    let Some(cfg) = state.config.discord.clone() else {
        return Ok(Json(AdminOverview {
            enabled: false,
            guild_name: None,
            roles: vec![],
            error: None,
            invite_url: None,
        }));
    };
    let invite_url = Some(format!(
        "https://discord.com/oauth2/authorize?client_id={}&scope=bot&permissions={BOT_PERMISSIONS}&guild_id={}&disable_guild_select=true",
        cfg.client_id, cfg.guild_id
    ));
    let fail = |error: String| AdminOverview {
        enabled: true,
        guild_name: None,
        roles: vec![],
        error: Some(error),
        invite_url: invite_url.clone(),
    };

    let res = send(|| {
        bot(
            &state,
            &cfg,
            Method::GET,
            &format!("/guilds/{}", cfg.guild_id),
        )
    })
    .await
    .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
    if !res.status().is_success() {
        let why = discord_error(res).await;
        return Ok(Json(fail(format!(
            "The bot can't see the server ({why}). Check DISCORD_GUILD_ID and that the bot was invited."
        ))));
    }
    let guild: Guild = res
        .json()
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;

    let res = send(|| {
        bot(
            &state,
            &cfg,
            Method::GET,
            &format!("/guilds/{}/roles", cfg.guild_id),
        )
    })
    .await
    .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
    if !res.status().is_success() {
        return Ok(Json(fail(discord_error(res).await)));
    }
    let roles: Vec<GuildRole> = res
        .json()
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;

    // The bot can assign roles below its own highest role.
    let res = send(|| {
        bot(
            &state,
            &cfg,
            Method::GET,
            &format!("/guilds/{}/members/{}", cfg.guild_id, cfg.client_id),
        )
    })
    .await
    .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
    let bot_roles: Vec<String> = if res.status().is_success() {
        res.json::<Member>()
            .await
            .map(|m| m.roles)
            .unwrap_or_default()
    } else {
        vec![]
    };
    let top = roles
        .iter()
        .filter(|r| bot_roles.contains(&r.id))
        .map(|r| r.position)
        .max()
        .unwrap_or(0);

    let guild_id = cfg.guild_id.to_string();
    let mut out: Vec<RoleView> = roles
        .into_iter()
        .filter(|r| r.id != guild_id) // @everyone
        .map(|r| RoleView {
            assignable: !r.managed && r.position < top,
            id: r.id,
            name: r.name,
            color: r.color,
            position: r.position,
        })
        .collect();
    out.sort_by_key(|r| std::cmp::Reverse(r.position));
    let error = (!out.iter().any(|r| r.assignable)).then(|| {
        "The bot can't assign any role yet. In Server Settings → Roles, drag the bot's role above the roles Sovrel should manage.".to_string()
    });
    Ok(Json(AdminOverview {
        enabled: true,
        guild_name: Some(guild.name),
        roles: out,
        error,
        invite_url,
    }))
}

// ---------------------------------------------------------------------------
// Sync
// ---------------------------------------------------------------------------

/// What an account's Discord member should look like.
struct Plan {
    discord_id: Option<i64>,
    /// Managed roles the member should have.
    wanted: BTreeSet<u64>,
    nick: Option<String>,
}

async fn plan_for(db: &sqlx::PgPool, account: Uuid) -> Result<Plan, sqlx::Error> {
    let row: Option<(Option<i64>, bool)> =
        sqlx::query_as("SELECT discord_id, is_active FROM accounts WHERE id = $1")
            .bind(account)
            .fetch_optional(db)
            .await?;
    let (discord_id, active) = row.unwrap_or((None, false));
    // A suspended (inactive) account keeps its groups for when it is lifted, but no roles.
    let wanted: Vec<i64> = if !active {
        Vec::new()
    } else {
        sqlx::query_scalar(
            "SELECT s.discord_role_id FROM accounts a JOIN states s ON s.id = a.state_id
         WHERE a.id = $1 AND s.discord_role_id IS NOT NULL
         UNION
         SELECT g.discord_role_id FROM group_memberships m JOIN groups g ON g.id = m.group_id
         WHERE m.account_id = $1 AND g.discord_role_id IS NOT NULL",
        )
        .bind(account)
        .fetch_all(db)
        .await?
    };
    let nick: Option<String> = sqlx::query_scalar(
        "SELECT character_name FROM characters WHERE account_id = $1 AND is_main",
    )
    .bind(account)
    .fetch_optional(db)
    .await?;
    Ok(Plan {
        discord_id,
        wanted: wanted.into_iter().map(|r| r as u64).collect(),
        nick: nick.map(|n| n.chars().take(MAX_NICK).collect()),
    })
}

/// The member's new role list: unmanaged roles kept as they are, managed roles set to `wanted`.
/// `None` when nothing changes.
fn next_roles(
    current: &[u64],
    managed: &BTreeSet<u64>,
    wanted: &BTreeSet<u64>,
) -> Option<Vec<u64>> {
    let mut next: BTreeSet<u64> = current
        .iter()
        .copied()
        .filter(|r| !managed.contains(r))
        .collect();
    next.extend(wanted.iter().copied().filter(|r| managed.contains(r)));
    let now: BTreeSet<u64> = current.iter().copied().collect();
    (next != now).then(|| next.into_iter().collect())
}

/// Outcome of applying a plan to one member.
#[derive(Debug, Default)]
pub struct Applied {
    pub in_guild: bool,
    pub added: Vec<u64>,
    pub removed: Vec<u64>,
    /// Non-fatal problem, e.g. the nickname couldn't be set (server owner, role hierarchy).
    pub warning: Option<String>,
}

/// Brings one member's managed roles (and nickname) in line. `wanted` empty and `nick` `None`
/// strips every managed role (used when unlinking).
async fn apply(
    state: &AppState,
    cfg: &DiscordConfig,
    discord_id: i64,
    wanted: &BTreeSet<u64>,
    nick: Option<&str>,
) -> Result<Applied, String> {
    let managed = plan_managed(&state.db).await.map_err(|e| e.to_string())?;
    let path = format!("/guilds/{}/members/{}", cfg.guild_id, discord_id);
    let res = send(|| bot(state, cfg, Method::GET, &path)).await?;
    if res.status() == StatusCode::NOT_FOUND {
        return Ok(Applied::default());
    }
    if !res.status().is_success() {
        return Err(discord_error(res).await);
    }
    let member: Member = res.json().await.map_err(|e| e.to_string())?;
    store_member_profile(&state.db, discord_id, &member).await;
    let current: Vec<u64> = member.roles.iter().filter_map(|r| r.parse().ok()).collect();
    let mut applied = Applied {
        in_guild: true,
        ..Default::default()
    };

    if let Some(next) = next_roles(&current, &managed, wanted) {
        let body =
            serde_json::json!({ "roles": next.iter().map(u64::to_string).collect::<Vec<_>>() });
        let res = send(|| bot(state, cfg, Method::PATCH, &path).json(&body)).await?;
        if !res.status().is_success() {
            return Err(format!(
                "{} (is the bot's role above every role Sovrel manages?)",
                discord_error(res).await
            ));
        }
        applied.added = next
            .iter()
            .copied()
            .filter(|r| !current.contains(r))
            .collect();
        applied.removed = current
            .iter()
            .copied()
            .filter(|r| !next.contains(r))
            .collect();
    }

    if cfg.set_nicknames
        && let Some(nick) = nick
        && member.nick.as_deref() != Some(nick)
    {
        applied.warning = set_nick(state, cfg, discord_id, &member.roles, nick, &path).await;
    }
    Ok(applied)
}

/// Stores the avatar hash and display name from a member object Discord already returned.
async fn store_member_profile(db: &sqlx::PgPool, discord_id: i64, member: &Member) {
    let Some(user) = &member.user else {
        return;
    };
    let username = user
        .global_name
        .clone()
        .filter(|n| !n.is_empty())
        .or_else(|| user.username.clone().filter(|n| !n.is_empty()));
    let saved = sqlx::query(
        "UPDATE accounts SET discord_avatar = $2,
                discord_username = COALESCE($3, discord_username)
         WHERE discord_id = $1",
    )
    .bind(discord_id)
    .bind(&user.avatar)
    .bind(&username)
    .execute(db)
    .await;
    if let Err(e) = saved {
        tracing::warn!(error = %e, "Could not store the Discord avatar");
    }
}

/// Sets the nickname, or returns a stable code when Discord will not allow it.
/// A known refusal is not sent again for a day.
async fn set_nick(
    state: &AppState,
    cfg: &DiscordConfig,
    discord_id: i64,
    member_roles: &[String],
    nick: &str,
    path: &str,
) -> Option<String> {
    let now = Instant::now();
    if let Some(code) = nick_skipped(discord_id, now) {
        return Some(code.to_string());
    }
    if let Some(facts) = guild_facts(state, cfg).await
        && let Some(code) = nick_block(
            &discord_id.to_string(),
            &facts.owner_id,
            member_roles,
            &facts.positions,
            facts.bot_top,
        )
    {
        remember_nick_skip(discord_id, code, now);
        return Some(code.to_string());
    }
    let body = serde_json::json!({ "nick": nick });
    let res = match send(|| bot(state, cfg, Method::PATCH, path).json(&body)).await {
        Ok(res) => res,
        Err(e) => return Some(format!("Nickname not set: {e}")),
    };
    if res.status().is_success() {
        return None;
    }
    let status = res.status().as_u16();
    let body = res.text().await.unwrap_or_default();
    if let Some(code) = nick_refusal(status, &body) {
        remember_nick_skip(discord_id, code, now);
        return Some(code.to_string());
    }
    Some(format!(
        "Nickname not set: {}",
        discord_error_text(status, &body)
    ))
}

/// Owner id and role positions. Cached for a few minutes so a sweep does not ask once per member.
/// `None` when Discord can't be asked; the nickname is then tried once.
async fn guild_facts(state: &AppState, cfg: &DiscordConfig) -> Option<GuildFacts> {
    {
        let guard = guild_facts_slot().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(facts) = guard.as_ref()
            && facts.at.elapsed() < Duration::from_secs(10 * 60)
        {
            return Some(GuildFacts {
                owner_id: facts.owner_id.clone(),
                positions: facts.positions.clone(),
                bot_top: facts.bot_top,
                at: facts.at,
            });
        }
    }
    let guild = send(|| {
        bot(
            state,
            cfg,
            Method::GET,
            &format!("/guilds/{}", cfg.guild_id),
        )
    })
    .await
    .ok()?;
    if !guild.status().is_success() {
        return None;
    }
    let owner: GuildFactsBody = guild.json().await.ok()?;
    let roles_res = send(|| {
        bot(
            state,
            cfg,
            Method::GET,
            &format!("/guilds/{}/roles", cfg.guild_id),
        )
    })
    .await
    .ok()?;
    if !roles_res.status().is_success() {
        return None;
    }
    let roles: Vec<GuildRole> = roles_res.json().await.ok()?;
    let bot_res = send(|| {
        bot(
            state,
            cfg,
            Method::GET,
            &format!("/guilds/{}/members/{}", cfg.guild_id, cfg.client_id),
        )
    })
    .await
    .ok()?;
    let bot_roles: Vec<String> = if bot_res.status().is_success() {
        bot_res
            .json::<Member>()
            .await
            .map(|m| m.roles)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let positions: HashMap<String, i64> =
        roles.iter().map(|r| (r.id.clone(), r.position)).collect();
    let bot_top = bot_roles
        .iter()
        .filter_map(|id| positions.get(id).copied())
        .max()
        .unwrap_or(0);
    let facts = GuildFacts {
        owner_id: owner.owner_id,
        positions,
        bot_top,
        at: Instant::now(),
    };
    if let Ok(mut slot) = guild_facts_slot().lock() {
        *slot = Some(GuildFacts {
            owner_id: facts.owner_id.clone(),
            positions: facts.positions.clone(),
            bot_top: facts.bot_top,
            at: facts.at,
        });
    }
    Some(facts)
}

/// Every role Sovrel manages: the ones configured on any State or group, plus recently
/// unmapped ones (still stripped from members, never given).
async fn plan_managed(db: &sqlx::PgPool) -> Result<BTreeSet<u64>, sqlx::Error> {
    let managed: Vec<i64> = sqlx::query_scalar(
        "SELECT discord_role_id FROM states WHERE discord_role_id IS NOT NULL
         UNION SELECT discord_role_id FROM groups WHERE discord_role_id IS NOT NULL
         UNION SELECT role_id FROM discord_retired_roles",
    )
    .fetch_all(db)
    .await?;
    Ok(managed.into_iter().map(|r| r as u64).collect())
}

/// Syncs one account's Discord member. Unlinked accounts (and Discord being off) are a no-op.
/// An ascended account is also a no-op: Sovrel leaves their Discord roles untouched, and an
/// admin changes those roles in Discord if they want to.
pub async fn sync_account(state: &AppState, account: Uuid) -> Result<(), String> {
    let Some(cfg) = &state.config.discord else {
        return Ok(());
    };
    if crate::memorial::account_is_ascended(&state.db, account)
        .await
        .map_err(|e| e.to_string())?
    {
        return Ok(());
    }
    let plan = plan_for(&state.db, account)
        .await
        .map_err(|e| e.to_string())?;
    let Some(discord_id) = plan.discord_id else {
        return Ok(());
    };
    match apply(state, cfg, discord_id, &plan.wanted, plan.nick.as_deref()).await {
        Ok(a) if !a.in_guild => {
            record(
                &state.db,
                account,
                Some(false),
                Some("Not in the Discord server. Link again to join it."),
            )
            .await;
            Ok(())
        }
        Ok(a) => {
            if !a.added.is_empty() || !a.removed.is_empty() {
                let r = sqlx::query(
                    "INSERT INTO audit_logs (action, target_type, target_id, metadata)
                     VALUES ('discord.roles_synced', 'account', $1, $2)",
                )
                .bind(account.to_string())
                .bind(serde_json::json!({
                    "added": a.added.iter().map(u64::to_string).collect::<Vec<_>>(),
                    "removed": a.removed.iter().map(u64::to_string).collect::<Vec<_>>(),
                }))
                .execute(&state.db)
                .await;
                if let Err(e) = r {
                    tracing::warn!(error = %e, "Could not audit Discord role sync");
                }
            }
            sqlx::query(
                "UPDATE accounts SET discord_in_guild = TRUE, discord_synced_at = NOW(),
                        discord_sync_error = $2, discord_nick = COALESCE($3, discord_nick)
                 WHERE id = $1",
            )
            .bind(account)
            .bind(&a.warning)
            .bind(
                plan.nick
                    .as_deref()
                    .filter(|_| a.warning.is_none() && cfg.set_nicknames),
            )
            .execute(&state.db)
            .await
            .map_err(|e| e.to_string())?;
            Ok(())
        }
        Err(e) => {
            record(&state.db, account, None, Some(&e)).await;
            Err(e)
        }
    }
}

#[derive(Debug, Default)]
pub struct SweepReport {
    pub synced: usize,
    pub failed: usize,
}

/// Re-syncs linked accounts not synced in the last hour (or flagged by [`resync_everyone`]).
pub async fn sweep(state: &AppState) -> Result<SweepReport, String> {
    if state.config.discord.is_none() {
        return Ok(SweepReport::default());
    }
    let due: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM accounts
         WHERE discord_id IS NOT NULL
           -- Ascended pilots keep the roles they have. Sovrel does not sync them.
           AND NOT EXISTS (SELECT 1 FROM memorials m WHERE m.account_id = accounts.id)
           AND (discord_synced_at IS NULL OR discord_synced_at < NOW() - make_interval(secs => $1))
         ORDER BY discord_synced_at NULLS FIRST
         LIMIT $2",
    )
    .bind(RESYNC_AFTER_SECS)
    .bind(SWEEP_LIMIT)
    .fetch_all(&state.db)
    .await
    .map_err(|e| e.to_string())?;
    let mut report = SweepReport::default();
    for account in due {
        match sync_account(state, account).await {
            Ok(()) => report.synced += 1,
            Err(e) => {
                report.failed += 1;
                tracing::warn!(%account, error = %e, "Discord sync failed");
            }
        }
    }
    // A retired role has done its job once every linked account was synced after it retired.
    sqlx::query(
        "DELETE FROM discord_retired_roles r
         WHERE NOT EXISTS (SELECT 1 FROM accounts a
                           WHERE a.discord_id IS NOT NULL
                             AND NOT EXISTS (SELECT 1 FROM memorials m WHERE m.account_id = a.id)
                             AND (a.discord_synced_at IS NULL OR a.discord_synced_at < r.retired_at))",
    )
    .execute(&state.db)
    .await
    .map_err(|e| e.to_string())?;
    if report.failed > 0 && report.synced == 0 {
        return Err(format!("all {} Discord syncs failed", report.failed));
    }
    Ok(report)
}

// ---------------------------------------------------------------------------
// Queueing
// ---------------------------------------------------------------------------

const QUEUE_SQL: &str = "INSERT INTO background_jobs (queue, priority, payload, max_attempts)
     SELECT $1, 'standard', jsonb_build_object('account_id', $2::text), 5
     WHERE EXISTS (SELECT 1 FROM accounts WHERE id = $2 AND discord_id IS NOT NULL)
       AND NOT EXISTS (SELECT 1 FROM memorials m WHERE m.account_id = $2)
       AND NOT EXISTS (SELECT 1 FROM background_jobs
                       WHERE queue = $1 AND payload->>'account_id' = $2::text
                         AND failed_at IS NULL AND locked_at IS NULL)";

/// Queues a sync of `account` inside `tx` (so it only happens if the change commits).
/// Does nothing for accounts without a linked Discord user.
pub async fn queue_sync(tx: &mut Tx<'_>, account: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(QUEUE_SQL)
        .bind(SYNC_QUEUE)
        .bind(account)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn queue_sync_now(db: &sqlx::PgPool, account: Uuid) {
    if let Err(e) = sqlx::query(QUEUE_SQL)
        .bind(SYNC_QUEUE)
        .bind(account)
        .execute(db)
        .await
    {
        tracing::warn!(error = %e, "Could not queue Discord sync");
    }
}

/// A role stops being mapped (its State or group was deleted, or got another role): strip it
/// from everyone, then re-sync.
pub async fn retire_role(tx: &mut Tx<'_>, role: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO discord_retired_roles (role_id) VALUES ($1)
         ON CONFLICT (role_id) DO UPDATE SET retired_at = NOW()",
    )
    .bind(role)
    .execute(&mut **tx)
    .await?;
    resync_everyone(tx).await
}

/// After role settings change: mark every linked account as due and queue the sweep.
pub async fn resync_everyone(tx: &mut Tx<'_>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE accounts SET discord_synced_at = NULL WHERE discord_id IS NOT NULL")
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO background_jobs (queue, priority, payload, max_attempts)
         SELECT $1, 'standard', '{}'::jsonb, 3
         WHERE NOT EXISTS (SELECT 1 FROM background_jobs
                           WHERE queue = $1 AND failed_at IS NULL AND locked_at IS NULL)",
    )
    .bind(SWEEP_QUEUE)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::time::Instant;

    fn set(v: &[u64]) -> BTreeSet<u64> {
        v.iter().copied().collect()
    }

    #[test]
    fn ping_roles_leave_out_everyone_and_integrations() {
        let role = |id: &str, position: i64, managed: bool| GuildRole {
            id: id.into(),
            name: format!("r{id}"),
            color: 0,
            position,
            managed,
            mentionable: false,
        };
        let out = pingable(
            vec![
                role("7", 0, false),
                role("1", 1, false),
                role("2", 3, true),
                role("3", 2, false),
            ],
            7,
        );
        assert_eq!(
            out.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["3", "1"]
        );
    }

    #[test]
    fn only_managed_roles_change() {
        let managed = set(&[10, 20, 30]);
        // Has unmanaged 1 and managed 10; should have 20.
        assert_eq!(
            next_roles(&[1, 10], &managed, &set(&[20])),
            Some(vec![1, 20])
        );
        // Already right: no call.
        assert_eq!(next_roles(&[1, 20], &managed, &set(&[20])), None);
        // Unlink: strip managed, keep the rest.
        assert_eq!(next_roles(&[1, 10, 30], &managed, &set(&[])), Some(vec![1]));
        // A wanted role that isn't managed (stale config) is never added.
        assert_eq!(next_roles(&[1], &managed, &set(&[99])), None);
    }

    #[test]
    fn avatar_url_handles_animation_and_the_default() {
        // Placeholder snowflake. (id >> 22) % 6 is the new-username default index.
        let id = 80_351_110_224_678_912_i64;
        assert_eq!(default_avatar_index(id as u64), (id as u64 >> 22) % 6);
        assert_eq!(
            avatar_url(id, None),
            format!(
                "https://cdn.discordapp.com/embed/avatars/{}.png",
                default_avatar_index(id as u64)
            )
        );
        assert_eq!(
            avatar_url(id, Some("abc123")),
            format!("https://cdn.discordapp.com/avatars/{id}/abc123.png?size=128")
        );
        assert_eq!(
            avatar_url(id, Some("a_deadbeef")),
            format!("https://cdn.discordapp.com/avatars/{id}/a_deadbeef.gif?size=128")
        );
        assert_eq!(
            avatar_url(id, Some("  ")),
            avatar_url(id, None),
            "a blank hash is the default avatar, not a broken URL"
        );
    }

    #[test]
    fn nickname_is_not_attempted_for_the_owner_or_a_higher_role() {
        let mut positions = HashMap::new();
        positions.insert("everyone".into(), 0);
        positions.insert("member".into(), 5);
        positions.insert("bot".into(), 3);
        assert_eq!(
            nick_block("100", "100", &["member".into()], &positions, 10),
            Some("nick:owner")
        );
        assert_eq!(
            nick_block("200", "100", &["member".into()], &positions, 3),
            Some("nick:hierarchy")
        );
        assert_eq!(
            nick_block("200", "100", &["everyone".into()], &positions, 3),
            None
        );
        assert_eq!(
            nick_refusal(403, r#"{"message":"Missing Permissions","code":50013}"#),
            Some("nick:hierarchy")
        );
        assert_eq!(nick_refusal(500, "nope"), None);
        let now = Instant::now();
        remember_nick_skip(100, "nick:owner", now);
        assert_eq!(nick_skipped(100, now), Some("nick:owner"));
        assert_eq!(
            nick_skipped(100, now + NICK_SKIP_FOR + Duration::from_secs(1)),
            None
        );
    }
}

/// Link start and callback over HTTP. Skipped unless `DATABASE_URL` is set.
/// Names, the public origin, and the Discord ids are placeholders.
#[cfg(test)]
mod link_flow {
    use super::{STATE_COOKIE, SYNC_QUEUE, oauth_router};
    use crate::AppState;
    use crate::config::{AppConfig, DiscordConfig};
    use crate::session::{self, SESSION_COOKIE_NAME};
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use axum::response::{IntoResponse, Response};
    use axum_extra::extract::cookie::SameSite;
    use std::collections::HashMap;
    use std::net::Ipv4Addr;
    use std::sync::{Arc, atomic::AtomicBool};
    use std::time::Duration;
    use tower::ServiceExt;
    use uuid::Uuid;

    const PUBLIC_URL: &str = "https://sovrel.example.com";

    fn discord_cfg(api_base: String) -> DiscordConfig {
        DiscordConfig {
            client_id: "placeholder-app".into(),
            client_secret: "placeholder-secret".into(),
            bot_token: "placeholder-bot".into(),
            guild_id: 4242,
            set_nicknames: true,
            api_base,
        }
    }

    fn test_state(db: sqlx::PgPool, api_base: String) -> AppState {
        let http = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("http client");
        let vault = Arc::new(
            crate::vault::TokenVault::from_env_str(
                "1:00000000000000000000000000000000000000000000000000000000000000aa",
            )
            .unwrap(),
        );
        let config = Arc::new(AppConfig {
            bind_addr: "127.0.0.1:8080".into(),
            listen: vec![crate::listen::Listen::legacy("127.0.0.1:8080")],
            public_url: PUBLIC_URL.into(),
            source_url: "https://example.com/src".into(),
            database_url: "postgres://unused".into(),
            database_migrate_url: None,
            dev_single_role: false,
            eve_client_id: "eve-client".into(),
            eve_client_secret: None,
            vault_master_keys: "1:00".into(),
            setup_token: None,
            trust_cloudflare_ips: false,
            trusted_proxies: vec!["127.0.0.1/32".into()],
            cf_header_peers: vec![],
            hsts_include_subdomains: false,
            consent_policy_version: "2".into(),
            discord: Some(discord_cfg(api_base)),
            affiliation_interval_mins: 60,
            tunnel_external: false,
            tunnel_origin: None,
            tunnel_metrics_url: None,
            oidc_authorize_per_minute: 30,
            oidc_token_per_minute: 30,
            oidc_token_ip_per_minute: 30,
            oidc_jwks_per_minute: 30,
            eve_revoke_url: "http://eve.test/revoke".into(),
            telemetry_url: None,
            site_operator: None,
            site_contact: None,
            update_check: false,
        });
        let limiter = esi_engine::rate_limit::RateLimitTracker::default();
        AppState {
            names: esi_engine::names::NameResolver::new(http.clone(), db.clone(), limiter.clone()),
            esi: esi_engine::client::EsiClient::new(db.clone(), "Sovrel-test", None)
                .unwrap()
                .with_limiter(limiter.clone()),
            esi_limiter: limiter,
            lookup_throttle: Arc::new(crate::throttle::AccountThrottle::new(10)),
            sign_in_throttle: Arc::new(crate::throttle::OptionalIpThrottle::new(10)),
            oidc_authorize_throttle: Arc::new(crate::throttle::OptionalIpThrottle::new(10)),
            oidc_token_throttle: Arc::new(crate::throttle::Throttle::new(10)),
            oidc_token_ip_throttle: Arc::new(crate::throttle::OptionalIpThrottle::new(10)),
            oidc_jwks_throttle: Arc::new(crate::throttle::OptionalIpThrottle::new(10)),
            oidc_userinfo_throttle: Arc::new(crate::throttle::OptionalIpThrottle::new(10)),
            mail_read_throttle: Arc::new(crate::throttle::AccountThrottle::new(10)),
            esi_loan_cache: Arc::new(crate::oidc::LoanCache::default()),
            token_cache: Arc::default(),
            db,
            config,
            vault: Arc::clone(&vault),
            http,
            proxy_trust: Arc::new(
                crate::client_ip::ProxyTrust::new(&["127.0.0.1/32".into()], false, &[]).unwrap(),
            ),
            jwks: Arc::new(crate::sso::JwksCache::new()),
            cookie_key: axum_extra::extract::cookie::Key::from(
                &vault.derive_subkey("cookie-private")[..],
            ),
            maintenance: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Stand-in for Discord's token, user, and guild-member endpoints.
    async fn fake_discord(user_id: String) -> String {
        let app = Router::new().fallback(move |req: axum::extract::Request| {
            let user_id = user_id.clone();
            async move {
                let path = req.uri().path().to_string();
                let method = req.method().clone();
                if method == axum::http::Method::POST && path == "/oauth2/token" {
                    return axum::Json(serde_json::json!({
                        "access_token": "placeholder-user-token"
                    }))
                    .into_response();
                }
                if method == axum::http::Method::GET && path == "/users/@me" {
                    return axum::Json(serde_json::json!({
                        "id": user_id,
                        "username": "linked-pilot",
                        "global_name": "Linked Pilot",
                        "avatar": null
                    }))
                    .into_response();
                }
                if method == axum::http::Method::PUT
                    && path.starts_with("/guilds/")
                    && path.contains("/members/")
                {
                    return StatusCode::CREATED.into_response();
                }
                (StatusCode::NOT_FOUND, path).into_response()
            }
        });
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("bind placeholder Discord API");
        let port = listener.local_addr().expect("port").port();
        tokio::spawn(async move {
            axum::serve(listener, app)
                .await
                .expect("placeholder Discord API");
        });
        let addr = (Ipv4Addr::LOCALHOST, port);
        for _ in 0..50 {
            if tokio::net::TcpStream::connect(addr).await.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        format!("http://{addr}:{port}", addr = Ipv4Addr::LOCALHOST)
    }

    fn app(state: AppState) -> Router {
        Router::new()
            .nest("/discord", oauth_router())
            .with_state(state)
    }

    async fn send(
        app: &Router,
        method: &str,
        uri: &str,
        origin: Option<&str>,
        cookie: Option<&str>,
    ) -> Response {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(origin) = origin {
            builder = builder.header(header::ORIGIN, origin);
        }
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        app.clone()
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    fn location(res: &Response) -> String {
        res.headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string()
    }

    fn set_cookie(res: &Response, name: &str) -> Option<String> {
        let prefix = format!("{name}=");
        res.headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find(|v| v.starts_with(&prefix))
            .map(str::to_string)
    }

    fn cookie_pair(header_value: &str) -> String {
        header_value.split(';').next().unwrap().to_string()
    }

    fn query(url: &str) -> HashMap<String, String> {
        url::Url::parse(url)
            .unwrap()
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect()
    }

    async fn insert_account(db: &sqlx::PgPool) -> Uuid {
        sqlx::query_scalar("INSERT INTO accounts DEFAULT VALUES RETURNING id")
            .fetch_one(db)
            .await
            .unwrap()
    }

    async fn linked_id(db: &sqlx::PgPool, account: Uuid) -> Option<i64> {
        sqlx::query_scalar("SELECT discord_id FROM accounts WHERE id = $1")
            .bind(account)
            .fetch_one(db)
            .await
            .unwrap()
    }

    /// Far below a Discord snowflake, and different for every account row.
    fn synthetic_discord_id(account: Uuid) -> i64 {
        10_000_000_000 + (account.as_u128() % 1_000_000_000) as i64
    }

    #[tokio::test]
    async fn link_start_and_callback() {
        let Some(url) = std::env::var("DATABASE_URL").ok() else {
            eprintln!("DATABASE_URL not set; skipping");
            return;
        };
        let _lock = crate::exclusive_db_test(&url).await;
        let db = sqlx::PgPool::connect(&url)
            .await
            .expect("connect DATABASE_URL");
        sqlx::migrate!("../../migrations")
            .run(&db)
            .await
            .expect("apply migrations");

        let account = insert_account(&db).await;
        let other = insert_account(&db).await;
        let user_id = synthetic_discord_id(account);
        let api_base = fake_discord(user_id.to_string()).await;
        let state = test_state(db.clone(), api_base);
        let redirect_uri = state.config.discord_callback_url();
        assert_eq!(
            redirect_uri,
            format!("{PUBLIC_URL}/discord/callback"),
            "redirect_uri is PUBLIC_URL plus the callback path"
        );
        let app = app(state);

        let session = session::create_session(&db, account, true).await.unwrap();
        assert_eq!(session.name(), SESSION_COOKIE_NAME);
        assert_eq!(session.same_site(), Some(SameSite::Lax));
        assert_eq!(session.secure(), Some(true));
        assert_eq!(session.http_only(), Some(true));
        let session_pair = format!("{}={}", session.name(), session.value());
        let other_session = session::create_session(&db, other, true).await.unwrap();
        let other_pair = format!("{}={}", other_session.name(), other_session.value());

        let denied = send(&app, "POST", "/discord/link", None, Some(&session_pair)).await;
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
        assert!(set_cookie(&denied, STATE_COOKIE).is_none());

        let foreign = send(
            &app,
            "POST",
            "/discord/link",
            Some("https://evil.example"),
            Some(&session_pair),
        )
        .await;
        assert_eq!(foreign.status(), StatusCode::FORBIDDEN);
        assert!(set_cookie(&foreign, STATE_COOKIE).is_none());

        let anon = send(&app, "POST", "/discord/link", Some(PUBLIC_URL), None).await;
        assert_eq!(anon.status(), StatusCode::SEE_OTHER);
        assert_eq!(location(&anon), "/");
        assert!(set_cookie(&anon, STATE_COOKIE).is_none());

        let get_link = send(
            &app,
            "GET",
            "/discord/link",
            Some(PUBLIC_URL),
            Some(&session_pair),
        )
        .await;
        assert_eq!(get_link.status(), StatusCode::METHOD_NOT_ALLOWED);

        let started = send(
            &app,
            "POST",
            "/discord/link",
            Some(PUBLIC_URL),
            Some(&session_pair),
        )
        .await;
        assert_eq!(started.status(), StatusCode::SEE_OTHER);
        let authorize = location(&started);
        let parsed = url::Url::parse(&authorize).unwrap();
        assert_eq!(parsed.scheme(), "https");
        assert_eq!(parsed.host_str(), Some("discord.com"));
        assert_eq!(parsed.path(), "/oauth2/authorize");
        let q = query(&authorize);
        assert_eq!(q.get("response_type").map(String::as_str), Some("code"));
        assert_eq!(
            q.get("client_id").map(String::as_str),
            Some("placeholder-app")
        );
        assert_eq!(
            q.get("redirect_uri").map(String::as_str),
            Some(redirect_uri.as_str())
        );
        assert_eq!(
            q.get("scope").map(String::as_str),
            Some("identify guilds.join")
        );
        let oauth_state = q.get("state").cloned().expect("state");
        assert!(!oauth_state.is_empty());
        let link_header = set_cookie(&started, STATE_COOKIE).expect("state cookie");
        assert!(link_header.contains("HttpOnly"), "{link_header}");
        assert!(link_header.contains("SameSite=Lax"), "{link_header}");
        assert!(!link_header.contains("SameSite=Strict"), "{link_header}");
        assert!(!link_header.contains("SameSite=None"), "{link_header}");
        assert!(link_header.contains("Secure"), "{link_header}");
        assert!(link_header.contains("Path=/discord"), "{link_header}");
        let link_pair = cookie_pair(&link_header);
        let both = format!("{session_pair}; {link_pair}");

        let bad_state = send(
            &app,
            "GET",
            "/discord/callback?code=placeholder-code&state=not-the-state",
            None,
            Some(&both),
        )
        .await;
        assert_eq!(bad_state.status(), StatusCode::FORBIDDEN);
        assert!(linked_id(&db, account).await.is_none());

        let swapped = format!("{other_pair}; {link_pair}");
        let wrong_account = send(
            &app,
            "GET",
            &format!("/discord/callback?code=placeholder-code&state={oauth_state}"),
            None,
            Some(&swapped),
        )
        .await;
        assert_eq!(wrong_account.status(), StatusCode::FORBIDDEN);
        assert!(linked_id(&db, account).await.is_none());
        assert!(linked_id(&db, other).await.is_none());

        sqlx::query(
            "UPDATE sessions SET last_seen_at = NOW() - INTERVAL '13 hours' WHERE account_id = $1",
        )
        .bind(account)
        .execute(&db)
        .await
        .unwrap();
        let idle = send(
            &app,
            "GET",
            &format!("/discord/callback?code=placeholder-code&state={oauth_state}"),
            None,
            Some(&both),
        )
        .await;
        assert_eq!(idle.status(), StatusCode::SEE_OTHER);
        assert_eq!(location(&idle), "/services?discord=expired");
        assert!(linked_id(&db, account).await.is_none());

        sqlx::query("UPDATE sessions SET last_seen_at = NOW() WHERE account_id = $1")
            .bind(account)
            .execute(&db)
            .await
            .unwrap();
        let started = send(
            &app,
            "POST",
            "/discord/link",
            Some(PUBLIC_URL),
            Some(&session_pair),
        )
        .await;
        assert_eq!(started.status(), StatusCode::SEE_OTHER);
        let oauth_state = query(&location(&started))
            .get("state")
            .cloned()
            .expect("state");
        let link_pair = cookie_pair(&set_cookie(&started, STATE_COOKIE).unwrap());
        // The pilot can spend time on Discord's page. Inside the 12-hour idle window the
        // session cookie (SameSite=Lax) still finishes the link.
        sqlx::query(
            "UPDATE sessions SET last_seen_at = NOW() - INTERVAL '1 hour' WHERE account_id = $1",
        )
        .bind(account)
        .execute(&db)
        .await
        .unwrap();
        let done = send(
            &app,
            "GET",
            &format!("/discord/callback?code=placeholder-code&state={oauth_state}"),
            None,
            Some(&format!("{session_pair}; {link_pair}")),
        )
        .await;
        assert_eq!(done.status(), StatusCode::SEE_OTHER, "{}", location(&done));
        assert_eq!(location(&done), "/services?discord=joined");
        assert_eq!(linked_id(&db, account).await, Some(user_id));
        let username: Option<String> =
            sqlx::query_scalar("SELECT discord_username FROM accounts WHERE id = $1")
                .bind(account)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(username.as_deref(), Some("Linked Pilot"));
        let audits: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_logs WHERE action = 'discord.linked' AND target_id = $1",
        )
        .bind(account.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(audits, 1);
        let jobs: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM background_jobs WHERE queue = $1 AND payload->>'account_id' = $2",
        )
        .bind(SYNC_QUEUE)
        .bind(account.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(jobs, 1);

        sqlx::query("DELETE FROM background_jobs WHERE payload->>'account_id' = ANY($1)")
            .bind(vec![account.to_string(), other.to_string()])
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("DELETE FROM accounts WHERE id = ANY($1)")
            .bind(vec![account, other])
            .execute(&db)
            .await
            .unwrap();
    }
}
