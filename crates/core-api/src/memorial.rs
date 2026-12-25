// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Ascended: a memorial for a pilot who has died and will not register or sign in again.
//!
//! An admin holding [`PERMISSION`] marks either a registered pilot (the main and every alt) or
//! one character who never registered. The page finds them by name ([`search`]); the mark itself
//! carries the EVE character ID. The row keeps public identity only:
//! character id, name, corporation, and the public portrait URL. The date and the note are what
//! the admin typed. Mail, wallet, location and every other private ESI payload stay out.
//!
//! Marking does not change Discord. Role sync skips these accounts, and group rules do not add
//! or remove them, so Sovrel neither grants nor strips roles. An admin who wants the roles
//! changed does that in Discord.
//!
//! The rows are not part of character-data retention (`pilot` `expire` / `forget_unusable`).
//! Deleting the account sets `account_id` to null and leaves the memorial.

use crate::{
    AppState,
    admin::{AdminError, audit, bad, conflict, db_error, not_found},
    client_ip::ClientIp,
    pilot,
    session::{self, CurrentAccount},
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
};
use chrono::{NaiveDate, Utc};
use esi_engine::client::EsiError;
use esi_engine::names::{IdRange, classify};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use std::collections::HashMap;
use std::net::IpAddr;
use uuid::Uuid;

/// Fail-closed: marking, editing and undoing need this permission. Superadmins pass
/// `CurrentAccount::has_permission` the same way they do for every other code. Viewing the
/// page needs a signed-in member; Guests are refused by the session extractor.
pub const PERMISSION: &str = "members.memorial";

// String literals, so `concat!` in the member-list query can embed them. `u.eve_id` is the
// corporation and `i` is `eve_corporation_info`. `c` is a `characters` row.
macro_rules! not_ascended_account {
    () => {
        "NOT EXISTS (SELECT 1 FROM memorials mem WHERE mem.account_id = c.account_id) AND NOT EXISTS (SELECT 1 FROM memorial_characters mc WHERE mc.character_id = c.character_id)"
    };
}
macro_rules! registered_characters_expr {
    () => {
        "(SELECT COUNT(*) FROM characters c WHERE c.corporation_id = u.eve_id AND NOT EXISTS (SELECT 1 FROM memorial_characters mc WHERE mc.character_id = c.character_id))"
    };
}
macro_rules! registered_mains_expr {
    () => {
        "(SELECT COUNT(*) FROM characters c WHERE c.corporation_id = u.eve_id AND c.is_main AND NOT EXISTS (SELECT 1 FROM memorial_characters mc WHERE mc.character_id = c.character_id))"
    };
}
/// In-game count minus ascended characters EVE still includes: registered characters currently
/// in the corporation, and unregistered characters recorded against it. Never negative. Null
/// until the org sync has read the count.
macro_rules! in_game_members_expr {
    () => {
        "CASE WHEN i.member_count IS NULL THEN NULL ELSE GREATEST(0, i.member_count - (SELECT COUNT(*)::int FROM memorial_characters mc WHERE EXISTS (SELECT 1 FROM characters c WHERE c.character_id = mc.character_id AND c.corporation_id = u.eve_id) OR (mc.corporation_id = u.eve_id AND NOT EXISTS (SELECT 1 FROM characters c WHERE c.character_id = mc.character_id)))) END"
    };
}
pub(crate) use in_game_members_expr;
pub(crate) use not_ascended_account;
pub(crate) use registered_characters_expr;
pub(crate) use registered_mains_expr;

#[cfg(test)]
const ONE_CORP_SQL: &str = concat!(
    "SELECT ",
    registered_characters_expr!(),
    " AS registered_characters, ",
    registered_mains_expr!(),
    " AS registered_mains, ",
    in_game_members_expr!(),
    " AS in_game_members FROM (SELECT $1::bigint AS eve_id) u LEFT JOIN eve_corporation_info i ON i.corporation_id = u.eve_id"
);

#[cfg(test)]
const LISTED_MAINS_SQL: &str = concat!(
    "SELECT c.account_id FROM characters c WHERE c.is_main AND c.corporation_id = $1 AND ",
    not_ascended_account!(),
    " ORDER BY c.character_id"
);

