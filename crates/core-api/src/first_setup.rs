// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The first superadmin, from the setup link that `init` shows.
//!
//! `init` writes a random `SOVREL_SETUP_TOKEN` to `.env` and shows
//! `PUBLIC_URL/sso/setup?token=…`. Opening that link leaves an encrypted cookie holding the
//! token's SHA-256 in this browser's sign-in state. When EVE sends the browser back, the
//! callback compares it (in constant time) and makes that account superadmin, in the same
//! transaction that records the link as spent. One link makes one superadmin, ever. While any
//! account is superadmin, or once the link is spent, it does nothing, and startup logs that
//! the setting can be removed. The token can end up in browser history and proxy logs; being
//! single-use is what keeps that safe.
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
/// system_config row written when the link makes a superadmin. Its unique key is the lock.
const SPENT_KEY: &str = "setup.link_spent";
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
    match closed(&state.db).await {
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
    if !same(&digest(given.trim()), &digest(expected)) {
        tracing::warn!("A setup link with the wrong token was opened");
        return Err((
            StatusCode::FORBIDDEN,
            format!(
                "This setup link is not valid. Copy it again from the screen setup showed, or \
                 from {}.",
                crate::install::kind().hint(crate::install::Hint::SovrelLog)
            ),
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
    let expected = digest(expected);
    if !same(cookie.value(), &expected) {
        return (jar, false);
    }
    match grant_first(&state.db, &expected, account, client_ip).await {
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

/// Promotes `account` when `token_digest` has not been spent and no account is superadmin.
/// The row that marks the token spent is inserted first, in the same transaction as the
/// grant: a second sign-in with the same link waits on that unique key and then finds it
/// taken, so two browsers can't both become superadmin. Audited like the CLI, with
/// `"via": "setup_link"`.
pub(crate) async fn grant_first(
    db: &PgPool,
    token_digest: &str,
    account: Uuid,
    client_ip: Option<IpAddr>,
) -> Result<bool, sqlx::Error> {
    let mut tx = db.begin().await?;
    let spent = sqlx::query(
        "INSERT INTO system_config (key, value, updated_at) VALUES ($1, $2, NOW())
         ON CONFLICT (key) DO NOTHING",
    )
    .bind(SPENT_KEY)
    .bind(json!({ "digest": token_digest, "account": account }))
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if spent != 1 {
        return Ok(false);
    }
    let taken: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM accounts WHERE is_superadmin)")
            .fetch_one(&mut *tx)
            .await?;
    if taken {
        // Rolls back the spent row: the link was never used.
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

/// Whether a setup link was already used on this install. One link makes one superadmin,
/// ever: removing every superadmin later does not reopen it.
pub(crate) async fn spent(db: &PgPool) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM system_config WHERE key = $1)")
        .bind(SPENT_KEY)
        .fetch_one(db)
        .await
}

/// Whether the setup link does nothing any more: it was used, or a superadmin exists.
pub(crate) async fn closed(db: &PgPool) -> Result<bool, sqlx::Error> {
    Ok(any_superadmin(db).await? || spent(db).await?)
}

/// Compares two digests in constant time.
pub(crate) fn same(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/// One line at startup that says how to make the first superadmin, or that the link is spent.
pub async fn log_status(db: &PgPool, public_url: &str, token: Option<&str>) {
    let taken = match closed(db).await {
        Ok(t) => t,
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
            "No superadmin yet. Sign in with EVE, then run on the server: {}",
            crate::install::kind().hint(crate::install::Hint::SuperadminGrant)
        ),
        (true, Some(_)) => tracing::info!(
            "The setup link was used or a superadmin exists, so the link no longer does \
             anything. SOVREL_SETUP_TOKEN can be removed from .env."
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

    #[test]
    fn constant_time_compare() {
        assert!(same("abc", "abc"));
        assert!(!same("abc", "abd"));
        assert!(!same("abc", "abcd"));
    }

    #[tokio::test]
    async fn one_link_makes_one_superadmin() {
        let Some(db) = db().await else {
            eprintln!("DATABASE_URL not set; skipping");
            return;
        };
        // Other tests may leave superadmins behind; this one needs none. A test that makes one
        // takes the same lock.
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
        let old_spent: Option<serde_json::Value> =
            sqlx::query_scalar("DELETE FROM system_config WHERE key = $1 RETURNING value")
                .bind(SPENT_KEY)
                .fetch_optional(&db)
                .await
                .unwrap();
        let mut accounts = Vec::new();
        for _ in 0..3 {
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO accounts (is_superadmin) VALUES (FALSE) RETURNING id",
            )
            .fetch_one(&db)
            .await
            .unwrap();
            accounts.push(id);
        }
        let token = digest("test-token");
        let (a, b) = tokio::join!(
            grant_first(&db, &token, accounts[0], None),
            grant_first(&db, &token, accounts[1], None)
        );
        let (a, b) = (a.unwrap(), b.unwrap());
        assert!(a ^ b, "exactly one claim wins, not {a} and {b}");
        assert!(spent(&db).await.unwrap());
        // Spent stays spent, even with no superadmin left.
        sqlx::query("UPDATE accounts SET is_superadmin = FALSE WHERE id = ANY($1)")
            .bind(&accounts)
            .execute(&db)
            .await
            .unwrap();
        assert!(!grant_first(&db, &token, accounts[2], None).await.unwrap());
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
        sqlx::query("DELETE FROM system_config WHERE key = $1")
            .bind(SPENT_KEY)
            .execute(&db)
            .await
            .unwrap();
        if let Some(value) = old_spent {
            sqlx::query("INSERT INTO system_config (key, value) VALUES ($1, $2)")
                .bind(SPENT_KEY)
                .bind(value)
                .execute(&db)
                .await
                .unwrap();
        }
        sqlx::query("UPDATE accounts SET is_superadmin = TRUE WHERE id = ANY($1)")
            .bind(&existing)
            .execute(&db)
            .await
            .unwrap();
    }
}
