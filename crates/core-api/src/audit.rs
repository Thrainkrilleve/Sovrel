// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Audit log viewer (`GET /api/v1/admin/audit`), and the per-account history the Users page shows.
//!
//! The log is append-only (see 0004_hardening.sql); this module only reads it. Entries name
//! their actor and target by ID, so labels (a main character, a group or State name) are looked
//! up when the page is built: a renamed group shows its current name.

use crate::{
    AppState,
    admin::{AdminError, bad, db_error},
    session::CurrentAccount,
};
use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

pub const PERMISSION: &str = "admin.audit.view";
/// Default page size. Callers may ask for 25, 50 or 100; anything else is rejected.
pub const PAGE_SIZE: i64 = 50;
const PAGE_SIZES: [i64; 3] = [25, 50, 100];
/// Offset past this is rejected rather than scanning the log.
const MAX_OFFSET: i64 = 100_000;

/// `limit` must be 25, 50 or 100 (50 when omitted). `offset` wins over `page`.
/// A negative page, an offset outside `0..=MAX_OFFSET`, or a page past 200 is an error.
pub(crate) fn page_window(
    limit: Option<i64>,
    offset: Option<i64>,
    page: i64,
) -> Result<(i64, i64), AdminError> {
    let limit = limit.unwrap_or(PAGE_SIZE);
    if !PAGE_SIZES.contains(&limit) {
        return Err(bad("Page size must be 25, 50 or 100"));
    }
    let offset = match offset {
        Some(offset) => offset,
        None => {
            if !(0..=200).contains(&page) {
                return Err(bad("Page out of range"));
            }
            page.saturating_mul(limit)
        }
    };
    if !(0..=MAX_OFFSET).contains(&offset) {
        return Err(bad("Page out of range"));
    }
    Ok((limit, offset))
}

pub fn router(state: &AppState) -> Router<AppState> {
    crate::rbac::require_perm(
        state,
        &[PERMISSION],
        Router::new().route("/admin/audit", get(list)),
    )
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Entry {
    pub id: i64,
    pub created_at: DateTime<Utc>,
    pub action: String,
    pub actor_account_id: Option<Uuid>,
    pub target_type: String,
    pub target_id: String,
    pub metadata: serde_json::Value,
    pub client_ip: Option<String>,
    /// Filled in by `label`: the actor's main character.
    #[sqlx(skip)]
    pub actor_name: Option<String>,
    /// Filled in by `label`: what the target is called now.
    #[sqlx(skip)]
    pub target_label: Option<String>,
}

/// The filters the viewer offers. All optional; combined with AND.
#[derive(Deserialize, Default)]
pub struct Filter {
    /// Exact action, or a prefix ending in "." (`group.` = every group action).
    pub action: Option<String>,
    /// Entries this account did.
    pub actor: Option<Uuid>,
    /// Entries about this account: as the target, in the metadata, about one of its
    /// characters, or done by it.
    pub account: Option<Uuid>,
    /// Text in the target ID or the metadata.
    pub q: Option<String>,
    pub since: Option<DateTime<Utc>>,
    pub until: Option<DateTime<Utc>>,
    /// 0-based. Used when `offset` is omitted, so older links still open the same page.
    #[serde(default)]
    pub page: i64,
    /// 25, 50 or 100. Omitted means [`PAGE_SIZE`]. Any other value is rejected.
    pub limit: Option<i64>,
    /// Row offset. When set, `page` is ignored.
    pub offset: Option<i64>,
    /// Case-insensitive match on the actor's main character name or local-admin username.
    pub actor_q: Option<String>,
    /// `when`, `actor`, `action` or `target`. Omitted keeps newest-first.
    pub sort: Option<String>,
    /// `asc` or `desc`. With `sort` and no direction, `when` is newest-first and the others are ascending.
    pub dir: Option<String>,
}

/// Whitelisted `ORDER BY`. The string is a static fragment, never the caller's text.
pub(crate) fn audit_order(
    sort: Option<&str>,
    dir: Option<&str>,
) -> Result<&'static str, AdminError> {
    let sort = sort.map(str::trim).filter(|s| !s.is_empty());
    let dir = dir.map(str::trim).filter(|s| !s.is_empty());
    let Some(sort) = sort else {
        return if dir.is_some() {
            Err(bad("Choose a column to sort"))
        } else {
            Ok("l.id DESC")
        };
    };
    let desc = match (sort, dir) {
        (_, Some("desc")) => true,
        (_, Some("asc")) => false,
        (_, Some(_)) => return Err(bad("Sort direction must be asc or desc")),
        ("when", None) => true,
        (_, None) => false,
    };
    let sql = match (sort, desc) {
        ("when", false) => "l.id ASC",
        ("when", true) => "l.id DESC",
        ("action", false) => "l.action ASC, l.id DESC",
        ("action", true) => "l.action DESC, l.id DESC",
        ("target", false) => "l.target_type ASC, l.target_id ASC, l.id DESC",
        ("target", true) => "l.target_type DESC, l.target_id DESC, l.id DESC",
        ("actor", false) => {
            "(SELECT MIN(c.character_name) FROM characters c WHERE c.account_id = l.actor_account_id AND c.is_main) ASC NULLS LAST, l.id DESC"
        }
        ("actor", true) => {
            "(SELECT MIN(c.character_name) FROM characters c WHERE c.account_id = l.actor_account_id AND c.is_main) DESC NULLS LAST, l.id DESC"
        }
        _ => return Err(bad("Unknown sort column")),
    };
    Ok(sql)
}