const NOTE_MAX: usize = 500;

pub fn router(state: &AppState) -> Router<AppState> {
    let gated = crate::rbac::require_perm(
        state,
        &[PERMISSION],
        Router::new()
            .route("/memorials", post(mark))
            .route("/memorials/search", get(search))
            .route("/memorials/{id}", put(edit).delete(undo)),
    );
    Router::new().route("/memorials", get(list)).merge(gated)
}

fn require_manage(
    state: &AppState,
    account: &CurrentAccount,
    headers: &HeaderMap,
) -> Result<(), AdminError> {
    account.require(PERMISSION).map_err(|_| {
        (
            StatusCode::FORBIDDEN,
            format!("Missing required permission: {PERMISSION}"),
        )
    })?;
    session::require_same_origin(headers, &state.config.public_origin())?;
    Ok(())
}

fn portrait_url(character_id: i64) -> String {
    format!("https://images.evetech.net/characters/{character_id}/portrait?size=128")
}

fn clean_character_id(id: i64) -> Result<i64, AdminError> {
    if classify(id) != IdRange::PlayerEntity {
        return Err(bad("That isn't an EVE character ID"));
    }
    Ok(id)
}

fn clean_date(passed_on: NaiveDate) -> Result<NaiveDate, AdminError> {
    if passed_on > Utc::now().date_naive() {
        return Err(bad("The date of passing can't be in the future"));
    }
    Ok(passed_on)
}

fn parse_date(raw: &str) -> Result<NaiveDate, AdminError> {
    NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
        .map_err(|_| bad("Enter the date as YYYY-MM-DD"))
        .and_then(clean_date)
}

fn clean_note(raw: &str) -> Result<String, AdminError> {
    let note = raw.trim();
    if note.chars().count() > NOTE_MAX {
        return Err(bad("The note can be at most 500 characters"));
    }
    Ok(note.to_string())
}

fn bound(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

#[derive(Clone)]
struct Covered {
    character_id: i64,
    character_name: String,
    corporation_id: i64,
    corporation_name: String,
}

struct Resolved {
    primary: Covered,
    covered: Vec<Covered>,
    account_id: Option<Uuid>,
}

#[derive(Deserialize)]
struct PublicCharacter {
    name: String,
    corporation_id: i64,
}

#[derive(Deserialize)]
struct PublicCorp {
    name: String,
}

async fn corp_label(state: &AppState, corporation_id: i64) -> Result<String, AdminError> {
    let names = state
        .names
        .resolve(&[corporation_id])
        .await
        .map_err(db_error)?;
    if let Some(n) = names.get(&corporation_id) {
        return Ok(bound(&n.name, 128));
    }
    let local: Option<String> = sqlx::query_scalar(
        "SELECT name FROM org_units WHERE eve_id = $1 AND kind = 'corporation' LIMIT 1",
    )
    .bind(corporation_id)
    .fetch_optional(&state.db)
    .await
    .map_err(db_error)?;
    if let Some(name) = local {
        return Ok(bound(&name, 128));
    }
    // Public corporation record. A failure leaves the name blank; the id is still stored.
    match pilot::esi_get::<PublicCorp>(state, &format!("/corporations/{corporation_id}"), None)
        .await
    {
        Ok(c) => Ok(bound(&c.name, 128)),
        Err(e) => {
            tracing::info!(corporation_id, error = %pilot::describe(&e), "Corporation name not read");
            Ok(String::new())
        }
    }
}

async fn resolve_pilot(state: &AppState, character_id: i64) -> Result<Resolved, AdminError> {
    clean_character_id(character_id)?;
    #[derive(sqlx::FromRow)]
    struct Row {
        character_id: i64,
        character_name: String,
        corporation_id: i64,
        is_main: bool,
    }
    let hit: Option<(Uuid,)> =
        sqlx::query_as("SELECT account_id FROM characters WHERE character_id = $1")
            .bind(character_id)
            .fetch_optional(&state.db)
            .await
            .map_err(db_error)?;

    if let Some((account_id,)) = hit {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT character_id, character_name, corporation_id, is_main
             FROM characters WHERE account_id = $1 ORDER BY is_main DESC, character_id",
        )
        .bind(account_id)
        .fetch_all(&state.db)
        .await
        .map_err(db_error)?;
        if rows.is_empty() {
            return Err(not_found("Character"));
        }
        let mut labels = HashMap::new();
        for row in &rows {
            if let std::collections::hash_map::Entry::Vacant(slot) =
                labels.entry(row.corporation_id)
            {
                slot.insert(corp_label(state, row.corporation_id).await?);
            }
        }
        let covered: Vec<Covered> = rows
            .iter()
            .map(|r| Covered {
                character_id: r.character_id,
                character_name: bound(&r.character_name, 128),
                corporation_id: r.corporation_id,
                corporation_name: labels.get(&r.corporation_id).cloned().unwrap_or_default(),
            })
            .filter(|c| !c.character_name.is_empty())
            .collect();
        if covered.is_empty() {
            return Err(bad("That account has no character name"));
        }
        let main_id = rows.iter().find(|r| r.is_main).map(|r| r.character_id);
        let index = covered
            .iter()
            .position(|c| Some(c.character_id) == main_id)
            .unwrap_or(0);
        let primary = covered[index].clone();
        return Ok(Resolved {
            primary,
            covered,
            account_id: Some(account_id),
        });
    }

    let public = match pilot::esi_get::<PublicCharacter>(
        state,
        &format!("/characters/{character_id}"),
        None,
    )
    .await
    {
        Ok(p) => p,
        Err(EsiError::ApiStatus(404, _)) => {
            return Err(bad("EVE has no character with that ID"));
        }
        Err(e) => return Err(bad(pilot::describe(&e))),
    };
    let name = bound(&public.name, 128);
    if name.is_empty() {
        return Err(bad("EVE returned no name for that character"));
    }
    let corporation_name = corp_label(state, public.corporation_id).await?;
    let one = Covered {
        character_id,
        character_name: name,
        corporation_id: public.corporation_id,
        corporation_name,
    };
    Ok(Resolved {
        primary: Covered {
            character_id: one.character_id,
            character_name: one.character_name.clone(),
            corporation_id: one.corporation_id,
            corporation_name: one.corporation_name.clone(),
        },
        covered: vec![one],
        account_id: None,
    })
}

