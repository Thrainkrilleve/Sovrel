// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The first superadmin, from the setup link that `init` shows.
//!
//! `init` writes a random `SOVREL_SETUP_TOKEN` to `.env` and shows
//! `PUBLIC_URL/sso/setup?token=…`. Opening that link leaves an encrypted cookie in this browser,
//! and the next EVE sign-in in it makes that account superadmin, but only while no account is
//! superadmin yet. The token is never compared as typed text in a log or a database row: the
//! cookie holds its SHA-256 and the claim compares digests. Once any account is superadmin the
//! link does nothing, and startup logs that the setting can be removed.
//!
//! First-sign-in-wins without a token would hand the install to whoever reaches a public tunnel
//! address first. The token is the proof that the person signing in also read `init`'s screen
//! (or the server's log).

use crate::AppState;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::Redirect,
};
use axum_extra::extract::cookie::{Cookie, PrivateCookieJar, SameSite};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::net::IpAddr;
use uuid::Uuid;

/// Set by GET /sso/setup, read by the EVE callback. Path /sso, so only those two see it.
pub(crate) const SETUP_COOKIE: &str = "sovrel_first_setup";
/// One advisory lock for every claim, so two sign-ins at once cannot both find no superadmin.
const CLAIM_LOCK: i64 = 7_240_101;
/// The setup cookie outlives a slow EVE sign-in, not a day.
const COOKIE_MINUTES: i64 = 30;

const MIN_LEN: usize = 32;
const MAX_LEN: usize = 128;

/// `SOVREL_SETUP_TOKEN`: empty or unset is no link. Anything else must be 32 to 128 letters,
/// digits, `-` or `_`, so it is safe in a URL and long enough not to be guessed.
pub fn parse_setup_token(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(value) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let ok_chars = value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !ok_chars || value.len() < MIN_LEN || value.len() > MAX_LEN {
        return Err(format!(
            "SOVREL_SETUP_TOKEN must be {MIN_LEN} to {MAX_LEN} letters, digits, '-' or '_'. \
             init writes one; or leave it empty and use `core-api superadmin grant`."
        ));
    }
    Ok(Some(value.to_string()))
}

fn digest(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// The link `init` shows, for the startup log.
pub fn setup_url(public_url: &str, token: &str) -> String {
    format!("{public_url}/sso/setup?token={token}")
}

pub(crate) async fn any_superadmin(db: &PgPool) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM accounts WHERE is_superadmin)")
        .fetch_one(db)
        .await
}

#[derive(Deserialize)]
pub(crate) struct SetupQuery {
    token: Option<String>,
}

fn setup_cookie_removal() -> Cookie<'static> {
    Cookie::build(SETUP_COOKIE).path("/sso").build()
}

/// GET /sso/setup?token=… — remembers the link in this browser, then sends it to sign in.
pub(crate) async fn open_link(
    State(state): State<AppState>,
    jar: PrivateCookieJar,
    Query(query): Query<SetupQuery>,
) -> Result<(PrivateCookieJar, Redirect), (StatusCode, String)> {
    let Some(expected) = state.config.setup_token.as_deref() else {
        return Ok((jar, Redirect::to("/")));
    };
    match any_superadmin(&state.db).await {
        Ok(true) => return Ok((jar.remove(setup_cookie_removal()), Redirect::to("/"))),
        Ok(false) => {}
        Err(e) => {
            tracing::error!(error = %e, "Could not check for a superadmin");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                "Could not open the setup link".into(),
            ));
        }
    }
    let given = query.token.unwrap_or_default();
    if digest(given.trim()) != digest(expected) {
        tracing::warn!("A setup link with the wrong token was opened");
        return Err((
            StatusCode::FORBIDDEN,
            "This setup link is not valid. Copy it again from init's screen, or from the \
             Sovrel log (docker compose logs sovrel)."
                .into(),
        ));
    }
    let cookie = Cookie::build((SETUP_COOKIE, digest(expected)))
        .path("/sso")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(state.config.is_https())
        .max_age(time::Duration::minutes(COOKIE_MINUTES))
        .build();
    Ok((jar.add(cookie), Redirect::to("/?setup=1")))
}

/// Called by the EVE callback after the session exists. Makes `account` superadmin when this
/// browser opened the setup link and no account is superadmin yet. Returns whether it did,
/// and the jar without the cookie.
pub(crate) async fn claim(
    state: &AppState,
    jar: PrivateCookieJar,
    account: Uuid,
    client_ip: Option<IpAddr>,
) -> (PrivateCookieJar, bool) {
    let Some(cookie) = jar.get(SETUP_COOKIE) else {
        return (jar, false);
    };
    let jar = jar.remove(setup_cookie_removal());
    let Some(expected) = state.config.setup_token.as_deref() else {
        return (jar, false);
    };
    if cookie.value() != digest(expected) {
        return (jar, false);
    }
    match grant_first(&state.db, account, client_ip).await {
        Ok(granted) => {
            if granted {
                tracing::info!(%account, "The setup link made this account superadmin");
            }
            (jar, granted)
        }
        Err(e) => {
            tracing::error!(error = %e, "The setup link could not grant superadmin");
            (jar, false)
        }
    }
}

