// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Rule and rule-pack rows. Every create, update and delete writes an audit log entry in the
//! same transaction. A pack is validated before that transaction starts.

use super::schema::{self, Logic, PackFile, RuleBody, Scope, Severity, StoredRule};
use crate::admin::{self, Tx, audit, bad, db_error};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{collections::HashMap, net::IpAddr};
use uuid::Uuid;

pub struct RuleRow {
    pub id: Uuid,
    pub pack_key: Option<String>,
    pub pack_name: Option<String>,
    pub name: String,
    pub description: String,
    pub severity: String,
    pub scope: String,
    pub enabled: bool,
    pub logic: Value,
    pub version: i32,
    pub updated_at: DateTime<Utc>,
    pub last_matched_at: Option<DateTime<Utc>>,
    pub last_matched_count: i32,
}

#[derive(sqlx::FromRow)]
struct DbRule {
    id: Uuid,
    name: String,
    description: String,
    severity: i16,
    scope: String,
    enabled: bool,
    logic: Value,
    version: i32,
}

fn stored(row: DbRule) -> Result<StoredRule, String> {
    let scope = Scope::parse(&row.scope)?;
    let logic = schema::parse_logic(&row.logic)?;
    Ok(StoredRule {
        id: row.id,
        name: row.name,
        description: row.description,
        severity: row.severity,
        scope,
        enabled: row.enabled,
        logic,
        version: row.version,
    })
}

pub async fn enabled(db: &PgPool) -> Result<Vec<StoredRule>, sqlx::Error> {
    let rows: Vec<DbRule> = sqlx::query_as(
        "SELECT id, name, description, severity, scope, enabled, logic, version
         FROM reporter_rules WHERE enabled ORDER BY name LIMIT $1",
    )
    .bind(schema::MAX_RULES_PER_RUN + 1)
    .fetch_all(db)
    .await?;
    if rows.len() as i64 > schema::MAX_RULES_PER_RUN {
        tracing::warn!(
            "Background checks stopped at {} enabled rules",
            schema::MAX_RULES_PER_RUN
        );
    }
    let mut out = Vec::new();
    for row in rows.into_iter().take(schema::MAX_RULES_PER_RUN as usize) {
        let id = row.id;
        match stored(row) {
            Ok(rule) => out.push(rule),
            Err(e) => {
                tracing::error!(%id, error = %e, "skipping a background-check rule that no longer parses")
            }
        }
    }
    Ok(out)
}

pub async fn touch_matches(db: &PgPool, counts: &HashMap<Uuid, i64>) -> Result<(), sqlx::Error> {
    for (id, count) in counts {
        if *count <= 0 {
            continue;
        }
        sqlx::query(
            "UPDATE reporter_rules SET last_matched_at = NOW(), last_matched_count = $2
             WHERE id = $1",
        )
        .bind(id)
        .bind(*count as i32)
        .execute(db)
        .await?;
    }
    Ok(())
}

pub async fn list(db: &PgPool) -> Result<Vec<RuleRow>, sqlx::Error> {
    let rows: Vec<(
        Uuid,
        Option<String>,
        Option<String>,
        String,
        String,
        i16,
        String,
        bool,
        Value,
        i32,
        DateTime<Utc>,
        Option<DateTime<Utc>>,
        i32,
    )> = sqlx::query_as(
        "SELECT r.id, r.pack_key, p.name, r.name, r.description, r.severity, r.scope, r.enabled,
                r.logic, r.version, r.updated_at, r.last_matched_at, r.last_matched_count
         FROM reporter_rules r
         LEFT JOIN reporter_rule_packs p ON p.id = r.pack_id
         ORDER BY r.name",
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(
                id,
                pack_key,
                pack_name,
                name,
                description,
                severity,
                scope,
                enabled,
                logic,
                version,
                updated_at,
                last_matched_at,
                last_matched_count,
            )| RuleRow {
                id,
                pack_key,
                pack_name,
                name,
                description,
                severity: severity_name(severity).to_string(),
                scope,
                enabled,
                logic,
                version,
                updated_at,
                last_matched_at,
                last_matched_count,
            },
        )
        .collect())
}