fn map_unique(e: sqlx::Error) -> AdminError {
    if let sqlx::Error::Database(d) = &e
        && d.code().as_deref() == Some("23505")
    {
        return conflict("That pilot is already on the Ascended page");
    }
    db_error(e)
}

async fn apply_mark(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    actor: Uuid,
    ip: Option<IpAddr>,
    passed_on: NaiveDate,
    note: &str,
    resolved: &Resolved,
) -> Result<Uuid, AdminError> {
    let ids: Vec<i64> = resolved.covered.iter().map(|c| c.character_id).collect();
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM memorial_characters WHERE character_id = ANY($1))
            OR EXISTS (SELECT 1 FROM memorials WHERE account_id = $2 AND $2 IS NOT NULL)",
    )
    .bind(&ids)
    .bind(resolved.account_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    if taken {
        return Err(conflict("That pilot is already on the Ascended page"));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO memorials (character_id, character_name, corporation_id, corporation_name,
                                portrait_url, account_id, passed_on, note, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9)
         RETURNING id",
    )
    .bind(resolved.primary.character_id)
    .bind(&resolved.primary.character_name)
    .bind(resolved.primary.corporation_id)
    .bind(&resolved.primary.corporation_name)
    .bind(portrait_url(resolved.primary.character_id))
    .bind(resolved.account_id)
    .bind(passed_on)
    .bind(note)
    .bind(actor)
    .fetch_one(&mut **tx)
    .await
    .map_err(map_unique)?;
    for c in &resolved.covered {
        sqlx::query(
            "INSERT INTO memorial_characters
                 (character_id, memorial_id, character_name, corporation_id, corporation_name)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(c.character_id)
        .bind(id)
        .bind(&c.character_name)
        .bind(c.corporation_id)
        .bind(&c.corporation_name)
        .execute(&mut **tx)
        .await
        .map_err(map_unique)?;
    }
    // Discord is intentionally not queued. Role sync and group rules also skip this account.
    audit(
        tx,
        actor,
        ip,
        "memorial.marked",
        "memorial",
        id,
        json!({
            "character_id": resolved.primary.character_id,
            "character_name": resolved.primary.character_name,
            "corporation_id": resolved.primary.corporation_id,
            "account_id": resolved.account_id,
            "character_ids": ids,
            "passed_on": passed_on.to_string(),
            "note": note,
        }),
    )
    .await?;
    Ok(id)
}

#[derive(sqlx::FromRow)]
struct MemorialRow {
    id: Uuid,
    character_id: i64,
    character_name: String,
    corporation_id: i64,
    corporation_name: String,
    portrait_url: String,
    passed_on: NaiveDate,
    note: String,
    registered: bool,
}

#[derive(Serialize)]
struct Entry {
    id: Uuid,
    character_id: i64,
    character_name: String,
    corporation_id: i64,
    corporation_name: String,
    portrait_url: String,
    passed_on: NaiveDate,
    note: String,
    /// True when the pilot had an account (main and alts). False for one unregistered character.
    registered: bool,
}

#[derive(Serialize)]
struct ListPage {
    entries: Vec<Entry>,
    can_manage: bool,
}

fn entry(row: MemorialRow) -> Entry {
    Entry {
        id: row.id,
        character_id: row.character_id,
        character_name: row.character_name,
        corporation_id: row.corporation_id,
        corporation_name: row.corporation_name,
        portrait_url: row.portrait_url,
        passed_on: row.passed_on,
        note: row.note,
        registered: row.registered,
    }
}

async fn list(
    State(state): State<AppState>,
    account: CurrentAccount,
) -> Result<Json<ListPage>, AdminError> {
    let rows: Vec<MemorialRow> = sqlx::query_as(
        "SELECT id, character_id, character_name, corporation_id, corporation_name, portrait_url,
                passed_on, note, account_id IS NOT NULL AS registered
         FROM memorials
         ORDER BY passed_on DESC, character_name",
    )
    .fetch_all(&state.db)
    .await
    .map_err(db_error)?;
    Ok(Json(ListPage {
        can_manage: account.has_permission(PERMISSION),
        entries: rows.into_iter().map(entry).collect(),
    }))
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
}

#[derive(Serialize, Debug, PartialEq)]
struct SearchHit {
    character_id: i64,
    character_name: String,
    /// Empty for a character who never registered: the mark reads it from EVE.
    corporation_name: String,
    /// Signed in to Sovrel: marking covers the main and every alt.
    registered: bool,
    /// Already on the Ascended page.
    ascended: bool,
}

/// Characters for the mark dialog: registered characters whose name contains `q`, and a
/// character who never registered whose name is exactly `q` (EVE's API matches whole names
/// only). Throttled per account, like the other name lookups.
async fn search(
    State(state): State<AppState>,
    account: CurrentAccount,
    Query(query): Query<SearchQuery>,
) -> Result<Json<Vec<SearchHit>>, AdminError> {
    account.require(PERMISSION).map_err(|_| {
        (
            StatusCode::FORBIDDEN,
            format!("Missing required permission: {PERMISSION}"),
        )
    })?;
    let q = query.q.trim();
    let len = q.chars().count();
    if !(3..=100).contains(&len) {
        return Err(bad("Type at least 3 characters of the name"));
    }
    if !state.lookup_throttle.allow(account.account_id) {
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            "Too many lookups; try again in a minute".into(),
        ));
    }

    let mut hits: Vec<SearchHit> = sqlx::query_as::<_, (i64, String, String, bool)>(
        "SELECT c.character_id, c.character_name, COALESCE(n.name, ''),
                EXISTS (SELECT 1 FROM memorial_characters mc WHERE mc.character_id = c.character_id)
         FROM characters c
         LEFT JOIN eve_entity_names n ON n.id = c.corporation_id AND n.category = 'corporation'
         WHERE c.character_name ILIKE '%' || $1 || '%'
         ORDER BY (lower(c.character_name) = lower($1)) DESC, length(c.character_name), c.character_name
         LIMIT 10",
    )
    .bind(crate::admin::escape_like(q))
    .fetch_all(&state.db)
    .await
    .map_err(db_error)?
    .into_iter()
    .map(
        |(character_id, character_name, corporation_name, ascended)| SearchHit {
            character_id,
            character_name,
            corporation_name,
            registered: true,
            ascended,
        },
    )
    .collect();

    if !hits
        .iter()
        .any(|h| h.character_name.eq_ignore_ascii_case(q))
    {
        match crate::admin::esi_exact_characters(&state, q).await {
            Ok(found) => {
                for hit in found {
                    let ascended: bool = sqlx::query_scalar(
                        "SELECT EXISTS (SELECT 1 FROM memorial_characters WHERE character_id = $1)",
                    )
                    .bind(hit.id)
                    .fetch_one(&state.db)
                    .await
                    .map_err(db_error)?;
                    hits.push(SearchHit {
                        character_id: hit.id,
                        character_name: bound(&hit.name, 128),
                        corporation_name: String::new(),
                        registered: false,
                        ascended,
                    });
                }
            }
            // Registered pilots are still useful when EVE's API is unavailable.
            Err(e) if hits.is_empty() => return Err(e),
            Err((_, msg)) => {
                tracing::warn!(error = %msg, "Character lookup fell back to registered pilots")
            }
        }
    }
    Ok(Json(hits))
}

