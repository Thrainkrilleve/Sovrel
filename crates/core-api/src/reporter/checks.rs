// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Shared types for a background-check run, and the entry points that evaluate saved rules.
//!
//! Detection rules are rows in `reporter_rules` (`rules/`). This module turns one character's
//! checkpoint into findings. Each finding keeps a stable `dedup_key` so a repeated run updates
//! the same row, and a matching `reporter_patterns` row (written when the rule is saved) so it
//! can reach the report. Thresholds come from [`super::Config::threshold`].

use super::{Config, LOW, MEDIUM, lists::EntityLists};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// Account checks whose findings describe the present: rebuilt every run.
pub const CURRENT_ONLY: &[&str] = &[
    "hostile_standings",
    "hostile_membership",
    "audit_health",
    "fresh_character",
    "shared_corp_history",
    "counterparty_corp_cluster",
    "awox_kill",
    "hostile_fleet",
];

/// What a check returns; the runner stores it.
#[derive(Debug, Clone)]
pub struct Finding {
    pub check_name: String,
    pub account_id: Uuid,
    pub character_id: Option<i64>,
    pub subject_id: Option<i64>,
    pub severity: i16,
    pub evidence: Value,
    pub dedup_key: String,
}

// ---------------------------------------------------------------------------
// Evidence and keys
// ---------------------------------------------------------------------------

pub fn iso(t: DateTime<Utc>) -> String {
    t.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

pub fn parse_time(s: Option<&str>) -> Option<DateTime<Utc>> {
    s.and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|t| t.with_timezone(&Utc))
}

/// The one evidence shape every finding uses. `extra` holds check-specific detail and must not
/// reuse the core keys. Whether the subject is on Sovrel is deliberately not stored.
#[allow(clippy::too_many_arguments)]
pub fn make_evidence(
    subject_id: Option<i64>,
    subject_name: &str,
    source_table: &str,
    source_ids: &[i64],
    amount: Option<f64>,
    count: Option<usize>,
    window: (Option<DateTime<Utc>>, Option<DateTime<Utc>>),
    extra: Value,
) -> Value {
    let ids: BTreeSet<i64> = source_ids.iter().copied().collect();
    let mut ev = json!({
        "v": 1,
        "subject": { "id": subject_id, "name": subject_name },
        "amount": amount,
        "count": count.unwrap_or(ids.len()),
        "window": { "start": window.0.map(iso), "end": window.1.map(iso) },
        "source": { "table": source_table, "ids": ids.into_iter().collect::<Vec<_>>() },
    });
    if let (Some(base), Value::Object(extra)) = (ev.as_object_mut(), extra) {
        for (k, v) in extra {
            debug_assert!(!base.contains_key(&k), "extra evidence reuses core key {k}");
            base.insert(k, v);
        }
    }
    ev
}

/// Stable key for a finding: check + character + sorted source row IDs.
pub fn dedup_key(check: &str, character: Option<i64>, table: &str, ids: &[i64]) -> String {
    let ids: BTreeSet<i64> = ids.iter().copied().collect();
    let ids: Vec<String> = ids.iter().map(i64::to_string).collect();
    let raw = format!(
        "{check}|{}|{table}|{}",
        character.unwrap_or(0),
        ids.join(",")
    );
    hex::encode(Sha256::digest(raw.as_bytes()))
}

/// Medium for a large *donation*. A large contract payment or trade is usually a sale. A hostile
/// party is recorded (and badged) but doesn't raise this finding: the report collects dealings
/// with hostile groups into one item instead.
pub fn isk_severity(ref_type: &str, amount: f64, medium_at: f64) -> i16 {
    if ref_type == "player_donation" && amount.abs() >= medium_at {
        MEDIUM
    } else {
        LOW
    }
}

// ---------------------------------------------------------------------------
// Context
// ---------------------------------------------------------------------------

/// One account's rows for a check run. Names come from tables already stored. This does not
/// call ESI.
pub struct Ctx<'a> {
    pub db: &'a PgPool,
    pub config: &'a Config,
    pub lists: &'a EntityLists,
    pub account: Uuid,
    pub applicant: bool,
    pub now: DateTime<Utc>,
    /// The account's characters: id → name.
    pub own: BTreeMap<i64, String>,
}

impl<'a> Ctx<'a> {
    pub async fn new(
        db: &'a PgPool,
        config: &'a Config,
        lists: &'a EntityLists,
        account: Uuid,
    ) -> Result<Ctx<'a>, sqlx::Error> {
        let own: Vec<(i64, String)> = sqlx::query_as(
            "SELECT character_id, character_name FROM characters WHERE account_id = $1
             ORDER BY character_name",
        )
        .bind(account)
        .fetch_all(db)
        .await?;
        Ok(Ctx {
            db,
            config,
            lists,
            account,
            applicant: super::is_applicant(db, account).await?,
            now: Utc::now(),
            own: own.into_iter().collect(),
        })
    }
}

/// How far one character has been checked, and how far its data goes now.
#[derive(Debug, Clone, Default)]
pub struct Checkpoint {
    pub character_id: i64,
    /// Previous journal cursor. Rules use a time window; the field stays so the row can be written.
    #[allow(dead_code)]
    pub since_ref: i64,
    pub ref_high: i64,
    #[allow(dead_code)]
    pub since_mail: i64,
    pub mail_high: i64,
    #[allow(dead_code)]
    pub last_run: Option<DateTime<Utc>>,
}

// ---------------------------------------------------------------------------
// Entry points
// ---------------------------------------------------------------------------

/// Saved rules for one character. Account-wide facts (a cluster, a shared watch) are read
/// inside the rule engine for this character.
pub async fn character_checks(
    ctx: &mut Ctx<'_>,
    cp: &Checkpoint,
    rules: &[super::rules::StoredRule],
) -> Result<Vec<Finding>, sqlx::Error> {
    super::rules::character_findings(ctx, cp, rules).await
}

/// Rules are evaluated per character. There is no separate account pass.
pub async fn account_checks(
    _ctx: &mut Ctx<'_>,
    _rules: &[super::rules::StoredRule],
) -> Result<Vec<Finding>, sqlx::Error> {
    Ok(Vec::new())
}

/// Findings that a newer finding of this run replaces: (check name, subject).
/// Rule findings are replaced by the runner's current-state delete instead.
pub fn superseded(_findings: &[Finding]) -> Vec<(String, i64)> {
    Vec::new()
}

/// Extra thresholds declared by compiled-in checks. Rules carry their own numbers, so this
/// is always empty.
pub fn declared_thresholds() -> &'static [(&'static str, f64, &'static str)] {
    &[]
}

/// One corporation stay from a character's public history.
#[derive(Clone, Debug, PartialEq)]
pub struct Stay {
    pub corporation_id: i64,
    pub start: DateTime<Utc>,
}

/// A character's corporation history, oldest first (from its daily public read).
pub async fn corp_history(db: &PgPool, character: i64) -> Result<Vec<Stay>, sqlx::Error> {
    let rows: Vec<(i64, DateTime<Utc>)> = sqlx::query_as(
        "SELECT (h->>'corporation_id')::bigint, (h->>'start_date')::timestamptz
         FROM character_snapshots s, jsonb_array_elements(COALESCE(s.data->'history', '[]')) h
         WHERE s.character_id = $1 AND s.section = 'public'
         ORDER BY 2, 1",
    )
    .bind(character)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(c, s)| Stay {
            corporation_id: c,
            start: s,
        })
        .collect())
}