/// Promotes `account` only if no account is superadmin, under one lock. Audited like the CLI,
/// with `"via": "setup_link"`.
pub(crate) async fn grant_first(
    db: &PgPool,
    account: Uuid,
    client_ip: Option<IpAddr>,
) -> Result<bool, sqlx::Error> {
    let mut tx = db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(CLAIM_LOCK)
        .execute(&mut *tx)
        .await?;
    let taken: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM accounts WHERE is_superadmin)")
            .fetch_one(&mut *tx)
            .await?;
    if taken {
        return Ok(false);
    }
    let updated =
        sqlx::query("UPDATE accounts SET is_superadmin = TRUE, updated_at = NOW() WHERE id = $1")
            .bind(account)
            .execute(&mut *tx)
            .await?
            .rows_affected();
    if updated != 1 {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO audit_logs (actor_account_id, action, target_type, target_id, metadata)
         VALUES (NULL, 'account.superadmin_granted', 'account', $1, $2)",
    )
    .bind(account.to_string())
    .bind(json!({ "via": "setup_link", "ip": client_ip.map(|ip| ip.to_string()) }))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

/// One line at startup that says how to make the first superadmin, or that the link is spent.
pub async fn log_status(db: &PgPool, public_url: &str, token: Option<&str>) {
    let taken = match any_superadmin(db).await {
        Ok(taken) => taken,
        Err(e) => {
            tracing::warn!(error = %e, "Could not check for a superadmin");
            return;
        }
    };
    match (taken, token) {
        (false, Some(token)) => tracing::info!(
            "No superadmin yet. Open this setup link and sign in with EVE to become superadmin: {}",
            setup_url(public_url, token)
        ),
        (false, None) => tracing::info!(
            "No superadmin yet. Sign in with EVE, then run on the server: \
             docker compose exec sovrel core-api superadmin grant \"Your Main Name\""
        ),
        (true, Some(_)) => tracing::info!(
            "A superadmin exists, so the setup link no longer does anything. \
             SOVREL_SETUP_TOKEN can be removed from .env."
        ),
        (true, None) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_token_parsing() {
        assert_eq!(parse_setup_token(None), Ok(None));
        assert_eq!(parse_setup_token(Some("  ")), Ok(None));
        let good = "a".repeat(43);
        assert_eq!(parse_setup_token(Some(&good)), Ok(Some(good.clone())));
        assert!(parse_setup_token(Some("short")).is_err());
        assert!(parse_setup_token(Some(&format!("{}!", "a".repeat(40)))).is_err());
        assert!(parse_setup_token(Some(&"a".repeat(129))).is_err());
    }

    #[test]
    fn setup_url_shape() {
        assert_eq!(
            setup_url("https://auth.example.com", "abc"),
            "https://auth.example.com/sso/setup?token=abc"
        );
    }

    async fn db() -> Option<PgPool> {
        let url = std::env::var("DATABASE_URL").ok()?;
        let pool = PgPool::connect(&url).await.expect("connect DATABASE_URL");
        sqlx::migrate!("../../migrations")
            .run(&pool)
            .await
            .expect("apply migrations");
        Some(pool)
    }

    #[tokio::test]
    async fn only_the_first_claim_wins() {
        let Some(db) = db().await else {
            eprintln!("DATABASE_URL not set; skipping");
            return;
        };
        // Other tests may leave superadmins behind; this one needs none.
        let _guard = crate::exclusive_db_test(&std::env::var("DATABASE_URL").unwrap()).await;
        let existing: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM accounts WHERE is_superadmin")
            .fetch_all(&db)
            .await
            .unwrap();
        sqlx::query("UPDATE accounts SET is_superadmin = FALSE WHERE id = ANY($1)")
            .bind(&existing)
            .execute(&db)
            .await
            .unwrap();
        let mut accounts = Vec::new();
        for _ in 0..2 {
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO accounts (is_superadmin) VALUES (FALSE) RETURNING id",
            )
            .fetch_one(&db)
            .await
            .unwrap();
            accounts.push(id);
        }
        let (a, b) = tokio::join!(
            grant_first(&db, accounts[0], None),
            grant_first(&db, accounts[1], None)
        );
        let (a, b) = (a.unwrap(), b.unwrap());
        assert!(a ^ b, "exactly one claim wins");
        let winners: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM accounts WHERE id = ANY($1) AND is_superadmin",
        )
        .bind(&accounts)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(winners, 1);
        // A later claim does nothing once a superadmin exists.
        let late: Uuid =
            sqlx::query_scalar("INSERT INTO accounts (is_superadmin) VALUES (FALSE) RETURNING id")
                .fetch_one(&db)
                .await
                .unwrap();
        assert!(!grant_first(&db, late, None).await.unwrap());
        accounts.push(late);
        for id in &accounts {
            let _ = sqlx::query("DELETE FROM audit_logs WHERE target_id = $1")
                .bind(id.to_string())
                .execute(&db)
                .await;
            let _ = sqlx::query("DELETE FROM accounts WHERE id = $1")
                .bind(id)
                .execute(&db)
                .await;
        }
        sqlx::query("UPDATE accounts SET is_superadmin = TRUE WHERE id = ANY($1)")
            .bind(&existing)
            .execute(&db)
            .await
            .unwrap();
    }
}