/// `%` and `_` typed by an admin match literally.
pub fn like_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

const AUDIT_WHERE: &str = "
         WHERE ($1::text IS NULL OR l.action = $1)
           AND ($2::text IS NULL OR l.action LIKE $2)
           AND ($3::uuid IS NULL OR l.actor_account_id = $3)
           AND ($4::text IS NULL
                OR (l.target_type = 'account' AND l.target_id = $4)
                OR l.actor_account_id::text = $4
                OR (l.metadata ? 'account_id' AND l.metadata->>'account_id' = $4)
                OR (l.metadata ? 'owner_account_id' AND l.metadata->>'owner_account_id' = $4)
                OR (l.target_type = 'character' AND l.target_id IN
                    (SELECT character_id::text FROM characters WHERE account_id::text = $4)))
           AND ($5::text IS NULL OR l.target_id ILIKE $5 OR l.metadata::text ILIKE $5)
           AND ($6::timestamptz IS NULL OR l.created_at >= $6)
           AND ($7::timestamptz IS NULL OR l.created_at < $7)
           AND ($8::text IS NULL OR EXISTS (
                SELECT 1 FROM characters c
                WHERE c.account_id = l.actor_account_id AND c.is_main AND c.character_name ILIKE $8)
             OR EXISTS (
                SELECT 1 FROM local_admins a
                WHERE a.account_id = l.actor_account_id AND a.username ILIKE $8))";

fn contains_pattern(raw: Option<&str>) -> Result<Option<String>, AdminError> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if s.chars().count() > 200 {
        return Err(bad("Search is too long"));
    }
    Ok(Some(format!("%{}%", like_escape(s))))
}

/// One page of the audit log, plus the filtered total. Page size and offset are validated
/// before any query. A viewer who fails [`authorize`] never reaches this.
pub async fn fetch(db: &sqlx::PgPool, f: &Filter) -> Result<Fetched, AdminError> {
    let (limit, offset) = page_window(f.limit, f.offset, f.page)?;
    let order = audit_order(f.sort.as_deref(), f.dir.as_deref())?;
    let (action_exact, action_prefix) =
        match f.action.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(a) if a.ends_with('.') => (None, Some(format!("{}%", like_escape(a)))),
            Some(a) => (Some(a.to_string()), None),
            None => (None, None),
        };
    let q = contains_pattern(f.q.as_deref())?;
    let actor_q = contains_pattern(f.actor_q.as_deref())?;
    let account = f.account.map(|a| a.to_string());

    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM audit_logs l {AUDIT_WHERE}"
    )))
    .bind(&action_exact)
    .bind(&action_prefix)
    .bind(f.actor)
    .bind(&account)
    .bind(&q)
    .bind(f.since)
    .bind(f.until)
    .bind(&actor_q)
    .fetch_one(db)
    .await
    .map_err(db_error)?;

    let mut rows: Vec<Entry> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT id, created_at, action, actor_account_id, target_type, target_id, metadata,
                host(client_ip) AS client_ip
         FROM audit_logs l
         {AUDIT_WHERE}
         ORDER BY {order}
         LIMIT $9 OFFSET $10"
    )))
    .bind(&action_exact)
    .bind(&action_prefix)
    .bind(f.actor)
    .bind(&account)
    .bind(&q)
    .bind(f.since)
    .bind(f.until)
    .bind(&actor_q)
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await
    .map_err(db_error)?;
    label(db, &mut rows).await?;
    Ok(Fetched {
        total,
        limit,
        offset,
        has_more: offset + (rows.len() as i64) < total,
        entries: rows,
    })
}

pub struct Fetched {
    pub entries: Vec<Entry>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
    pub has_more: bool,
}

