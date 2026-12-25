// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Background-check rules. Same session as the rest of Admin → Background Checks: the signed-in
//! cookie, and the same-origin check on every write. Missing a session is 401. Missing
//! `reporter.manage` is 403. Superadmins pass that check the same way they do everywhere else.
//! Tokens in the query string are ignored. This is not the external bearer read API.

use super::{
    engine,
    schema::{self, RuleBody, StoredRule},
    starter, store,
};
use crate::{
    AppState,
    admin::{self, bad, db_error, not_found},
    client_ip::ClientIp,
    reporter::{self, MANAGE_PERMISSION, lists},
    session::{self, CurrentAccount},
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn router(state: &AppState) -> Router<AppState> {
    crate::rbac::require_perm(
        state,
        &[MANAGE_PERMISSION],
        Router::new()
            .route("/reporter/rules", get(list_rules).post(create_rule))
            .route("/reporter/rules/catalog", get(catalog))
            .route("/reporter/rules/export", get(export_rules))
            .route("/reporter/rules/import", post(import_rules))
            .route("/reporter/rules/starter", post(import_starter))
            .route("/reporter/rules/test", post(test_rule))
            .route("/reporter/rules/characters", get(search_characters))
            .route(
                "/reporter/rules/{id}",
                get(get_rule).put(update_rule).delete(delete_rule),
            )
            .route("/reporter/rules/{id}/enabled", post(set_enabled)),
    )
}

pub(crate) fn authorize(viewer: &CurrentAccount) -> Result<(), admin::AdminError> {
    if viewer.has_permission(MANAGE_PERMISSION) {
        Ok(())
    } else {
        Err((StatusCode::FORBIDDEN, "Missing required permission".into()))
    }
}

fn guard_write(
    state: &AppState,
    viewer: &CurrentAccount,
    headers: &HeaderMap,
) -> Result<(), admin::AdminError> {
    session::require_same_origin(headers, &state.config.public_origin())?;
    authorize(viewer)
}

async fn list_rules(
    State(state): State<AppState>,
    viewer: CurrentAccount,
) -> Result<Json<Value>, admin::AdminError> {
    authorize(&viewer)?;
    let rules = store::list(&state.db).await.map_err(db_error)?;
    let starter_on = starter_status(&state).await?;
    Ok(Json(json!({
        "permission": MANAGE_PERMISSION,
        "starter": starter_on,
        "rules": rules.into_iter().map(|r| json!({
            "id": r.id,
            "pack_key": r.pack_key,
            "pack_name": r.pack_name,
            "name": r.name,
            "description": r.description,
            "severity": r.severity,
            "scope": r.scope,
            "enabled": r.enabled,
            "logic": r.logic,
            "version": r.version,
            "updated_at": r.updated_at,
            "last_matched_at": r.last_matched_at,
            "last_matched_count": r.last_matched_count,
        })).collect::<Vec<_>>(),
    })))
}

async fn starter_status(state: &AppState) -> Result<Value, admin::AdminError> {
    let row: Option<(i64, i64)> = sqlx::query_as(
        "SELECT COUNT(*), COUNT(*) FILTER (WHERE r.enabled)
         FROM reporter_rules r
         JOIN reporter_rule_packs p ON p.id = r.pack_id
         WHERE p.key = 'starter'",
    )
    .fetch_optional(&state.db)
    .await
    .map_err(db_error)?;
    let (total, enabled) = row.unwrap_or((0, 0));
    Ok(json!({
        "imported": total > 0,
        "total": total,
        "enabled": enabled,
    }))
}

async fn catalog(viewer: CurrentAccount) -> Result<Json<Value>, admin::AdminError> {
    authorize(&viewer)?;
    Ok(Json(schema::catalog()))
}

async fn get_rule(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, admin::AdminError> {
    authorize(&viewer)?;
    let rule = store::get(&state.db, id)
        .await
        .map_err(db_error)?
        .ok_or_else(|| not_found("Rule"))?;
    Ok(Json(rule_json(&rule)))
}

fn rule_json(rule: &StoredRule) -> Value {
    json!({
        "id": rule.id,
        "name": rule.name,
        "description": rule.description,
        "severity": rule.severity(),
        "scope": rule.scope,
        "enabled": rule.enabled,
        "logic": rule.logic,
        "version": rule.version,
    })
}

async fn create_rule(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Json<Value>, admin::AdminError> {
    guard_write(&state, &viewer, &headers)?;
    let rule = schema::parse_rule(&body).map_err(bad)?;
    let id = store::create(&state.db, viewer.account_id, ip, &rule).await?;
    Ok(Json(json!({ "id": id })))
}

async fn update_rule(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<Value>,
) -> Result<StatusCode, admin::AdminError> {
    guard_write(&state, &viewer, &headers)?;
    let rule = schema::parse_rule(&body).map_err(bad)?;
    store::update(&state.db, viewer.account_id, ip, id, &rule).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct EnabledBody {
    enabled: bool,
}

async fn set_enabled(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<EnabledBody>,
) -> Result<StatusCode, admin::AdminError> {
    guard_write(&state, &viewer, &headers)?;
    store::set_enabled(&state.db, viewer.account_id, ip, id, body.enabled).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_rule(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, admin::AdminError> {
    guard_write(&state, &viewer, &headers)?;
    store::delete(&state.db, viewer.account_id, ip, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct ExportQuery {
    pack: Option<String>,
}

async fn export_rules(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    Query(q): Query<ExportQuery>,
) -> Result<Json<Value>, admin::AdminError> {
    authorize(&viewer)?;
    let pack = store::export_pack(&state.db, q.pack.as_deref())
        .await
        .map_err(db_error)?;
    Ok(Json(pack.to_json()))
}

async fn import_rules(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Json<Value>, admin::AdminError> {
    guard_write(&state, &viewer, &headers)?;
    let pack = schema::parse_pack(&body).map_err(bad)?;
    let stats = store::import_pack(&state.db, viewer.account_id, ip, &pack, None).await?;
    Ok(Json(json!({
        "created": stats.created,
        "updated": stats.updated,
    })))
}

#[derive(Deserialize)]
struct StarterBody {
    #[serde(default)]
    enable: bool,
}

async fn import_starter(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Json(body): Json<StarterBody>,
) -> Result<Json<Value>, admin::AdminError> {
    guard_write(&state, &viewer, &headers)?;
    let pack = starter::pack();
    let force = body.enable.then_some(true);
    let stats = store::import_pack(&state.db, viewer.account_id, ip, &pack, force).await?;
    Ok(Json(json!({
        "created": stats.created,
        "updated": stats.updated,
        "enabled": body.enable,
    })))
}

#[derive(Deserialize)]
struct TestBody {
    character_id: i64,
    rule_id: Option<Uuid>,
    rule: Option<Value>,
}

async fn test_rule(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Json(body): Json<TestBody>,
) -> Result<Json<Value>, admin::AdminError> {
    guard_write(&state, &viewer, &headers)?;
    let draft = match (&body.rule, body.rule_id) {
        (Some(raw), _) => schema::parse_rule(raw).map_err(bad)?,
        (None, Some(id)) => {
            let stored = store::get(&state.db, id)
                .await
                .map_err(db_error)?
                .ok_or_else(|| not_found("Rule"))?;
            let severity = stored.severity();
            RuleBody {
                name: stored.name,
                description: stored.description,
                severity,
                scope: stored.scope,
                enabled: stored.enabled,
                logic: stored.logic,
            }
        }
        (None, None) => return Err(bad("Send a rule or a rule_id")),
    };
    let stored = StoredRule {
        id: body.rule_id.unwrap_or_else(Uuid::nil),
        name: draft.name.clone(),
        description: draft.description.clone(),
        severity: draft.severity.code(),
        scope: draft.scope,
        enabled: draft.enabled,
        logic: draft.logic.clone(),
        version: 0,
    };
    let config = reporter::load_config(&state.db).await.map_err(db_error)?;
    let lists = lists::build(&state.db, &config).await.map_err(db_error)?;
    let preview = engine::preview(&state.db, &config, &lists, body.character_id, &stored)
        .await
        .map_err(bad)?;
    let mut tx = state.db.begin().await.map_err(db_error)?;
    admin::audit(
        &mut tx,
        viewer.account_id,
        ip,
        "reporter.rule_tested",
        "character",
        body.character_id,
        json!({
            "rule_id": body.rule_id,
            "matched": preview.matched,
        }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(Json(json!({
        "matched": preview.matched,
        "character_id": preview.character_id,
        "character_name": preview.character_name,
        "summary": preview.summary,
        "notes": preview.notes,
        "steps": preview.steps.iter().map(|s| json!({
            "label": s.label,
            "matched": s.matched,
            "detail": s.detail,
            "note": s.note,
        })).collect::<Vec<_>>(),
    })))
}

#[derive(Deserialize)]
struct SearchQuery {
    q: Option<String>,
}

async fn search_characters(
    State(state): State<AppState>,
    viewer: CurrentAccount,
    Query(q): Query<SearchQuery>,
) -> Result<Json<Vec<Value>>, admin::AdminError> {
    authorize(&viewer)?;
    let q = q.q.unwrap_or_default();
    let q = q.trim();
    if q.chars().count() < 2 {
        return Ok(Json(Vec::new()));
    }
    let id = q.parse::<i64>().ok();
    let like = like_pattern(q);
    let rows: Vec<(i64, String, Uuid)> = sqlx::query_as(
        "SELECT character_id, character_name, account_id FROM characters
         WHERE character_name ILIKE $1 ESCAPE '\\' OR character_id = $2
         ORDER BY character_name
         LIMIT 15",
    )
    .bind(&like)
    .bind(id)
    .fetch_all(&state.db)
    .await
    .map_err(db_error)?;
    Ok(Json(
        rows.into_iter()
            .map(|(character_id, name, account_id)| {
                json!({
                    "character_id": character_id,
                    "name": name,
                    "account_id": account_id,
                })
            })
            .collect(),
    ))
}

fn like_pattern(q: &str) -> String {
    let mut out = String::from("%");
    for c in q.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        if !c.is_control() {
            out.push(c);
        }
    }
    out.push('%');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn viewer(superadmin: bool, perms: &[&str]) -> CurrentAccount {
        CurrentAccount {
            account_id: Uuid::nil(),
            state_id: None,
            is_superadmin: superadmin,
            permissions: perms
                .iter()
                .map(|p| (*p).to_string())
                .collect::<HashSet<_>>(),
            authenticated_at: chrono::Utc::now(),
            session_id: Uuid::nil(),
            mfa_at: None,
            mfa_method: None,
            local: false,
            recovery: false,
            guest: false,
        }
    }

    #[test]
    fn rules_api_is_fail_closed_on_reporter_manage() {
        let nobody = viewer(false, &[]);
        let err = authorize(&nobody).unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
        assert_eq!(err.1, "Missing required permission");

        let other = viewer(false, &["hr.audit.view", "blacklist.manage"]);
        assert_eq!(authorize(&other).unwrap_err().0, StatusCode::FORBIDDEN);

        assert!(authorize(&viewer(false, &["reporter.manage"])).is_ok());
        assert!(
            authorize(&viewer(true, &[])).is_ok(),
            "a superadmin holds every permission"
        );
        assert_eq!(MANAGE_PERMISSION, "reporter.manage");
    }

    #[test]
    fn like_pattern_escapes_wildcards() {
        assert_eq!(like_pattern("a%b_c"), "%a\\%b\\_c%");
    }
}