pub async fn get(db: &PgPool, id: Uuid) -> Result<Option<StoredRule>, sqlx::Error> {
    let row: Option<DbRule> = sqlx::query_as(
        "SELECT id, name, description, severity, scope, enabled, logic, version
         FROM reporter_rules WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(db)
    .await?;
    match row {
        None => Ok(None),
        Some(row) => match stored(row) {
            Ok(rule) => Ok(Some(rule)),
            Err(e) => {
                tracing::error!(error = %e, "stored rule failed to parse");
                Err(sqlx::Error::Decode(Box::new(std::io::Error::other(e))))
            }
        },
    }
}

pub async fn create(
    db: &PgPool,
    actor: Uuid,
    ip: Option<IpAddr>,
    body: &RuleBody,
) -> Result<Uuid, admin::AdminError> {
    let mut tx = db.begin().await.map_err(db_error)?;
    let id = insert_rule(&mut tx, None, None, body, actor).await?;
    audit(
        &mut tx,
        actor,
        ip,
        "reporter.rule_created",
        "reporter_rule",
        id,
        meta(body),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(id)
}

pub async fn update(
    db: &PgPool,
    actor: Uuid,
    ip: Option<IpAddr>,
    id: Uuid,
    body: &RuleBody,
) -> Result<(), admin::AdminError> {
    let mut tx = db.begin().await.map_err(db_error)?;
    let version: Option<i32> = sqlx::query_scalar(
        "UPDATE reporter_rules
         SET name = $2, description = $3, severity = $4, scope = $5, enabled = $6, logic = $7,
             version = version + 1, updated_at = NOW(), updated_by = $8
         WHERE id = $1
         RETURNING version",
    )
    .bind(id)
    .bind(&body.name)
    .bind(&body.description)
    .bind(body.severity.code())
    .bind(body.scope.as_str())
    .bind(body.enabled)
    .bind(logic_value(&body.logic))
    .bind(actor)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?;
    let Some(version) = version else {
        return Err(admin::not_found("Rule"));
    };
    let stored = StoredRule {
        id,
        name: body.name.clone(),
        description: body.description.clone(),
        severity: body.severity.code(),
        scope: body.scope,
        enabled: body.enabled,
        logic: body.logic.clone(),
        version,
    };
    sync_pattern(&mut tx, &stored).await.map_err(db_error)?;
    let mut meta = meta(body);
    meta["version"] = json!(version);
    audit(
        &mut tx,
        actor,
        ip,
        "reporter.rule_updated",
        "reporter_rule",
        id,
        meta,
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(())
}

pub async fn set_enabled(
    db: &PgPool,
    actor: Uuid,
    ip: Option<IpAddr>,
    id: Uuid,
    enabled: bool,
) -> Result<(), admin::AdminError> {
    let mut tx = db.begin().await.map_err(db_error)?;
    let row: Option<DbRule> = sqlx::query_as(
        "UPDATE reporter_rules SET enabled = $2, version = version + 1, updated_at = NOW(),
                updated_by = $3 WHERE id = $1
         RETURNING id, name, description, severity, scope, enabled, logic, version",
    )
    .bind(id)
    .bind(enabled)
    .bind(actor)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?;
    let Some(row) = row else {
        return Err(admin::not_found("Rule"));
    };
    let rule = stored(row).map_err(bad)?;
    sync_pattern(&mut tx, &rule).await.map_err(db_error)?;
    if !enabled {
        clear_open_findings(&mut tx, &rule.check_name())
            .await
            .map_err(db_error)?;
    }
    audit(
        &mut tx,
        actor,
        ip,
        "reporter.rule_updated",
        "reporter_rule",
        id,
        json!({ "enabled": enabled, "version": rule.version, "name": rule.name }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(())
}

pub async fn delete(
    db: &PgPool,
    actor: Uuid,
    ip: Option<IpAddr>,
    id: Uuid,
) -> Result<(), admin::AdminError> {
    let mut tx = db.begin().await.map_err(db_error)?;
    let name: Option<String> =
        sqlx::query_scalar("DELETE FROM reporter_rules WHERE id = $1 RETURNING name")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
    let Some(name) = name else {
        return Err(admin::not_found("Rule"));
    };
    let key = schema::check_name(id);
    sqlx::query("DELETE FROM reporter_patterns WHERE key = $1")
        .bind(&key)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    clear_open_findings(&mut tx, &key).await.map_err(db_error)?;
    audit(
        &mut tx,
        actor,
        ip,
        "reporter.rule_deleted",
        "reporter_rule",
        id,
        json!({ "name": name }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(())
}

pub struct ImportStats {
    pub created: usize,
    pub updated: usize,
}

/// `force_enabled` replaces each rule's enabled flag. `None` keeps the flag in the file.
pub async fn import_pack(
    db: &PgPool,
    actor: Uuid,
    ip: Option<IpAddr>,
    pack: &PackFile,
    force_enabled: Option<bool>,
) -> Result<ImportStats, admin::AdminError> {
    let mut tx = db.begin().await.map_err(db_error)?;
    let pack_id: Uuid = sqlx::query_scalar(
        "INSERT INTO reporter_rule_packs (id, key, name, description, version)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (key) DO UPDATE SET name = EXCLUDED.name, description = EXCLUDED.description,
             version = EXCLUDED.version, updated_at = NOW()
         RETURNING id",
    )
    .bind(Uuid::new_v4())
    .bind(&pack.key)
    .bind(&pack.name)
    .bind(&pack.description)
    .bind(pack.version)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_error)?;
    let mut created = 0;
    let mut updated = 0;
    for rule in &pack.rules {
        let mut body = rule.body.clone();
        if let Some(enabled) = force_enabled {
            body.enabled = enabled;
        }
        let existing: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM reporter_rules WHERE pack_id = $1 AND pack_key = $2",
        )
        .bind(pack_id)
        .bind(&rule.key)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        if let Some(id) = existing {
            let version: i32 = sqlx::query_scalar(
                "UPDATE reporter_rules
                 SET name = $2, description = $3, severity = $4, scope = $5, enabled = $6,
                     logic = $7, version = version + 1, updated_at = NOW(), updated_by = $8
                 WHERE id = $1
                 RETURNING version",
            )
            .bind(id)
            .bind(&body.name)
            .bind(&body.description)
            .bind(body.severity.code())
            .bind(body.scope.as_str())
            .bind(body.enabled)
            .bind(logic_value(&body.logic))
            .bind(actor)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_error)?;
            let stored = StoredRule {
                id,
                name: body.name.clone(),
                description: body.description.clone(),
                severity: body.severity.code(),
                scope: body.scope,
                enabled: body.enabled,
                logic: body.logic.clone(),
                version,
            };
            sync_pattern(&mut tx, &stored).await.map_err(db_error)?;
            if !body.enabled {
                clear_open_findings(&mut tx, &stored.check_name())
                    .await
                    .map_err(db_error)?;
            }
            audit(
                &mut tx,
                actor,
                ip,
                "reporter.rule_updated",
                "reporter_rule",
                id,
                json!({ "name": body.name, "pack": pack.key, "key": rule.key, "version": version }),
            )
            .await?;
            updated += 1;
        } else {
            let id = insert_rule(&mut tx, Some(pack_id), Some(&rule.key), &body, actor).await?;
            audit(
                &mut tx,
                actor,
                ip,
                "reporter.rule_created",
                "reporter_rule",
                id,
                json!({ "name": body.name, "pack": pack.key, "key": rule.key }),
            )
            .await?;
            created += 1;
        }
    }
    tx.commit().await.map_err(db_error)?;
    Ok(ImportStats { created, updated })
}

pub async fn export_pack(db: &PgPool, pack_key: Option<&str>) -> Result<PackFile, sqlx::Error> {
    let rows: Vec<(Uuid, Option<String>, String, String, i16, String, bool, Value)> = match pack_key {
        Some(key) => {
            sqlx::query_as(
                "SELECT r.id, r.pack_key, r.name, r.description, r.severity, r.scope, r.enabled, r.logic
                 FROM reporter_rules r
                 JOIN reporter_rule_packs p ON p.id = r.pack_id
                 WHERE p.key = $1
                 ORDER BY r.pack_key",
            )
            .bind(key)
            .fetch_all(db)
            .await?
        }
        None => {
            sqlx::query_as(
                "SELECT id, pack_key, name, description, severity, scope, enabled, logic
                 FROM reporter_rules ORDER BY name",
            )
            .fetch_all(db)
            .await?
        }
    };
    let (key, name, description, version) = if let Some(key) = pack_key {
        let meta: Option<(String, String, i32)> = sqlx::query_as(
            "SELECT name, description, version FROM reporter_rule_packs WHERE key = $1",
        )
        .bind(key)
        .fetch_optional(db)
        .await?;
        let (name, description, version) =
            meta.unwrap_or_else(|| (key.to_string(), String::new(), 1));
        (key.to_string(), name, description, version)
    } else {
        (
            "export".into(),
            "Background check rules".into(),
            "Exported from this install.".into(),
            1,
        )
    };
    let mut rules = Vec::new();
    for (id, pack_key, rule_name, description_r, severity, scope, enabled, logic) in rows {
        let body = RuleBody {
            name: rule_name,
            description: description_r,
            severity: Severity::from_code(severity),
            scope: Scope::parse(&scope).unwrap_or(Scope::Both),
            enabled,
            logic: schema::parse_logic(&logic).unwrap_or(Logic {
                op: schema::Op::And,
                conditions: Vec::new(),
            }),
        };
        if body.logic.conditions.is_empty() {
            continue;
        }
        let key = pack_key.unwrap_or_else(|| id.to_string());
        rules.push(schema::PackRule { key, body });
    }
    Ok(PackFile {
        key,
        name,
        description,
        version,
        rules,
    })
}

async fn insert_rule(
    tx: &mut Tx<'_>,
    pack_id: Option<Uuid>,
    pack_key: Option<&str>,
    body: &RuleBody,
    actor: Uuid,
) -> Result<Uuid, admin::AdminError> {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO reporter_rules
            (id, pack_id, pack_key, name, description, severity, scope, enabled, logic,
             created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10)",
    )
    .bind(id)
    .bind(pack_id)
    .bind(pack_key)
    .bind(&body.name)
    .bind(&body.description)
    .bind(body.severity.code())
    .bind(body.scope.as_str())
    .bind(body.enabled)
    .bind(logic_value(&body.logic))
    .bind(actor)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    let stored = StoredRule {
        id,
        name: body.name.clone(),
        description: body.description.clone(),
        severity: body.severity.code(),
        scope: body.scope,
        enabled: body.enabled,
        logic: body.logic.clone(),
        version: 1,
    };
    sync_pattern(tx, &stored).await.map_err(db_error)?;
    Ok(id)
}

async fn sync_pattern(tx: &mut Tx<'_>, rule: &StoredRule) -> Result<(), sqlx::Error> {
    let key = rule.check_name();
    let template = if rule.description.trim().is_empty() {
        rule.name.clone()
    } else {
        rule.description.clone()
    };
    sqlx::query(
        "INSERT INTO reporter_patterns
            (key, enabled, requires, boosted_by, group_by, relation, base_score, templates, position)
         VALUES ($1, $2, $3, '{}'::jsonb, 'finding', '', $4, $5, 180)
         ON CONFLICT (key) DO UPDATE SET enabled = EXCLUDED.enabled,
             base_score = EXCLUDED.base_score, templates = EXCLUDED.templates,
             requires = EXCLUDED.requires",
    )
    .bind(&key)
    .bind(rule.enabled)
    .bind(json!([key]))
    .bind(rule.severity().score())
    .bind(json!([template]))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn clear_open_findings(tx: &mut Tx<'_>, check: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM reporter_findings WHERE check_name = $1 AND status = 'new'")
        .bind(check)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

fn logic_value(logic: &Logic) -> Value {
    serde_json::to_value(logic).unwrap_or_else(|_| json!({}))
}

fn meta(body: &RuleBody) -> Value {
    json!({
        "name": body.name,
        "severity": body.severity,
        "scope": body.scope,
        "enabled": body.enabled,
    })
}

fn severity_name(code: i16) -> &'static str {
    match Severity::from_code(code) {
        Severity::Low => "low",
        Severity::Medium => "medium",
        Severity::High => "high",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_migration_adds_rule_tables() {
        let sql = include_str!("../../../../../migrations/0054_reporter_rules.sql");
        assert!(sql.contains("CREATE TABLE reporter_rules"));
        assert!(sql.contains("CREATE TABLE reporter_rule_packs"));
        assert!(sql.contains("updated_at"));
        assert!(sql.contains("version"));
        assert!(!sql.contains("SOVREL_REPORTER_CHECKS"));
    }

    #[tokio::test]
    async fn creating_a_rule_writes_an_audit_row() {
        let Ok(url) = std::env::var("DATABASE_URL") else {
            eprintln!("DATABASE_URL not set; skipping");
            return;
        };
        let _lock = crate::exclusive_db_test(&url).await;
        let db = PgPool::connect(&url).await.expect("connect");
        sqlx::migrate!("../../migrations")
            .run(&db)
            .await
            .expect("migrate");
        let tables: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.tables
             WHERE table_schema = 'public'
               AND table_name IN ('reporter_rules', 'reporter_rule_packs')",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(tables, 2);
        let actor: Uuid =
            sqlx::query_scalar("INSERT INTO accounts (is_superadmin) VALUES (FALSE) RETURNING id")
                .fetch_one(&db)
                .await
                .unwrap();
        let body = schema::parse_rule(&json!({
            "name": "Migration demo",
            "description": "Generic.",
            "severity": "low",
            "scope": "applicant",
            "enabled": false,
            "logic": {"op":"and","conditions":[{"type":"membership","list":"hostile","kind":"either"}]}
        }))
        .unwrap();
        let id = create(&db, actor, None, &body).await.unwrap();
        let audits: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_logs
             WHERE action = 'reporter.rule_created' AND target_id = $1",
        )
        .bind(id.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(audits, 1);
        let bad = schema::parse_pack(&json!({
            "schema": 1,
            "pack": {"key":"bad-pack","name":"Bad","description":"","version":1},
            "rules": [{
                "key": "nope",
                "name": "Nope",
                "description": "",
                "severity": "low",
                "scope": "both",
                "enabled": true,
                "logic": {"op":"and","conditions":[{"type":"no_such_condition"}]}
            }]
        }));
        assert!(bad.is_err());
        let packs: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM reporter_rule_packs WHERE key = 'bad-pack'")
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(packs, 0, "a rejected pack is not stored");
    }
}