/// Fills in actor and target names with one query per kind of target.
pub(crate) async fn label(db: &sqlx::PgPool, rows: &mut [Entry]) -> Result<(), AdminError> {
    let mut accounts: Vec<Uuid> = rows.iter().filter_map(|r| r.actor_account_id).collect();
    let mut by_type: HashMap<&'static str, Vec<String>> = HashMap::new();
    for r in rows.iter() {
        let kind = match r.target_type.as_str() {
            "account" => {
                if let Ok(a) = r.target_id.parse() {
                    accounts.push(a);
                }
                continue;
            }
            "character" => "character",
            "group" => "group",
            "state" => "state",
            "org_unit" => "org_unit",
            "oidc_client" => "oidc_client",
            _ => continue,
        };
        by_type.entry(kind).or_default().push(r.target_id.clone());
    }
    accounts.sort();
    accounts.dedup();

    let mains: HashMap<Uuid, String> = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT account_id, character_name FROM characters WHERE is_main AND account_id = ANY($1)
         UNION ALL
         SELECT account_id, username || ' (local admin)' FROM local_admins WHERE account_id = ANY($1)",
    )
    .bind(&accounts)
    .fetch_all(db)
    .await
    .map_err(db_error)?
    .into_iter()
    .collect();

    let mut targets: HashMap<(&'static str, String), String> = HashMap::new();
    for (kind, ids) in &by_type {
        let sql = match *kind {
            "character" => {
                "SELECT character_id::text, character_name FROM characters WHERE character_id::text = ANY($1)"
            }
            "group" => "SELECT id::text, name FROM groups WHERE id::text = ANY($1)",
            "state" => "SELECT id::text, name FROM states WHERE id::text = ANY($1)",
            "oidc_client" => "SELECT id::text, name FROM oidc_clients WHERE id::text = ANY($1)",
            _ => "SELECT id::text, name FROM org_units WHERE id::text = ANY($1)",
        };
        let found: Vec<(String, String)> = sqlx::query_as(sql)
            .bind(ids)
            .fetch_all(db)
            .await
            .map_err(db_error)?;
        for (id, name) in found {
            targets.insert((kind, id), name);
        }
    }

    for r in rows.iter_mut() {
        r.actor_name = r.actor_account_id.and_then(|a| mains.get(&a).cloned());
        r.target_label = match r.target_type.as_str() {
            "account" => r
                .target_id
                .parse()
                .ok()
                .and_then(|a: Uuid| mains.get(&a).cloned()),
            "character" | "group" | "state" | "org_unit" | "oidc_client" => {
                let kind: &'static str = match r.target_type.as_str() {
                    "character" => "character",
                    "group" => "group",
                    "state" => "state",
                    "oidc_client" => "oidc_client",
                    _ => "org_unit",
                };
                targets.get(&(kind, r.target_id.clone())).cloned()
            }
            _ => None,
        };
    }
    Ok(())
}

#[derive(Serialize)]
pub struct Page {
    entries: Vec<Entry>,
    /// Floor of `offset / limit`, so a link that used `page` still round-trips.
    page: i64,
    offset: i64,
    limit: i64,
    total: i64,
    has_more: bool,
    /// Every action seen so far, for the filter.
    actions: Vec<String>,
}

/// Fail closed: missing `admin.audit.view` is forbidden, before any row is read.
pub(crate) fn authorize(account: &CurrentAccount) -> Result<(), AdminError> {
    account
        .require(PERMISSION)
        .map_err(|(s, m)| (s, m.to_string()))
}