#[derive(Deserialize)]
struct MarkBody {
    character_id: i64,
    /// `YYYY-MM-DD`.
    passed_on: String,
    note: Option<String>,
}

async fn mark(
    State(state): State<AppState>,
    account: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Json(body): Json<MarkBody>,
) -> Result<(StatusCode, Json<Entry>), AdminError> {
    require_manage(&state, &account, &headers)?;
    let passed_on = parse_date(&body.passed_on)?;
    let note = clean_note(body.note.as_deref().unwrap_or(""))?;
    let resolved = resolve_pilot(&state, body.character_id).await?;
    let mut tx = state.db.begin().await.map_err(db_error)?;
    let id = apply_mark(&mut tx, account.account_id, ip, passed_on, &note, &resolved).await?;
    tx.commit().await.map_err(db_error)?;
    let row: MemorialRow = sqlx::query_as(
        "SELECT id, character_id, character_name, corporation_id, corporation_name, portrait_url,
                passed_on, note, account_id IS NOT NULL AS registered
         FROM memorials WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await
    .map_err(db_error)?;
    Ok((StatusCode::CREATED, Json(entry(row))))
}

#[derive(Deserialize)]
struct EditBody {
    passed_on: String,
    note: Option<String>,
}

async fn edit(
    State(state): State<AppState>,
    account: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<EditBody>,
) -> Result<Json<Entry>, AdminError> {
    require_manage(&state, &account, &headers)?;
    let passed_on = parse_date(&body.passed_on)?;
    let note = clean_note(body.note.as_deref().unwrap_or(""))?;
    let mut tx = state.db.begin().await.map_err(db_error)?;
    let previous: Option<(NaiveDate, String, i64)> = sqlx::query_as(
        "SELECT passed_on, note, character_id FROM memorials WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?;
    let Some((previous_date, previous_note, character_id)) = previous else {
        return Err(not_found("Memorial"));
    };
    sqlx::query(
        "UPDATE memorials SET passed_on = $2, note = $3, updated_by = $4, updated_at = NOW()
         WHERE id = $1",
    )
    .bind(id)
    .bind(passed_on)
    .bind(&note)
    .bind(account.account_id)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    audit(
        &mut tx,
        account.account_id,
        ip,
        "memorial.edited",
        "memorial",
        id,
        json!({
            "character_id": character_id,
            "passed_on": passed_on.to_string(),
            "note": note,
            "previous_passed_on": previous_date.to_string(),
            "previous_note": previous_note,
        }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    let row: MemorialRow = sqlx::query_as(
        "SELECT id, character_id, character_name, corporation_id, corporation_name, portrait_url,
                passed_on, note, account_id IS NOT NULL AS registered
         FROM memorials WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await
    .map_err(db_error)?;
    Ok(Json(entry(row)))
}

async fn remove_memorial(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    actor: Uuid,
    ip: Option<IpAddr>,
    id: Uuid,
) -> Result<(), AdminError> {
    let row: Option<(i64, String, i64, Option<Uuid>, NaiveDate, String)> = sqlx::query_as(
        "SELECT character_id, character_name, corporation_id, account_id, passed_on, note
         FROM memorials WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let Some((character_id, character_name, corporation_id, account_id, passed_on, note)) = row
    else {
        return Err(not_found("Memorial"));
    };
    let character_ids: Vec<i64> = sqlx::query_scalar(
        "SELECT character_id FROM memorial_characters WHERE memorial_id = $1 ORDER BY character_id",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    sqlx::query("DELETE FROM memorials WHERE id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    audit(
        tx,
        actor,
        ip,
        "memorial.undone",
        "memorial",
        id,
        json!({
            "character_id": character_id,
            "character_name": character_name,
            "corporation_id": corporation_id,
            "account_id": account_id,
            "character_ids": character_ids,
            "passed_on": passed_on.to_string(),
            "note": note,
        }),
    )
    .await?;
    Ok(())
}

async fn undo(
    State(state): State<AppState>,
    account: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AdminError> {
    require_manage(&state, &account, &headers)?;
    let mut tx = state.db.begin().await.map_err(db_error)?;
    remove_memorial(&mut tx, account.account_id, ip, id).await?;
    tx.commit().await.map_err(db_error)?;
    Ok(StatusCode::NO_CONTENT)
}

/// How many memorials touch these corporations (the compliance page's "N ascended").
pub async fn count_for_corporations(
    db: &PgPool,
    corporation_ids: &[i64],
) -> Result<i64, sqlx::Error> {
    if corporation_ids.is_empty() {
        return Ok(0);
    }
    sqlx::query_scalar(
        "SELECT COUNT(DISTINCT m.id) FROM memorials m
         JOIN memorial_characters mc ON mc.memorial_id = m.id
         WHERE mc.corporation_id = ANY($1)
            OR EXISTS (
                SELECT 1 FROM characters c
                WHERE c.character_id = mc.character_id AND c.corporation_id = ANY($1)
            )",
    )
    .bind(corporation_ids)
    .fetch_one(db)
    .await
}

/// Registration figures for one corporation, using the same expressions as the member list.
#[cfg(test)]
pub async fn corp_compliance(
    db: &PgPool,
    corporation_id: i64,
) -> Result<CorpCompliance, sqlx::Error> {
    sqlx::query_as(ONE_CORP_SQL)
        .bind(corporation_id)
        .fetch_one(db)
        .await
}

/// Mains in a corporation who are still on the compliance list.
#[cfg(test)]
pub async fn listed_mains(db: &PgPool, corporation_id: i64) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(LISTED_MAINS_SQL)
        .bind(corporation_id)
        .fetch_all(db)
        .await
}

#[cfg(test)]
#[derive(Debug, sqlx::FromRow, PartialEq, Eq)]
pub struct CorpCompliance {
    pub registered_characters: i64,
    pub registered_mains: i64,
    pub in_game_members: Option<i32>,
}

/// True when this account is on a memorial. Background jobs use it to leave the pilot alone.
pub async fn account_is_ascended(db: &PgPool, account: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM memorials WHERE account_id = $1)")
        .bind(account)
        .fetch_one(db)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::CurrentAccount;
    use chrono::{NaiveDate, Utc};
    use std::collections::HashSet;
    use uuid::Uuid;

    fn viewer(perms: &[&str], superadmin: bool) -> CurrentAccount {
        CurrentAccount {
            account_id: Uuid::nil(),
            state_id: None,
            is_superadmin: superadmin,
            permissions: perms
                .iter()
                .map(|p| (*p).to_string())
                .collect::<HashSet<_>>(),
            authenticated_at: Utc::now(),
            session_id: Uuid::nil(),
            mfa_at: None,
            mfa_method: None,
            local: false,
            recovery: false,
            guest: false,
        }
    }

    #[test]
    fn memorial_permission_is_denied_without_the_permission() {
        assert!(viewer(&[], false).require(PERMISSION).is_err());
        assert!(viewer(&[PERMISSION], false).require(PERMISSION).is_ok());
        // Superadmin bypass is CurrentAccount::has_permission, the same as every other code.
        assert!(viewer(&[], true).require(PERMISSION).is_ok());
    }

    #[test]
    fn search_checks_the_permission() {
        let src = include_str!("memorial.rs");
        assert!(src.contains(".route(\"/memorials/search\", get(search))"));
        let start = src.find("async fn search(").expect("search handler");
        let body = &src[start..start + 400];
        assert!(body.contains("account.require(PERMISSION)"));
    }

    #[test]
    fn mark_edit_and_undo_call_the_permission_gate() {
        let src = include_str!("memorial.rs");
        assert!(src.contains(".route(\"/memorials\", post(mark))"));
        assert!(src.contains(".route(\"/memorials/{id}\", put(edit).delete(undo))"));
        for name in ["async fn mark(", "async fn edit(", "async fn undo("] {
            let start = src.find(name).unwrap_or_else(|| panic!("missing {name}"));
            let body = &src[start..start + 700];
            assert!(
                body.contains("require_manage("),
                "{name} must check {PERMISSION} and same-origin before it writes"
            );
        }
    }

    #[test]
    fn character_retention_does_not_delete_memorials() {
        let src = include_str!("pilot.rs");
        let start = src.find("pub async fn expire").expect("expire");
        let rest = &src[start..];
        let end = rest.find("\n    fn ts(").expect("ts");
        assert!(
            !rest[..end].contains("memorial"),
            "the 180-day character retention must not name memorial tables"
        );
    }

    #[test]
    fn dates_notes_and_ids_are_rejected() {
        assert!(clean_character_id(1).is_err());
        assert!(clean_character_id(3_000_001).is_err());
        assert!(clean_character_id(95_000_001).is_ok());
        let tomorrow = Utc::now().date_naive() + chrono::Duration::days(1);
        assert!(clean_date(tomorrow).is_err());
        assert!(clean_date(NaiveDate::from_ymd_opt(2020, 6, 15).unwrap()).is_ok());
        assert!(clean_note(&"x".repeat(501)).is_err());
        assert_eq!(clean_note("  remembered  ").unwrap(), "remembered");
    }

    async fn db() -> Option<PgPool> {
        match std::env::var("DATABASE_URL") {
            Ok(url) => {
                let pool = PgPool::connect(&url).await.expect("connect DATABASE_URL");
                sqlx::migrate!("../../migrations")
                    .run(&pool)
                    .await
                    .expect("apply migrations");
                Some(pool)
            }
            Err(_) if std::env::var("CI").is_ok() => {
                panic!("DATABASE_URL is unset and CI=true: memorial tests must run, not skip");
            }
            Err(_) => {
                eprintln!("DATABASE_URL not set; skipping");
                None
            }
        }
    }

    async fn account(db: &PgPool) -> Uuid {
        sqlx::query_scalar("INSERT INTO accounts DEFAULT VALUES RETURNING id")
            .fetch_one(db)
            .await
            .unwrap()
    }

    async fn character(db: &PgPool, id: i64, account: Uuid, name: &str, corp: i64, main: bool) {
        sqlx::query(
            "INSERT INTO characters (character_id, account_id, character_name, owner_hash, is_main, corporation_id)
             VALUES ($1, $2, $3, 'memorial-test', $4, $5)",
        )
        .bind(id)
        .bind(account)
        .bind(name)
        .bind(main)
        .bind(corp)
        .execute(db)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn compliance_counts_exclude_ascended_and_undo_restores_them() {
        let Some(db) = db().await else {
            return;
        };
        let n = 1_600_000_000 + (rand::random::<u32>() % 400_000_000) as i64;
        let corp = n;
        let (id_a, id_b, id_alt, id_c) = (n + 1, n + 2, n + 3, n + 4);
        let account_a = account(&db).await;
        let account_b = account(&db).await;
        let actor = account_a;
        character(&db, id_a, account_a, "Pilot Amber", corp, true).await;
        character(&db, id_b, account_b, "Pilot Birch", corp, true).await;
        character(&db, id_alt, account_b, "Pilot Birch Alt", corp, false).await;
        sqlx::query(
            "INSERT INTO eve_corporation_info (corporation_id, name, member_count)
             VALUES ($1, 'Northwind Test', 4)",
        )
        .bind(corp)
        .execute(&db)
        .await
        .unwrap();

        let before = corp_compliance(&db, corp).await.unwrap();
        assert_eq!(before.registered_characters, 3);
        assert_eq!(before.registered_mains, 2);
        assert_eq!(before.in_game_members, Some(4));
        let mut listed = listed_mains(&db, corp).await.unwrap();
        listed.sort();
        let mut expect = vec![account_a, account_b];
        expect.sort();
        assert_eq!(listed, expect);

        let passed = NaiveDate::from_ymd_opt(2024, 3, 2).unwrap();
        let birch = Resolved {
            primary: Covered {
                character_id: id_b,
                character_name: "Pilot Birch".into(),
                corporation_id: corp,
                corporation_name: "Northwind Test".into(),
            },
            covered: vec![
                Covered {
                    character_id: id_b,
                    character_name: "Pilot Birch".into(),
                    corporation_id: corp,
                    corporation_name: "Northwind Test".into(),
                },
                Covered {
                    character_id: id_alt,
                    character_name: "Pilot Birch Alt".into(),
                    corporation_id: corp,
                    corporation_name: "Northwind Test".into(),
                },
            ],
            account_id: Some(account_b),
        };
        let cedar = Resolved {
            primary: Covered {
                character_id: id_c,
                character_name: "Pilot Cedar".into(),
                corporation_id: corp,
                corporation_name: "Northwind Test".into(),
            },
            covered: vec![Covered {
                character_id: id_c,
                character_name: "Pilot Cedar".into(),
                corporation_id: corp,
                corporation_name: "Northwind Test".into(),
            }],
            account_id: None,
        };
        let mut tx = db.begin().await.unwrap();
        let birch_id = apply_mark(&mut tx, actor, None, passed, "A calm note.", &birch)
            .await
            .unwrap();
        let _cedar_id = apply_mark(&mut tx, actor, None, passed, "", &cedar)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let during = corp_compliance(&db, corp).await.unwrap();
        assert_eq!(
            during,
            CorpCompliance {
                registered_characters: 1,
                registered_mains: 1,
                in_game_members: Some(1),
            }
        );
        assert_eq!(listed_mains(&db, corp).await.unwrap(), vec![account_a]);
        assert_eq!(count_for_corporations(&db, &[corp]).await.unwrap(), 2);
        assert!(account_is_ascended(&db, account_b).await.unwrap());
        assert!(!account_is_ascended(&db, account_a).await.unwrap());

        let mut tx = db.begin().await.unwrap();
        remove_memorial(&mut tx, actor, None, birch_id)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let after = corp_compliance(&db, corp).await.unwrap();
        assert_eq!(
            after,
            CorpCompliance {
                registered_characters: 3,
                registered_mains: 2,
                // The unregistered memorial is still subtracted from the in-game count.
                in_game_members: Some(3),
            }
        );
        let mut listed = listed_mains(&db, corp).await.unwrap();
        listed.sort();
        assert_eq!(listed, expect);
        assert_eq!(count_for_corporations(&db, &[corp]).await.unwrap(), 1);
        assert!(!account_is_ascended(&db, account_b).await.unwrap());

        let actions: Vec<String> =
            sqlx::query_scalar("SELECT action FROM audit_logs WHERE target_id = $1 ORDER BY id")
                .bind(birch_id.to_string())
                .fetch_all(&db)
                .await
                .unwrap();
        assert_eq!(
            actions,
            vec!["memorial.marked".to_string(), "memorial.undone".to_string()]
        );

        // audit_logs is append-only. Deleting the accounts nulls the actor, which the trigger allows.
        sqlx::query("DELETE FROM memorials WHERE character_id = ANY($1)")
            .bind(vec![id_b, id_c])
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("DELETE FROM characters WHERE character_id = ANY($1)")
            .bind(vec![id_a, id_b, id_alt])
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("DELETE FROM accounts WHERE id = ANY($1)")
            .bind(vec![account_a, account_b])
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("DELETE FROM eve_corporation_info WHERE corporation_id = $1")
            .bind(corp)
            .execute(&db)
            .await
            .unwrap();
    }
}
