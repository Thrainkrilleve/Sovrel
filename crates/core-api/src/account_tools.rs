// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Account tools on Admin → Users: remove or move a character, merge two accounts, delete an
//! account, suspend one, and reset its MFA. Pilots remove their own alts on Characters.
//!
//! - Every change needs `admin.users.manage`, a same-origin request and a fresh MFA
//!   confirmation, and is audit-logged in its own transaction. Resetting MFA needs a superadmin
//!   and a passkey.
//! - Only a superadmin acts on a superadmin's account. Nobody deletes, suspends or merges their
//!   own account here, or moves a character into it (the pilot's own Erase is on Account).
//! - Removing a character revokes its grant at CCP and deletes what Sovrel stored for it.
//!   Background-check findings are kept for their retention period, without the character.
//! - Merging moves characters, groups, history and the rest to the account that stays; the
//!   other account is deleted. `MERGE_CASCADE` (in the tests) lists what happens to every
//!   table that is deleted with an account, and a database test keeps it complete.

use crate::{
    AppState,
    admin::{AdminError, Tx, audit, bad, db_error, not_found},
    client_ip::ClientIp,
    session::{self, CurrentAccount},
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{delete, post, put},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::net::IpAddr;
use uuid::Uuid;

/// Typed to merge two accounts.
const MERGE_PHRASE: &str = "MERGE";
/// Typed to delete someone else's account.
const DELETE_PHRASE: &str = "DELETE";

pub fn router(state: &AppState) -> Router<AppState> {
    let gated = crate::rbac::require_perm(
        state,
        &[crate::users::MANAGE],
        Router::new()
            .route(
                "/admin/users/{id}/characters/{character_id}",
                delete(admin_remove_character),
            )
            .route(
                "/admin/users/{id}/characters/{character_id}/move",
                post(move_character),
            )
            .route("/admin/users/{id}/merge", post(merge))
            .route("/admin/users/{id}/delete", post(delete_account))
            .route(
                "/admin/users/{id}/suspension",
                put(suspend).delete(lift_suspension),
            )
            .route("/admin/users/{id}/mfa-reset", post(reset_mfa)),
    );
    Router::new()
        .route("/characters/{id}", delete(own_remove_character))
        .merge(gated)
}

// ---------------------------------------------------------------------------
// Checks
// ---------------------------------------------------------------------------

/// What the checks need to know about an account that is acted on.
#[derive(sqlx::FromRow)]
struct Target {
    is_superadmin: bool,
    blacklisted: bool,
}

async fn target(db: &sqlx::PgPool, id: Uuid) -> Result<Target, AdminError> {
    sqlx::query_as(
        "SELECT is_superadmin, blacklisted_at IS NOT NULL AS blacklisted
         FROM accounts WHERE id = $1 AND kind = 'eve'",
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .map_err(db_error)?
    .ok_or_else(|| not_found("Account"))
}

/// `admin.users.manage`, same origin, a fresh MFA confirmation, and a superadmin to act on a
/// superadmin. Returns the account acted on.
async fn require_manage_of(
    state: &AppState,
    viewer: &CurrentAccount,
    headers: &HeaderMap,
    id: Uuid,
    action: &str,
) -> Result<Target, AdminError> {
    session::require_same_origin(headers, &state.config.public_origin())?;
    if !viewer.has_permission(crate::users::MANAGE) {
        return Err((StatusCode::FORBIDDEN, "Missing required permission".into()));
    }
    let t = target(&state.db, id).await?;
    if t.is_superadmin && !viewer.is_superadmin {
        return Err((
            StatusCode::FORBIDDEN,
            "Only a superadmin can do that to a superadmin's account".into(),
        ));
    }
    crate::mfa::require_step_up(state, viewer, crate::mfa::Level::Any, action).await?;
    Ok(t)
}

fn phrase_ok(given: &str, phrase: &str) -> bool {
    given.trim() == phrase
}

/// Locks accounts in a fixed order, so two merges or moves can't deadlock.
async fn lock_accounts(tx: &mut Tx<'_>, ids: &[Uuid]) -> Result<(), AdminError> {
    sqlx::query("SELECT id FROM accounts WHERE id = ANY($1) ORDER BY id FOR UPDATE")
        .bind(ids)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    Ok(())
}

/// The same lock a sign-in of this character takes, so neither runs halfway through the other.
async fn lock_character(tx: &mut Tx<'_>, character_id: i64) -> Result<(), AdminError> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(character_id)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Removing a character
// ---------------------------------------------------------------------------

/// Removes `character_id` from `owner`: CCP is told to end its grant (after commit, in the
/// background), and the character and everything stored for it are deleted. Findings stay
/// for their retention period, without the character. The main can't be removed.
pub(crate) async fn remove_character(
    state: &AppState,
    actor: Uuid,
    ip: Option<IpAddr>,
    owner: Uuid,
    character_id: i64,
    by: &str,
) -> Result<(), AdminError> {
    // Decrypted before the delete: the token is gone once the row is.
    let held = crate::emergency::decrypt_character(state, character_id)
        .await
        .map_err(db_error)?;
    let mut tx = state.db.begin().await.map_err(db_error)?;
    lock_character(&mut tx, character_id).await?;
    let row: Option<(bool, String)> = sqlx::query_as(
        "SELECT is_main, character_name FROM characters
         WHERE character_id = $1 AND account_id = $2 FOR UPDATE",
    )
    .bind(character_id)
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?;
    let Some((is_main, name)) = row else {
        return Err(not_found("Character"));
    };
    if is_main {
        return Err(bad(
            "This is the main. Make another character the main first, or delete the account.",
        ));
    }
    let program: Option<String> = sqlx::query_scalar(
        "SELECT name FROM buyback_programs WHERE receiver_character_id = $1 LIMIT 1",
    )
    .bind(character_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?;
    if let Some(program) = program {
        return Err(bad(format!(
            "This character receives the contracts of the buyback program {program:?}. Pick another receiver under Buyback first."
        )));
    }
    sqlx::query("UPDATE reporter_findings SET character_id = NULL WHERE character_id = $1")
        .bind(character_id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    sqlx::query("DELETE FROM characters WHERE character_id = $1")
        .bind(character_id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    audit(
        &mut tx,
        actor,
        ip,
        "character.removed",
        "character",
        character_id,
        json!({ "account_id": owner, "character": name, "by": by, "esi_grant": held.is_some() }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    state.token_cache.forget(character_id);
    if let Some(held) = held {
        crate::emergency::spawn_revoke_character(state, actor, held);
    }
    settle(state, owner, ip).await;
    Ok(())
}

/// Re-evaluates an account's state after a change has committed. A failure here is logged,
/// not returned: the change is done, and an error would invite a retry that then 404s. The
/// hourly state run catches up.
async fn settle(state: &AppState, account: Uuid, ip: Option<IpAddr>) {
    if let Err(e) = crate::state_engine::evaluate_account_state(&state.db, account, ip).await {
        tracing::warn!(error = %e, %account, "Could not re-evaluate the account after the change");
    }
}

async fn admin_remove_character(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path((id, character_id)): Path<(Uuid, i64)>,
) -> Result<StatusCode, AdminError> {
    require_manage_of(&state, &viewer, &headers, id, "character.remove").await?;
    remove_character(&state, viewer.account_id, ip, id, character_id, "admin").await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A pilot removes one of their own alts on Characters.
async fn own_remove_character(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path(character_id): Path<i64>,
) -> Result<StatusCode, AdminError> {
    session::require_same_origin(&headers, &state.config.public_origin())?;
    crate::mfa::require_step_up(&state, &viewer, crate::mfa::Level::Any, "character.remove")
        .await?;
    remove_character(
        &state,
        viewer.account_id,
        ip,
        viewer.account_id,
        character_id,
        "owner",
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// Moving a character
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct MoveInput {
    to: Uuid,
}

/// Rows that belong to a character but also name its account. They follow the character.
const FOLLOW_CHARACTER: [&str; 5] = [
    "UPDATE scope_consents SET account_id = $2 WHERE character_id = $1",
    "UPDATE hr_snapshots SET account_id = $2 WHERE character_id = $1",
    "UPDATE reporter_findings SET account_id = $2 WHERE character_id = $1",
    "UPDATE esi_token_loans SET account_id = $2 WHERE character_id = $1",
    "UPDATE blacklist_entries SET account_id = $2 WHERE source = 'sovrel' AND entity_id = $1",
];

async fn move_character(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path((from, character_id)): Path<(Uuid, i64)>,
    Json(input): Json<MoveInput>,
) -> Result<StatusCode, AdminError> {
    require_manage_of(&state, &viewer, &headers, from, "character.move").await?;
    let to = input.to;
    if to == from {
        return Err(bad("Pick another account"));
    }
    if to == viewer.account_id {
        return Err(bad(
            "You can't move a character into your own account. Ask another admin.",
        ));
    }
    let dest = target(&state.db, to).await?;
    if dest.blacklisted {
        return Err(bad("That account is blacklisted"));
    }
    if dest.is_superadmin && !viewer.is_superadmin {
        return Err((
            StatusCode::FORBIDDEN,
            "Only a superadmin can move a character to a superadmin's account".into(),
        ));
    }
    let mut tx = state.db.begin().await.map_err(db_error)?;
    lock_character(&mut tx, character_id).await?;
    lock_accounts(&mut tx, &[from, to]).await?;
    let row: Option<(String, i64)> = sqlx::query_as(
        "SELECT character_name,
                (SELECT COUNT(*) FROM characters WHERE account_id = $2)
         FROM characters WHERE character_id = $1 AND account_id = $2 FOR UPDATE",
    )
    .bind(character_id)
    .bind(from)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?;
    let Some((name, count)) = row else {
        return Err(not_found("Character"));
    };
    if count <= 1 {
        return Err(bad(
            "This is the account's only character. Merge the two accounts instead.",
        ));
    }
    sqlx::query(
        "UPDATE characters SET account_id = $2, is_main = FALSE, updated_at = NOW()
         WHERE character_id = $1",
    )
    .bind(character_id)
    .bind(to)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    for sql in FOLLOW_CHARACTER {
        sqlx::query(sql)
            .bind(character_id)
            .bind(to)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
    }
    // One memorial per account: it follows only if the other account has none.
    sqlx::query(
        "UPDATE memorials SET account_id = CASE
             WHEN EXISTS (SELECT 1 FROM memorials WHERE account_id = $2) THEN NULL ELSE $2 END
         WHERE character_id = $1 AND account_id IS NOT NULL",
    )
    .bind(character_id)
    .bind(to)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    // It may have been the main of the account it left.
    crate::state_engine::ensure_main(&mut tx, from)
        .await
        .map_err(db_error)?;
    crate::discord::queue_sync(&mut tx, from)
        .await
        .map_err(db_error)?;
    crate::discord::queue_sync(&mut tx, to)
        .await
        .map_err(db_error)?;
    audit(
        &mut tx,
        viewer.account_id,
        ip,
        "character.moved",
        "character",
        character_id,
        json!({ "from": from, "to": to, "character": name }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    for account in [from, to] {
        settle(&state, account, ip).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// Merging two accounts
// ---------------------------------------------------------------------------

/// Every table deleted with an account (`ON DELETE CASCADE`), and what a merge does with the
/// rows of the account that goes. "moved" tables are handled in `merge_into`; "dropped" ones
/// go with the account. A database test fails when a table is missing here.
/// Every `ON DELETE SET NULL` column pointing at `accounts`, as `table.column`. `merge_into`
/// points each at the account that stays (except the append-only audit log). A database test
/// fails when the schema gains or loses one, so a new column is a choice, not a surprise.
#[cfg(test)]
const MERGE_SET_NULL: &[&str] = &[
    "accounts.state_override_by",
    "accounts.suspended_by",
    "addon_discord.set_by",
    "addons.installed_by",
    "audit_logs.actor_account_id",
    "blacklist_entries.account_id",
    "blacklist_entries.added_by_account",
    "buyback_programs.updated_by",
    "corp_wallet_sources.connected_by",
    "doctrines.created_by",
    "doctrines.updated_by",
    "emergency_revoke_jobs.actor_account_id",
    "fleet_paps.recorded_by",
    "fleets.created_by",
    "group_membership_blocks.blocked_by",
    "group_memberships.added_by",
    "group_requests.reviewed_by",
    "home_posts.author_account_id",
    "home_posts.edited_by",
    "hr_applications.claimed_by",
    "hr_applications.decided_by",
    "hr_review_events.actor_id",
    "hr_reviews.claimed_by",
    "import_files.decided_by",
    "import_files.uploaded_by",
    "memorials.account_id",
    "memorials.created_by",
    "memorials.updated_by",
    "oidc_clients.created_by",
    "oidc_setup_codes.created_by",
    "oidc_webhooks.set_by",
    "recruitment_pages.updated_by",
    "reporter_findings.status_changed_by",
    "reporter_list_entries.added_by",
    "reporter_rules.created_by",
    "reporter_rules.updated_by",
    "srp_requests.decided_by",
    "srp_requests.paid_by",
    "structure_sources.connected_by",
    "timer_webhooks.set_by",
    "timers.created_by",
    "timers.updated_by",
    "tunnel_config.created_by",
];

#[cfg(test)]
const MERGE_CASCADE: &[(&str, &str)] = &[
    ("characters", "moved"),
    ("scope_consents", "moved"),
    ("hr_snapshots", "moved"),
    ("reporter_findings", "moved"),
    ("esi_token_loans", "moved"),
    ("buyback_quotes", "moved"),
    ("srp_requests", "moved"),
    ("hr_applications", "moved"),
    ("hr_review_events", "moved"),
    ("addon_uploads", "moved"),
    ("reporter_alerts_sent", "moved"),
    ("reporter_items_seen", "moved"),
    ("sharing_off", "moved unless the other account has it"),
    ("group_memberships", "moved unless the other account has it"),
    (
        "group_membership_blocks",
        "moved unless the other account has it",
    ),
    ("group_rule_grace", "moved unless the other account has it"),
    (
        "group_requests",
        "moved unless the other account has one pending",
    ),
    ("hr_reviews", "moved unless the other account has one"),
    (
        "reporter_summaries",
        "dropped: worked out again on the next run",
    ),
    (
        "account_menu_layouts",
        "dropped: the other account keeps its own",
    ),
    ("sessions", "dropped: signed out"),
    (
        "mfa_totp",
        "dropped: the other account keeps its own factors",
    ),
    ("mfa_webauthn_credentials", "dropped"),
    ("mfa_challenges", "dropped"),
    ("mfa_failures", "dropped"),
    ("oidc_auth_codes", "dropped: apps sign in again"),
    ("oidc_access_tokens", "dropped"),
    ("oidc_refresh_tokens", "dropped"),
    ("oidc_grants", "dropped"),
    ("oidc_transactions", "dropped"),
    ("local_admins", "never: only EVE accounts merge"),
];

/// Plain moves of the account that goes (`$1`) to the one that stays (`$2`).
const MERGE_MOVES: [&str; 17] = [
    "UPDATE scope_consents SET account_id = $2 WHERE account_id = $1",
    "UPDATE hr_snapshots SET account_id = $2 WHERE account_id = $1",
    "UPDATE reporter_findings SET account_id = $2 WHERE account_id = $1",
    "UPDATE esi_token_loans SET account_id = $2 WHERE account_id = $1",
    "UPDATE blacklist_entries SET account_id = $2 WHERE account_id = $1",
    "UPDATE buyback_quotes SET account_id = $2 WHERE account_id = $1",
    "UPDATE srp_requests SET account_id = $2 WHERE account_id = $1",
    "UPDATE hr_applications SET account_id = $2 WHERE account_id = $1",
    "UPDATE hr_review_events SET account_id = $2 WHERE account_id = $1",
    "UPDATE addon_uploads SET created_by = $2 WHERE created_by = $1",
    "UPDATE reporter_alerts_sent SET account_id = $2 WHERE account_id = $1",
    "UPDATE reporter_items_seen SET account_id = $2 WHERE account_id = $1",
    "UPDATE sharing_off a SET account_id = $2 WHERE account_id = $1
       AND NOT EXISTS (SELECT 1 FROM sharing_off b WHERE b.account_id = $2
                       AND (b.addon_id = a.addon_id OR b.client_id = a.client_id))",
    "UPDATE group_memberships a SET account_id = $2 WHERE account_id = $1
       AND NOT EXISTS (SELECT 1 FROM group_memberships b WHERE b.account_id = $2 AND b.group_id = a.group_id)",
    "UPDATE group_membership_blocks a SET account_id = $2 WHERE account_id = $1
       AND NOT EXISTS (SELECT 1 FROM group_membership_blocks b WHERE b.account_id = $2 AND b.group_id = a.group_id)",
    "UPDATE group_rule_grace a SET account_id = $2 WHERE account_id = $1
       AND NOT EXISTS (SELECT 1 FROM group_rule_grace b WHERE b.account_id = $2 AND b.group_id = a.group_id)",
    "UPDATE hr_reviews SET account_id = $2 WHERE account_id = $1
       AND NOT EXISTS (SELECT 1 FROM hr_reviews WHERE account_id = $2)",
];

#[derive(Deserialize)]
struct MergeInput {
    /// The account that stays.
    into: Uuid,
    confirm: String,
}

#[derive(Serialize)]
struct Merged {
    characters: u64,
}

/// `POST /admin/users/{id}/merge`: account `id` goes, `into` stays.
async fn merge(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<MergeInput>,
) -> Result<Json<Merged>, AdminError> {
    let source = require_manage_of(&state, &viewer, &headers, id, "account.merge").await?;
    if !phrase_ok(&input.confirm, MERGE_PHRASE) {
        return Err(bad(format!("Type {MERGE_PHRASE} to merge the accounts")));
    }
    if input.into == id {
        return Err(bad("Pick another account"));
    }
    if id == viewer.account_id || input.into == viewer.account_id {
        return Err(bad(
            "You can't merge your own account, either way. Ask another admin.",
        ));
    }
    if source.is_superadmin {
        return Err(bad(
            "A superadmin's account can't be merged away. Merge the other account into it.",
        ));
    }
    let dest = target(&state.db, input.into).await?;
    if dest.is_superadmin && !viewer.is_superadmin {
        return Err((
            StatusCode::FORBIDDEN,
            "Only a superadmin can merge into a superadmin's account".into(),
        ));
    }
    if source.blacklisted || dest.blacklisted {
        return Err(bad("A blacklisted account can't be merged"));
    }
    // Both linked to Discord: the one that goes loses its roles once the merge has committed
    // (not before: a merge that fails must leave both accounts as they were); the other is
    // synced after.
    let strip: Option<i64> = sqlx::query_scalar(
        "SELECT g.discord_id FROM accounts g, accounts s
         WHERE g.id = $1 AND s.id = $2
           AND g.discord_id IS NOT NULL AND s.discord_id IS NOT NULL",
    )
    .bind(id)
    .bind(input.into)
    .fetch_optional(&state.db)
    .await
    .map_err(db_error)?;
    let mut tx = state.db.begin().await.map_err(db_error)?;
    let characters = merge_into(&mut tx, id, input.into).await?;
    crate::discord::queue_sync(&mut tx, input.into)
        .await
        .map_err(db_error)?;
    audit(
        &mut tx,
        viewer.account_id,
        ip,
        "account.merged",
        "account",
        input.into,
        json!({ "account_id": input.into, "from": id, "characters": characters }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    if let Some(discord_id) = strip {
        crate::discord::strip_user(&state, discord_id).await;
    }
    settle(&state, input.into, ip).await;
    Ok(Json(Merged { characters }))
}

#[derive(sqlx::FromRow)]
struct DiscordLink {
    discord_id: i64,
    discord_nick: Option<String>,
    discord_username: Option<String>,
    discord_avatar: Option<String>,
    discord_linked_at: Option<DateTime<Utc>>,
}

/// Moves everything of `from` to `into`, then deletes `from`. Returns the characters moved.
pub(crate) async fn merge_into(tx: &mut Tx<'_>, from: Uuid, into: Uuid) -> Result<u64, AdminError> {
    lock_accounts(tx, &[from, into]).await?;
    let ids: Vec<i64> = sqlx::query_scalar(
        "SELECT character_id FROM characters WHERE account_id = $1 ORDER BY character_id",
    )
    .bind(from)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    for id in &ids {
        lock_character(tx, *id).await?;
    }
    let clash: Option<String> = sqlx::query_scalar(
        "SELECT u.name FROM hr_applications a JOIN hr_applications b
             ON b.org_unit_id = a.org_unit_id AND b.status IN ('new', 'claimed')
         JOIN org_units u ON u.id = a.org_unit_id
         WHERE a.account_id = $1 AND b.account_id = $2 AND a.status IN ('new', 'claimed')
         LIMIT 1",
    )
    .bind(from)
    .bind(into)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    if let Some(unit) = clash {
        return Err(bad(format!(
            "Both accounts have an open application to {unit}. Decide one of them first."
        )));
    }
    let moved = sqlx::query(
        "UPDATE characters SET account_id = $2, is_main = FALSE, updated_at = NOW()
         WHERE account_id = $1",
    )
    .bind(from)
    .bind(into)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?
    .rows_affected();
    for sql in MERGE_MOVES {
        sqlx::query(sql)
            .bind(from)
            .bind(into)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
    }
    // One memorial per account.
    sqlx::query(
        "UPDATE memorials SET account_id = CASE
             WHEN EXISTS (SELECT 1 FROM memorials WHERE account_id = $2) THEN NULL ELSE $2 END
         WHERE account_id = $1",
    )
    .bind(from)
    .bind(into)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    // A pending request for a group the account now joins is moot.
    sqlx::query(
        "DELETE FROM group_requests r WHERE r.account_id = $1 AND r.status = 'pending'
           AND EXISTS (SELECT 1 FROM group_requests o
                       WHERE o.account_id = $2 AND o.group_id = r.group_id AND o.status = 'pending')",
    )
    .bind(from)
    .bind(into)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    sqlx::query("UPDATE group_requests SET account_id = $2 WHERE account_id = $1")
        .bind(from)
        .bind(into)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    // Who did what ("created by", "decided by") now points at the account that stays, rather
    // than at nobody once the other is deleted. The audit log is append-only and is left as it
    // is: its entries keep the old account's ID, and `account.merged` links the two.
    let set_null: Vec<(String, String)> = sqlx::query_as(
        "SELECT c.conrelid::regclass::text, quote_ident(a.attname)
         FROM pg_constraint c
         JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = ANY (c.conkey)
         WHERE c.contype = 'f' AND c.confrelid = 'accounts'::regclass AND c.confdeltype = 'n'
           AND c.conrelid <> 'audit_logs'::regclass
         ORDER BY 1, 2",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    for (table, column) in set_null {
        let sql = format!("UPDATE {table} SET {column} = $2 WHERE {column} = $1");
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(from)
            .bind(into)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
    }
    // The Discord link carries over when the account that stays has none. Cleared on the
    // account that goes first: `discord_id` is unique.
    let carried: Option<DiscordLink> = sqlx::query_as(
        "UPDATE accounts g SET discord_id = NULL
             FROM accounts g0
             WHERE g.id = $1 AND g0.id = g.id AND g0.discord_id IS NOT NULL
               AND (SELECT discord_id FROM accounts WHERE id = $2) IS NULL
             RETURNING g0.discord_id, g0.discord_nick, g0.discord_username, g0.discord_avatar,
                       g0.discord_linked_at",
    )
    .bind(from)
    .bind(into)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    if let Some(link) = carried {
        sqlx::query(
            "UPDATE accounts SET discord_id = $2, discord_nick = $3, discord_username = $4,
                    discord_avatar = $5, discord_linked_at = $6
             WHERE id = $1",
        )
        .bind(into)
        .bind(link.discord_id)
        .bind(link.discord_nick)
        .bind(link.discord_username)
        .bind(link.discord_avatar)
        .bind(link.discord_linked_at)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    }
    sqlx::query(
        "UPDATE accounts a SET last_login_at = GREATEST(a.last_login_at, g.last_login_at),
                updated_at = NOW()
         FROM accounts g WHERE a.id = $2 AND g.id = $1",
    )
    .bind(from)
    .bind(into)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    sqlx::query("DELETE FROM accounts WHERE id = $1")
        .bind(from)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    crate::state_engine::ensure_main(tx, into)
        .await
        .map_err(db_error)?;
    Ok(moved)
}

// ---------------------------------------------------------------------------
// Deleting an account
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ConfirmInput {
    confirm: String,
}

/// Deletes someone else's account, as their own Erase would.
async fn delete_account(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<ConfirmInput>,
) -> Result<StatusCode, AdminError> {
    require_manage_of(&state, &viewer, &headers, id, "account.delete").await?;
    if !phrase_ok(&input.confirm, DELETE_PHRASE) {
        return Err(bad(format!("Type {DELETE_PHRASE} to delete this account")));
    }
    if id == viewer.account_id {
        return Err(bad(
            "You can't delete your own account here. Use Erase on your Account page.",
        ));
    }
    let characters: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM characters WHERE account_id = $1")
            .bind(id)
            .fetch_one(&state.db)
            .await
            .map_err(db_error)?;
    let mut tx = state.db.begin().await.map_err(db_error)?;
    audit(
        &mut tx,
        viewer.account_id,
        ip,
        "account.deleted",
        "account",
        id,
        json!({ "account_id": id, "characters": characters }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    crate::api::erase_account(&state, viewer.account_id, id, ip).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// Suspending an account
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct SuspendInput {
    reason: String,
    /// Empty: until lifted.
    until: Option<DateTime<Utc>>,
}

/// Signs the account out, ends its apps' access, and keeps it from signing in or holding
/// Discord roles until the date given or until lifted. Its characters, groups and data stay.
async fn suspend(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<SuspendInput>,
) -> Result<StatusCode, AdminError> {
    require_manage_of(&state, &viewer, &headers, id, "account.suspend").await?;
    if id == viewer.account_id {
        return Err(bad("You can't suspend your own account"));
    }
    let reason = input.reason.trim();
    if reason.is_empty() || reason.chars().count() > 2000 {
        return Err(bad("Give a reason (up to 2000 characters)"));
    }
    if input.until.is_some_and(|u| u <= Utc::now()) {
        return Err(bad("The end of the suspension must be in the future"));
    }
    let mut tx = state.db.begin().await.map_err(db_error)?;
    sqlx::query(
        "UPDATE accounts SET is_active = FALSE, suspended_at = COALESCE(suspended_at, NOW()),
                suspended_until = $2, suspended_reason = $3, suspended_by = $4, updated_at = NOW()
         WHERE id = $1",
    )
    .bind(id)
    .bind(input.until)
    .bind(reason)
    .bind(viewer.account_id)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    let sessions = sqlx::query("DELETE FROM sessions WHERE account_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?
        .rows_affected();
    crate::emergency::revoke_oidc_tx(&mut tx, Some(id))
        .await
        .map_err(db_error)?;
    crate::discord::queue_sync(&mut tx, id)
        .await
        .map_err(db_error)?;
    audit(
        &mut tx,
        viewer.account_id,
        ip,
        "account.suspended",
        "account",
        id,
        json!({ "account_id": id, "reason": reason, "until": input.until, "sessions": sessions }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn lift_suspension(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AdminError> {
    require_manage_of(&state, &viewer, &headers, id, "account.suspend").await?;
    let mut tx = state.db.begin().await.map_err(db_error)?;
    let lifted = lift(&mut tx, id).await.map_err(db_error)?;
    if !lifted {
        return Err(bad("This account isn't suspended"));
    }
    audit(
        &mut tx,
        viewer.account_id,
        ip,
        "account.suspension_lifted",
        "account",
        id,
        json!({ "account_id": id }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Ends a suspension. `false` when the account wasn't suspended.
async fn lift(tx: &mut Tx<'_>, id: Uuid) -> Result<bool, sqlx::Error> {
    let lifted = sqlx::query(
        "UPDATE accounts SET is_active = TRUE, suspended_at = NULL, suspended_until = NULL,
                suspended_reason = NULL, suspended_by = NULL, updated_at = NOW()
         WHERE id = $1 AND suspended_at IS NOT NULL",
    )
    .bind(id)
    .execute(&mut **tx)
    .await?
    .rows_affected()
        > 0;
    if lifted {
        crate::discord::queue_sync(tx, id).await?;
    }
    Ok(lifted)
}

/// Lifts the suspensions that have run out (hourly, and at sign-in). Returns how many.
pub async fn lift_expired(db: &sqlx::PgPool, only: Option<Uuid>) -> Result<u64, sqlx::Error> {
    let mut tx = db.begin().await?;
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM accounts
         WHERE suspended_at IS NOT NULL AND suspended_until <= NOW()
           AND ($1::uuid IS NULL OR id = $1)
         FOR UPDATE",
    )
    .bind(only)
    .fetch_all(&mut *tx)
    .await?;
    for id in &ids {
        lift(&mut tx, *id).await?;
        sqlx::query(
            "INSERT INTO audit_logs (actor_account_id, action, target_type, target_id, metadata)
             VALUES (NULL, 'account.suspension_ended', 'account', $1, $2)",
        )
        .bind(id.to_string())
        .bind(json!({ "account_id": id }))
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(ids.len() as u64)
}

/// Why this account may not sign in, if it may not: suspended, or disabled (imported from
/// Alliance Auth as inactive). A suspension that has run out is lifted first.
pub async fn sign_in_refusal(
    db: &sqlx::PgPool,
    account: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    lift_expired(db, Some(account)).await?;
    #[derive(sqlx::FromRow)]
    struct Row {
        is_active: bool,
        suspended: bool,
        suspended_until: Option<DateTime<Utc>>,
    }
    let row: Option<Row> = sqlx::query_as(
        "SELECT is_active, suspended_at IS NOT NULL AS suspended, suspended_until
         FROM accounts WHERE id = $1",
    )
    .bind(account)
    .fetch_optional(db)
    .await?;
    let row = row.map(|r| (r.is_active, r.suspended, r.suspended_until));
    Ok(match row {
        Some((false, true, Some(until))) => Some(format!(
            "This account is suspended until {} UTC. Contact your leadership.",
            until.format("%Y-%m-%d %H:%M")
        )),
        Some((false, true, None)) => {
            Some("This account is suspended. Contact your leadership.".into())
        }
        Some((false, false, _)) => {
            Some("This account is disabled. Contact your leadership.".into())
        }
        _ => None,
    })
}

// ---------------------------------------------------------------------------
// Resetting MFA
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct Reset {
    keys: u64,
    totp: u64,
}

/// Removes every passkey and authenticator app of an account, for a pilot who lost theirs.
/// A superadmin, confirming with a passkey; not on their own account.
async fn reset_mfa(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Reset>, AdminError> {
    session::require_same_origin(&headers, &state.config.public_origin())?;
    if !viewer.is_superadmin {
        return Err((
            StatusCode::FORBIDDEN,
            "Only a superadmin can do that".into(),
        ));
    }
    if id == viewer.account_id {
        return Err(bad("Manage your own factors under Security"));
    }
    target(&state.db, id).await?;
    crate::mfa::require_step_up(&state, &viewer, crate::mfa::Level::WebAuthn, "mfa.reset").await?;
    let (keys, totp) =
        crate::mfa::reset_account(&state.db, id, Some(viewer.account_id), ip, "admin")
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(Reset { keys, totp }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database_url() -> Option<String> {
        match std::env::var("DATABASE_URL") {
            Ok(url) if !url.trim().is_empty() => Some(url),
            _ => {
                if std::env::var("CI").is_ok_and(|v| v.eq_ignore_ascii_case("true")) {
                    panic!("DATABASE_URL is unset and CI=true: the account tool tests must run");
                }
                eprintln!("DATABASE_URL not set; skipping");
                None
            }
        }
    }

    async fn db() -> Option<(sqlx::PgPool, sqlx::PgConnection)> {
        let url = database_url()?;
        let lock = crate::exclusive_db_test(&url).await;
        let db = sqlx::PgPool::connect(&url).await.expect("connect");
        sqlx::migrate!("../../migrations")
            .run(&db)
            .await
            .expect("migrate");
        Some((db, lock))
    }

    async fn account(db: &sqlx::PgPool) -> Uuid {
        sqlx::query_scalar("INSERT INTO accounts DEFAULT VALUES RETURNING id")
            .fetch_one(db)
            .await
            .unwrap()
    }

    async fn character(db: &sqlx::PgPool, id: i64, account: Uuid, main: bool) {
        sqlx::query("DELETE FROM characters WHERE character_id = $1")
            .bind(id)
            .execute(db)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO characters (character_id, account_id, character_name, owner_hash, is_main, corporation_id)
             VALUES ($1, $2, $3, 'h', $4, 9800000001)",
        )
        .bind(id)
        .bind(account)
        .bind(format!("Example Pilot {id}"))
        .bind(main)
        .execute(db)
        .await
        .unwrap();
    }

    #[test]
    fn phrases_are_exact() {
        assert!(phrase_ok(" MERGE ", MERGE_PHRASE));
        assert!(!phrase_ok("merge", MERGE_PHRASE));
        assert!(!phrase_ok("", DELETE_PHRASE));
    }

    /// A new table deleted with an account must say what a merge does with it, or a merge
    /// would silently delete that pilot's rows.
    #[tokio::test]
    async fn every_account_table_has_a_merge_rule() {
        let Some((db, _lock)) = db().await else {
            return;
        };
        let cascading: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT c.conrelid::regclass::text FROM pg_constraint c
             WHERE c.contype = 'f' AND c.confrelid = 'accounts'::regclass AND c.confdeltype = 'c'
             ORDER BY 1",
        )
        .fetch_all(&db)
        .await
        .unwrap();
        let missing: Vec<&String> = cascading
            .iter()
            .filter(|t| !MERGE_CASCADE.iter().any(|(name, _)| name == t))
            .collect();
        assert!(
            missing.is_empty(),
            "add these tables to MERGE_CASCADE (and move their rows in merge_into if they should survive): {missing:?}"
        );
    }

    #[tokio::test]
    async fn every_set_null_column_is_known() {
        let Some((db, _lock)) = db().await else {
            return;
        };
        let found: Vec<String> = sqlx::query_scalar(
            "SELECT c.conrelid::regclass::text || '.' || a.attname FROM pg_constraint c
             JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = ANY (c.conkey)
             WHERE c.contype = 'f' AND c.confrelid = 'accounts'::regclass AND c.confdeltype = 'n'
             ORDER BY 1",
        )
        .fetch_all(&db)
        .await
        .unwrap();
        let known: Vec<String> = MERGE_SET_NULL.iter().map(|s| s.to_string()).collect();
        assert_eq!(
            found, known,
            "a merge points these at the account that stays; update MERGE_SET_NULL (and handle \
             the column in merge_into if it shouldn't follow)"
        );
    }

    #[tokio::test]
    async fn merge_moves_characters_groups_and_history() {
        let Some((db, _lock)) = db().await else {
            return;
        };
        let stays = account(&db).await;
        let goes = account(&db).await;
        character(&db, 9_100_000_501, stays, true).await;
        character(&db, 9_100_000_502, goes, true).await;
        character(&db, 9_100_000_503, goes, false).await;
        sqlx::query("DELETE FROM groups WHERE slug = 'merge-test-group'")
            .execute(&db)
            .await
            .unwrap();
        let group: Uuid = sqlx::query_scalar(
            "INSERT INTO groups (slug, name) VALUES ('merge-test-group', 'Merge test group') RETURNING id",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        for a in [stays, goes] {
            sqlx::query("INSERT INTO group_memberships (group_id, account_id) VALUES ($1, $2)")
                .bind(group)
                .bind(a)
                .execute(&db)
                .await
                .unwrap();
        }

        let mut tx = db.begin().await.unwrap();
        let moved = merge_into(&mut tx, goes, stays).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(moved, 2);

        let mains: Vec<(i64, bool)> = sqlx::query_as(
            "SELECT character_id, is_main FROM characters WHERE account_id = $1 ORDER BY 1",
        )
        .bind(stays)
        .fetch_all(&db)
        .await
        .unwrap();
        assert_eq!(
            mains,
            vec![
                (9_100_000_501, true),
                (9_100_000_502, false),
                (9_100_000_503, false)
            ],
            "the account that stays keeps its main"
        );
        let gone: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM accounts WHERE id = $1)")
            .bind(goes)
            .fetch_one(&db)
            .await
            .unwrap();
        assert!(!gone);
        let members: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM group_memberships WHERE group_id = $1")
                .bind(group)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(members, 1, "one membership, not a duplicate");
        sqlx::query("DELETE FROM groups WHERE id = $1")
            .bind(group)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("DELETE FROM accounts WHERE id = $1")
            .bind(stays)
            .execute(&db)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn suspension_blocks_sign_in_until_it_ends() {
        let Some((db, _lock)) = db().await else {
            return;
        };
        let a = account(&db).await;
        assert_eq!(sign_in_refusal(&db, a).await.unwrap(), None);
        sqlx::query(
            "UPDATE accounts SET is_active = FALSE, suspended_at = NOW(),
                    suspended_until = NOW() + INTERVAL '1 day', suspended_reason = 'test'
             WHERE id = $1",
        )
        .bind(a)
        .execute(&db)
        .await
        .unwrap();
        let refusal = sign_in_refusal(&db, a).await.unwrap().expect("refused");
        assert!(refusal.contains("suspended until"), "{refusal}");
        sqlx::query(
            "UPDATE accounts SET suspended_until = NOW() - INTERVAL '1 minute' WHERE id = $1",
        )
        .bind(a)
        .execute(&db)
        .await
        .unwrap();
        assert_eq!(
            sign_in_refusal(&db, a).await.unwrap(),
            None,
            "a suspension that ran out is lifted at sign-in"
        );
        let active: bool = sqlx::query_scalar("SELECT is_active FROM accounts WHERE id = $1")
            .bind(a)
            .fetch_one(&db)
            .await
            .unwrap();
        assert!(active);
        sqlx::query("UPDATE accounts SET is_active = FALSE WHERE id = $1")
            .bind(a)
            .execute(&db)
            .await
            .unwrap();
        assert!(
            sign_in_refusal(&db, a)
                .await
                .unwrap()
                .is_some_and(|m| m.contains("disabled"))
        );
        sqlx::query("DELETE FROM accounts WHERE id = $1")
            .bind(a)
            .execute(&db)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn removing_an_alt_keeps_findings_and_refuses_the_main() {
        let Some((db, _lock)) = db().await else {
            return;
        };
        let vault = crate::vault::TokenVault::from_env_str(
            "1:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
        .unwrap();
        let state = crate::emergency::tests::test_state(
            db.clone(),
            vault,
            "http://127.0.0.1:9/revoke".into(),
        )
        .await;
        let a = account(&db).await;
        character(&db, 9_100_000_511, a, true).await;
        character(&db, 9_100_000_512, a, false).await;
        sqlx::query("DELETE FROM reporter_findings WHERE dedup_key = 'account-tools-test'")
            .execute(&db)
            .await
            .unwrap();
        let finding: i64 = sqlx::query_scalar(
            "INSERT INTO reporter_findings (account_id, character_id, check_name, severity, evidence, dedup_key)
             VALUES ($1, $2, 'test', 10, '{}'::jsonb, 'account-tools-test') RETURNING id",
        )
        .bind(a)
        .bind(9_100_000_512_i64)
        .fetch_one(&db)
        .await
        .unwrap();

        let main = remove_character(&state, a, None, a, 9_100_000_511, "owner")
            .await
            .unwrap_err();
        assert_eq!(main.0, StatusCode::BAD_REQUEST);
        remove_character(&state, a, None, a, 9_100_000_512, "owner")
            .await
            .unwrap();
        let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM characters WHERE account_id = $1")
            .bind(a)
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(left, 1);
        let kept: Option<Option<i64>> =
            sqlx::query_scalar("SELECT character_id FROM reporter_findings WHERE id = $1")
                .bind(finding)
                .fetch_optional(&db)
                .await
                .unwrap();
        assert_eq!(kept, Some(None), "the finding stays, without the character");
        let other = account(&db).await;
        let foreign = remove_character(&state, other, None, other, 9_100_000_511, "owner")
            .await
            .unwrap_err();
        assert_eq!(
            foreign.0,
            StatusCode::NOT_FOUND,
            "only the owner's own characters"
        );

        sqlx::query("DELETE FROM accounts WHERE id = ANY($1)")
            .bind([a, other])
            .execute(&db)
            .await
            .unwrap();
    }

    /// Erase strips pilot names from the audit log; any other change is still refused.
    #[tokio::test]
    async fn audit_names_can_be_stripped_and_nothing_else() {
        let Some((db, _lock)) = db().await else {
            return;
        };
        let a = account(&db).await;
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO audit_logs (actor_account_id, action, target_type, target_id, metadata)
             VALUES ($1, 'test.names', 'account', $1::text,
                     '{\"character_name\": \"Example Pilot\", \"pilot\": \"Example\", \"groups\": 2}'::jsonb)
             RETURNING id",
        )
        .bind(a)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(crate::api::strip_audit_names(&db, a).await.unwrap(), 1);
        let metadata: serde_json::Value =
            sqlx::query_scalar("SELECT metadata FROM audit_logs WHERE id = $1")
                .bind(id)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(metadata, json!({ "groups": 2 }));
        let other = sqlx::query("UPDATE audit_logs SET metadata = '{}'::jsonb WHERE id = $1")
            .bind(id)
            .execute(&db)
            .await;
        assert!(other.is_err(), "other metadata changes are refused");
        let action = sqlx::query("UPDATE audit_logs SET action = 'changed' WHERE id = $1")
            .bind(id)
            .execute(&db)
            .await;
        assert!(action.is_err(), "the action can't change");
        sqlx::query("DELETE FROM accounts WHERE id = $1")
            .bind(a)
            .execute(&db)
            .await
            .unwrap();
        let actor: Option<Uuid> =
            sqlx::query_scalar("SELECT actor_account_id FROM audit_logs WHERE id = $1")
                .bind(id)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(actor, None, "deleting the account still clears the actor");
    }
}