pub async fn list(
    State(state): State<AppState>,
    account: CurrentAccount,
    Query(filter): Query<Filter>,
) -> Result<Json<Page>, AdminError> {
    authorize(&account)?;
    let fetched = fetch(&state.db, &filter).await?;
    // Loose index scan: one probe per distinct action instead of reading the whole log.
    let actions: Vec<String> = sqlx::query_scalar(
        "WITH RECURSIVE a AS (
             (SELECT action FROM audit_logs ORDER BY action LIMIT 1)
             UNION ALL
             SELECT (SELECT l.action FROM audit_logs l WHERE l.action > a.action ORDER BY l.action LIMIT 1)
             FROM a WHERE a.action IS NOT NULL)
         SELECT action FROM a WHERE action IS NOT NULL",
    )
    .fetch_all(&state.db)
    .await
    .map_err(db_error)?;
    Ok(Json(Page {
        page: fetched.offset / fetched.limit,
        offset: fetched.offset,
        limit: fetched.limit,
        total: fetched.total,
        has_more: fetched.has_more,
        entries: fetched.entries,
        actions,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_escape_makes_wildcards_literal() {
        assert_eq!(like_escape("50%_off\\"), "50\\%\\_off\\\\");
        assert_eq!(like_escape("plain"), "plain");
    }

    #[test]
    fn page_window_rejects_bad_bounds() {
        assert!(page_window(Some(10), None, 0).is_err(), "only 25, 50, 100");
        assert!(page_window(Some(0), None, 0).is_err());
        assert!(page_window(Some(500), None, 0).is_err());
        assert!(page_window(Some(25), Some(-1), 0).is_err());
        assert!(page_window(Some(50), Some(100_001), 0).is_err());
        assert!(page_window(None, None, -1).is_err());
        assert!(page_window(None, None, 201).is_err());
        assert_eq!(page_window(None, None, 0).unwrap(), (50, 0));
        assert_eq!(page_window(Some(25), None, 3).unwrap(), (25, 75));
        assert_eq!(page_window(Some(100), Some(100), 99).unwrap(), (100, 100));
    }

    #[test]
    fn sort_is_a_whitelist() {
        assert_eq!(audit_order(None, None).unwrap(), "l.id DESC");
        assert!(audit_order(Some("id;drop"), Some("asc")).is_err());
        assert!(audit_order(None, Some("desc")).is_err());
        assert!(audit_order(Some("when"), Some("sideways")).is_err());
        assert!(
            audit_order(Some("when"), Some("asc"))
                .unwrap()
                .contains("ASC")
        );
        assert!(
            !audit_order(Some("actor"), Some("desc"))
                .unwrap()
                .contains(';')
        );
    }

    #[test]
    fn audit_read_is_denied_without_permission() {
        let viewer = crate::session::CurrentAccount {
            account_id: Uuid::nil(),
            state_id: None,
            is_superadmin: false,
            permissions: Default::default(),
            authenticated_at: chrono::Utc::now(),
            session_id: Uuid::nil(),
            mfa_at: None,
            mfa_method: None,
            local: false,
            recovery: false,
            guest: true,
        };
        let err = authorize(&viewer).unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN);

        let mut allowed = viewer;
        allowed.permissions.insert(PERMISSION.to_string());
        assert!(authorize(&allowed).is_ok());
    }

    #[tokio::test]
    async fn audit_page_respects_limit_and_offset() {
        let Some(url) = std::env::var("DATABASE_URL").ok() else {
            eprintln!("DATABASE_URL not set; skipping");
            return;
        };
        let _lock = crate::exclusive_db_test(&url).await;
        let db = sqlx::PgPool::connect(&url).await.expect("connect");
        sqlx::migrate!("../../migrations")
            .run(&db)
            .await
            .expect("migrate");
        let actor: Uuid =
            sqlx::query_scalar("INSERT INTO accounts (is_superadmin) VALUES (false) RETURNING id")
                .fetch_one(&db)
                .await
                .unwrap();
        // A fresh marker each run. audit_logs rejects DELETE, so older rows stay and must not count.
        let action = format!("demo.page.{}", Uuid::new_v4());
        let character_id = 9_100_000_000_000 + (Uuid::new_v4().as_u128() % 1_000_000) as i64;
        sqlx::query(
            "INSERT INTO characters (character_id, account_id, character_name, owner_hash, is_main, corporation_id)
             VALUES ($1, $2, 'Demo Auditor', $3, TRUE, 98000099)",
        )
        .bind(character_id)
        .bind(actor)
        .bind(format!("hash-audit-{character_id}"))
        .execute(&db)
        .await
        .unwrap();
        for i in 0..30 {
            sqlx::query(
                "INSERT INTO audit_logs (actor_account_id, action, target_type, target_id, metadata)
                 VALUES ($1, $2, 'account', $3, '{}'::jsonb)",
            )
            .bind(actor)
            .bind(&action)
            .bind(format!("demo-audit-{i}"))
            .execute(&db)
            .await
            .unwrap();
        }
        let mut filter = Filter {
            action: Some(action),
            limit: Some(25),
            ..Filter::default()
        };
        let page = fetch(&db, &filter).await.unwrap();
        assert_eq!(page.total, 30);
        assert_eq!(page.entries.len(), 25);
        assert!(page.has_more);
        filter.offset = Some(25);
        let next = fetch(&db, &filter).await.unwrap();
        assert_eq!(next.entries.len(), 5);
        assert!(!next.has_more);
        filter.offset = Some(500);
        let empty = fetch(&db, &filter).await.unwrap();
        assert!(empty.entries.is_empty());
        assert_eq!(empty.total, 30);
        filter.limit = Some(10);
        assert!(fetch(&db, &filter).await.is_err());
        // Leave the audit rows. The trigger rejects DELETE, and the unique action keeps them out of the next run.
        sqlx::query("DELETE FROM characters WHERE character_id = $1")
            .bind(character_id)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("DELETE FROM accounts WHERE id = $1")
            .bind(actor)
            .execute(&db)
            .await
            .unwrap();
    }
}
