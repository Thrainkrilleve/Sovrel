// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Background checks: a port of Reporter (aa-reporter 0.17.1) into Sovrel. The detection rules
//! themselves are not in the public repository; see `checks.rs`. The numbers in
//! [`DEFAULT_THRESHOLDS`] are placeholders. A deployment sets its own with
//! `REPORTER_THRESHOLDS_FILE` or `REPORTER_THRESHOLD_*` (see `docs/wiki/Configuration.md`).
//!
//! - **Checks** (`checks.rs`) read Sovrel's own detail tables (wallet journal, contracts,
//!   contacts, mail headers, killmails, corp history) and store **findings** with evidence.
//!   Each run only reads rows newer than a per-character checkpoint, plus look-back windows.
//! - **Lists** (`lists.rs`): hostile and friendly entities, from home corps' and alliances'
//!   standings, blacklists (`blacklist.rs`) and manual entries.
//! - **Report** (`report.rs`, `describe.rs`): findings → patterns (data, `reporter_patterns`) →
//!   score → plain-English sentences. Built when viewed; nothing about who is on Sovrel is stored.
//! - **Alerts** (`alerts.rs`): new High and Medium items and new registrations to a Discord
//!   webhook, once each, plus a digest.
//!
//! Rules carried over from Reporter: no LLM; every finding keeps the IDs of the rows behind it;
//! player-written text (mail subjects, contract titles, donation reasons) is data, never quoted
//! at length and never a mail subject; the detection logic stays out of public places.

// Row tuples straight from SQL read more plainly than one-off structs.
#![allow(clippy::type_complexity)]

pub mod alerts;
pub mod api;
pub mod blacklist;
pub mod checks;
pub mod describe;
// Helpers for the detection checks, which are not in the public repository.
#[allow(dead_code)]
pub mod lists;
#[allow(dead_code)]
pub mod lookups;
pub mod purge;
pub mod report;
pub mod runner;

#[cfg(test)]
mod authz_tests;

use crate::{AppState, vault::EncryptedToken};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::collections::BTreeMap;

/// Background queue for a full check run (lists, checks, reports, alerts).
pub const RUN_QUEUE: &str = "reporter.run";
/// Background queue for counterparty lookups (public ESI), in small batches.
pub const LOOKUP_QUEUE: &str = "reporter.lookups";
/// Background queue for the alliance blacklist sheet, fetched daily.
pub const SHEET_QUEUE: &str = "reporter.blacklist_sheet";
/// Background queue for the digest (daily or weekly; the job decides whether it is due).
pub const DIGEST_QUEUE: &str = "reporter.digest";

/// Permission: lists, report rules, thresholds, alerts and the blacklist sheet.
pub const MANAGE_PERMISSION: &str = "reporter.manage";
/// Permission: blacklist and un-blacklist accounts and entities.
pub const BLACKLIST_PERMISSION: &str = "blacklist.manage";
/// Permissions: read blacklist reasons marked restricted / ultra restricted.
pub const RESTRICTED_PERMISSION: &str = "blacklist.view_restricted";
pub const ULTRA_PERMISSION: &str = "blacklist.view_ultra_restricted";

const CONFIG_KEY: &str = "reporter.config";
const WEBHOOK_KEY: &str = "reporter.discord_webhook";
const WEBHOOK_AAD: &[u8] = b"sovrel:reporter:discord-webhook";

/// Finding severities, as stored.
pub const LOW: i16 = 10;
pub const MEDIUM: i16 = 20;
pub const HIGH: i16 = 30;

/// Placeholder defaults. These are not an operator's detection policy: every install that
/// cares about the numbers sets them outside this repository (`REPORTER_THRESHOLDS_FILE`
/// and/or `REPORTER_THRESHOLD_<KEY>`). A key missing from the stored admin config falls
/// back to that private layer, then to the placeholder here. With nothing set, Sovrel runs
/// on the placeholders.
pub const DEFAULT_THRESHOLDS: &[(&str, f64, &str)] = &[
    (
        "isk_medium_amount",
        1.0,
        "A donation this large (ISK) is Medium",
    ),
    (
        "hostile_standing_max",
        0.0,
        "Standing at or below this is hostile",
    ),
    (
        "friendly_standing_min",
        1.0,
        "Standing at or above this is friendly",
    ),
    (
        "hostile_mail_days",
        1.0,
        "Members: mail this recent is checked against the hostile list",
    ),
    (
        "member_report_days",
        1.0,
        "Members: activity this recent reaches the report",
    ),
    (
        "applicant_background_days",
        1.0,
        "Applicants: older items are background",
    ),
    ("corp_hop_days", 1.0, "A stay this short is a hop"),
    ("lookup_batch", 1.0, "Counterparties looked up per run"),
    (
        "lookup_refresh_days",
        1.0,
        "Look a counterparty up again after this long",
    ),
    (
        "corp_cluster_min_characters",
        1.0,
        "Off-Sovrel counterparties in one corp",
    ),
];

const THRESHOLD_ENV_PREFIX: &str = "REPORTER_THRESHOLD_";

/// Reporter's settings (one row in `system_config`). The webhook URL is stored apart, sealed.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub thresholds: BTreeMap<String, f64>,
    /// Findings not seen for this long are deleted (real player data).
    pub retention_days: i64,
    pub alert_mediums: bool,
    pub alert_new_users: bool,
    /// off | daily | weekly
    pub digest: String,
    pub alliance_blacklist_url: String,
    pub alliance_blacklist_status: String,
    pub alliance_blacklist_fetched_at: Option<DateTime<Utc>>,
    /// Last attempt, successful or not (a failing sheet is retried hourly, not every tick).
    pub alliance_blacklist_tried_at: Option<DateTime<Utc>>,
    /// When alerts were first switched on: items that existed then are recorded, not posted.
    pub alerts_baseline_at: Option<DateTime<Utc>>,
    pub medium_alerts_baseline_at: Option<DateTime<Utc>>,
    pub new_users_baseline_at: Option<DateTime<Utc>>,
    pub digest_sent_at: Option<DateTime<Utc>>,
    /// Hash of the hostile list at the last run; a change re-checks stored findings.
    pub hostile_fingerprint: String,
    pub last_run_at: Option<DateTime<Utc>>,
    pub last_run: serde_json::Value,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            thresholds: BTreeMap::new(),
            retention_days: 180,
            alert_mediums: true,
            alert_new_users: true,
            digest: "daily".into(),
            alliance_blacklist_url: String::new(),
            alliance_blacklist_status: String::new(),
            alliance_blacklist_fetched_at: None,
            alliance_blacklist_tried_at: None,
            alerts_baseline_at: None,
            medium_alerts_baseline_at: None,
            new_users_baseline_at: None,
            digest_sent_at: None,
            hostile_fingerprint: String::new(),
            last_run_at: None,
            last_run: serde_json::Value::Null,
        }
    }
}

/// Findings are kept at least a week and at most a year. A stored value outside that
/// range (an older install could save 3650) is clamped when it is used.
pub const RETENTION_MIN: i64 = 7;
pub const RETENTION_MAX: i64 = 365;

impl Config {
    pub fn retention(&self) -> i64 {
        self.retention_days.clamp(RETENTION_MIN, RETENTION_MAX)
    }

    pub fn threshold(&self, key: &str) -> f64 {
        self.resolve(key, deployment_overrides())
    }

    /// Saved admin value, then `over` (the private deployment layer), then the placeholder.
    fn resolve(&self, key: &str, over: &BTreeMap<String, f64>) -> f64 {
        if let Some(v) = self.thresholds.get(key) {
            return *v;
        }
        if let Some(v) = over.get(key) {
            return *v;
        }
        placeholder_threshold(key)
    }
    pub fn days(&self, key: &str) -> chrono::Duration {
        chrono::Duration::seconds((self.threshold(key) * 86_400.0) as i64)
    }
    #[allow(dead_code)] // used by the private checks
    pub fn minutes(&self, key: &str) -> chrono::Duration {
        chrono::Duration::seconds((self.threshold(key) * 60.0) as i64)
    }
}

/// Every threshold: [`DEFAULT_THRESHOLDS`], then the ones the installed checks declare
/// ([`checks::CheckProvider::thresholds`]). A declared key that repeats a public one is ignored.
pub fn all_thresholds() -> impl Iterator<Item = &'static (&'static str, f64, &'static str)> {
    DEFAULT_THRESHOLDS.iter().chain(
        checks::declared_thresholds()
            .iter()
            .filter(|(k, _, _)| !DEFAULT_THRESHOLDS.iter().any(|(p, _, _)| p == k)),
    )
}

fn known_threshold(key: &str) -> bool {
    all_thresholds().any(|(k, _, _)| *k == key)
}

/// The built-in default for `key`: the placeholder in [`DEFAULT_THRESHOLDS`], or the default
/// the installed checks declared. Panics on a name that is in neither.
pub fn placeholder_threshold(key: &str) -> f64 {
    all_thresholds()
        .find(|(k, _, _)| *k == key)
        .map(|(_, v, _)| *v)
        .unwrap_or_else(|| panic!("unknown Reporter threshold {key}"))
}

/// The value an admin sees as the default: private deployment config, else the placeholder.
pub fn deployment_default(key: &str) -> f64 {
    deployment_overrides()
        .get(key)
        .copied()
        .unwrap_or_else(|| placeholder_threshold(key))
}

/// Same rules as the settings page: known key, finite, standings in -10..=10, nothing else negative.
pub fn validate_threshold(key: &str, value: f64) -> Result<(), String> {
    if !known_threshold(key) {
        return Err(format!("Unknown setting {key}"));
    }
    if !value.is_finite() || value.abs() > 1e15 {
        return Err(format!("{key} must be a number"));
    }
    let standing = key.ends_with("_standing_max") || key.ends_with("_standing_min");
    if standing && !(-10.0..=10.0).contains(&value) {
        return Err("Standings run from -10 to 10".into());
    }
    if !standing && value < 0.0 {
        return Err(format!("{key} can't be negative"));
    }
    Ok(())
}

fn overrides_cell() -> &'static std::sync::OnceLock<BTreeMap<String, f64>> {
    static CELL: std::sync::OnceLock<BTreeMap<String, f64>> = std::sync::OnceLock::new();
    &CELL
}

fn deployment_overrides() -> &'static BTreeMap<String, f64> {
    overrides_cell().get_or_init(|| {
        load_from_process_env().unwrap_or_else(|e| panic!("Reporter thresholds: {e}"))
    })
}

/// Read `REPORTER_THRESHOLDS_FILE` and `REPORTER_THRESHOLD_*` once, at startup.
/// A bad file or variable refuses to boot, so a deployment does not silently run on placeholders.
pub fn load_deployment_thresholds() -> Result<(), String> {
    let map = load_from_process_env()?;
    let n = map.len();
    match overrides_cell().set(map) {
        Ok(()) => {
            if n > 0 {
                tracing::info!(
                    keys = n,
                    "Reporter thresholds loaded from private configuration"
                );
            }
            Ok(())
        }
        Err(map) => {
            if overrides_cell().get() == Some(&map) {
                Ok(())
            } else {
                Err("Reporter thresholds changed after they were loaded".into())
            }
        }
    }
}

fn load_from_process_env() -> Result<BTreeMap<String, f64>, String> {
    let file = match std::env::var("REPORTER_THRESHOLDS_FILE") {
        Ok(path) if !path.trim().is_empty() => {
            let path = path.trim();
            let text = std::fs::read_to_string(path)
                .map_err(|e| format!("REPORTER_THRESHOLDS_FILE ({path}) could not be read: {e}"))?;
            Some(text)
        }
        _ => None,
    };
    let pairs: Vec<(String, String)> = std::env::vars()
        .filter(|(name, _)| name.starts_with(THRESHOLD_ENV_PREFIX))
        .collect();
    let borrowed: Vec<(&str, &str)> = pairs
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    parse_overrides(file.as_deref(), &borrowed)
}

/// File JSON first, then env vars (a variable wins over the file for the same key).
/// An empty variable is ignored. Unknown keys and out-of-range numbers are errors.
fn parse_overrides(
    file_json: Option<&str>,
    env_pairs: &[(&str, &str)],
) -> Result<BTreeMap<String, f64>, String> {
    let mut out = BTreeMap::new();
    if let Some(text) = file_json {
        let value: serde_json::Value = serde_json::from_str(text)
            .map_err(|e| format!("REPORTER_THRESHOLDS_FILE is not JSON: {e}"))?;
        let obj = value
            .as_object()
            .ok_or("REPORTER_THRESHOLDS_FILE must be a JSON object")?;
        for (key, raw) in obj {
            let n = raw
                .as_f64()
                .ok_or_else(|| format!("{key} in REPORTER_THRESHOLDS_FILE must be a number"))?;
            validate_threshold(key, n)?;
            out.insert(key.clone(), n);
        }
    }
    for (name, raw) in env_pairs {
        if !name.starts_with(THRESHOLD_ENV_PREFIX) {
            continue;
        }
        if raw.trim().is_empty() {
            continue;
        }
        let key = name[THRESHOLD_ENV_PREFIX.len()..].to_ascii_lowercase();
        if !known_threshold(&key) {
            return Err(format!("Unknown Reporter threshold variable {name}"));
        }
        let n: f64 = raw
            .trim()
            .parse()
            .map_err(|_| format!("{name} must be a number"))?;
        validate_threshold(&key, n)?;
        out.insert(key, n);
    }
    Ok(out)
}

/// Whether the alliance sheet should be fetched now: daily, and hourly after a failure.
pub fn sheet_due(config: &Config, now: DateTime<Utc>) -> bool {
    if config.alliance_blacklist_url.trim().is_empty() {
        return false;
    }
    let fresh = config
        .alliance_blacklist_fetched_at
        .is_some_and(|t| now - t < chrono::Duration::hours(23));
    let tried = config
        .alliance_blacklist_tried_at
        .is_some_and(|t| now - t < chrono::Duration::hours(1));
    !fresh && !tried
}

pub async fn load_config(db: &PgPool) -> Result<Config, sqlx::Error> {
    let stored: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT value FROM system_config WHERE key = $1")
            .bind(CONFIG_KEY)
            .fetch_optional(db)
            .await?;
    Ok(stored
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default())
}

pub async fn save_config<'e>(
    db: impl sqlx::PgExecutor<'e>,
    config: &Config,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO system_config (key, value, is_secret) VALUES ($1, $2, FALSE)
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
    )
    .bind(CONFIG_KEY)
    .bind(serde_json::to_value(config).unwrap_or_default())
    .execute(db)
    .await?;
    Ok(())
}

/// The Discord webhook for alerts, unsealed. `Ok(None)` when it is not set. `Err` when a
/// stored secret cannot be decrypted, so the settings page can say so instead of looking unset.
pub async fn webhook(state: &AppState) -> Result<Option<String>, String> {
    let row: Option<(Option<Vec<u8>>, Option<Vec<u8>>, Option<i16>)> = sqlx::query_as(
        "SELECT secret_ciphertext, secret_nonce, secret_key_version FROM system_config WHERE key = $1",
    )
    .bind(WEBHOOK_KEY)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| e.to_string())?;
    let Some((Some(ct), Some(nonce), Some(version))) = row else {
        return Ok(None);
    };
    match state.vault.decrypt(version, &ct, &nonce, WEBHOOK_AAD) {
        Ok(s) => Ok(Some(s.to_string())),
        Err(e) => Err(format!("could not decrypt the webhook ({e})")),
    }
}

/// Last six characters of the webhook's numeric id, for the audit log. Never the token.
pub fn webhook_id_suffix(url: &str) -> Option<String> {
    let path = reqwest::Url::parse(url).ok()?.path().to_string();
    let mut parts = path.split('/').filter(|s| !s.is_empty());
    let _api = parts.next()?;
    let _webhooks = parts.next()?;
    let id = parts.next()?;
    let suffix: String = id
        .chars()
        .rev()
        .take(6)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    (!suffix.is_empty()).then_some(suffix)
}

/// Seals and stores the webhook, or removes it (`None`).
pub async fn set_webhook(
    state: &AppState,
    tx: &mut crate::admin::Tx<'_>,
    url: Option<&str>,
) -> Result<(), String> {
    match url {
        None => {
            sqlx::query("DELETE FROM system_config WHERE key = $1")
                .bind(WEBHOOK_KEY)
                .execute(&mut **tx)
                .await
                .map_err(|e| e.to_string())?;
        }
        Some(url) => {
            let EncryptedToken {
                key_version,
                ciphertext,
                nonce,
            } = state
                .vault
                .encrypt(url, WEBHOOK_AAD)
                .map_err(|e| e.to_string())?;
            sqlx::query(
                "INSERT INTO system_config (key, value, is_secret, secret_ciphertext, secret_nonce,
                                            secret_key_version)
                 VALUES ($1, 'null'::jsonb, TRUE, $2, $3, $4)
                 ON CONFLICT (key) DO UPDATE SET secret_ciphertext = EXCLUDED.secret_ciphertext,
                     secret_nonce = EXCLUDED.secret_nonce,
                     secret_key_version = EXCLUDED.secret_key_version, updated_at = NOW()",
            )
            .bind(WEBHOOK_KEY)
            .bind(ciphertext)
            .bind(nonce)
            .bind(key_version)
            .execute(&mut **tx)
            .await
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// EVE ID ranges (CCP's documented allocation).
pub fn is_npc(id: i64) -> bool {
    (500_000..1_000_000).contains(&id)
        || (1_000_000..2_000_000).contains(&id)
        || (3_000_000..4_000_000).contains(&id)
}

/// Whether a party might be a player character. `category` is the resolved name's category
/// when Sovrel knows it; else the ID range decides.
pub fn is_player_character(id: i64, category: Option<&str>) -> bool {
    if id <= 0 || is_npc(id) {
        return false;
    }
    category.is_none_or(|c| c == "character")
}

/// Whether an account is an applicant: no State, or the default (guest) State. Applicants are
/// vetted on everything; members on recent activity only.
pub async fn is_applicant(db: &PgPool, account: uuid::Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT a.state_id IS NULL OR COALESCE(s.is_default, TRUE)
         FROM accounts a LEFT JOIN states s ON s.id = a.state_id WHERE a.id = $1",
    )
    .bind(account)
    .fetch_optional(db)
    .await
    .map(|v| v.unwrap_or(true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_is_capped_at_a_year() {
        let mut c = Config::default();
        assert_eq!(c.retention(), 180);
        c.retention_days = 3650;
        assert_eq!(c.retention(), RETENTION_MAX);
        c.retention_days = 1;
        assert_eq!(c.retention(), RETENTION_MIN);
    }

    #[test]
    fn rank_comparison() {
        use crate::account::{LeadershipPost, blacklist_protected, strictly_outranks};
        let ceo = LeadershipPost { depth: 2, role: 0 };
        let director = LeadershipPost { depth: 2, role: 1 };
        let alliance = LeadershipPost { depth: 1, role: 0 };
        assert!(strictly_outranks(Some(director), Some(ceo)));
        assert!(!strictly_outranks(Some(ceo), Some(director)));
        assert!(strictly_outranks(Some(director), Some(alliance)));
        assert!(!strictly_outranks(None, None));
        assert!(blacklist_protected(Some(director), Some(ceo)));
        assert!(blacklist_protected(Some(director), Some(director)));
        assert!(!blacklist_protected(Some(ceo), Some(director)));
        assert!(!blacklist_protected(None, None));
        assert!(blacklist_protected(None, Some(ceo)));
        assert_eq!(super::api::clamp_window(Some(10_000.0)), Some(365.0));
        assert_eq!(super::api::clamp_window(Some(0.2)), Some(1.0));
        assert_eq!(super::api::clamp_window(Some(f64::NAN)), None);
    }

    #[test]
    fn thresholds_fall_back_to_placeholders_then_saved_values() {
        assert_eq!(placeholder_threshold("isk_medium_amount"), 1.0);
        assert_eq!(placeholder_threshold("corp_hop_days"), 1.0);
        assert_eq!(placeholder_threshold("corp_cluster_min_characters"), 1.0);
        assert_eq!(placeholder_threshold("hostile_standing_max"), 0.0);
        assert_eq!(placeholder_threshold("friendly_standing_min"), 1.0);
        let mut over = BTreeMap::new();
        over.insert("corp_hop_days".into(), 12.0);
        let mut c = Config::default();
        assert_eq!(c.resolve("corp_hop_days", &BTreeMap::new()), 1.0);
        assert_eq!(c.resolve("corp_hop_days", &over), 12.0);
        c.thresholds.insert("corp_hop_days".into(), 4.0);
        assert_eq!(c.resolve("corp_hop_days", &over), 4.0);
        assert_eq!(c.days("corp_hop_days"), chrono::Duration::days(4));
    }

    #[test]
    #[cfg(not(sovrel_private_reporter_checks))]
    fn the_public_build_declares_no_extra_thresholds() {
        assert_eq!(all_thresholds().count(), DEFAULT_THRESHOLDS.len());
        assert!(!known_threshold("donor_burst_min_payers"));
    }

    #[test]
    fn private_threshold_config_overrides_placeholders() {
        let file = r#"{"corp_hop_days": 12, "isk_medium_amount": 8}"#;
        let parsed =
            parse_overrides(Some(file), &[("REPORTER_THRESHOLD_CORP_HOP_DAYS", "4")]).unwrap();
        assert_eq!(parsed["isk_medium_amount"], 8.0);
        assert_eq!(
            parsed["corp_hop_days"], 4.0,
            "an env var wins over the file"
        );
        let skipped = parse_overrides(None, &[("REPORTER_THRESHOLD_CORP_HOP_DAYS", "  ")]).unwrap();
        assert!(skipped.is_empty(), "an empty variable is unset");
        assert!(parse_overrides(Some(r#"{"not_a_threshold": 1}"#), &[]).is_err());
        assert!(
            parse_overrides(None, &[("REPORTER_THRESHOLD_NO_SUCH", "1")])
                .unwrap_err()
                .contains("NO_SUCH")
        );
        assert!(parse_overrides(Some(r#"{"hostile_standing_max": 11}"#), &[]).is_err());
        assert!(parse_overrides(Some(r#"{"corp_hop_days": -1}"#), &[]).is_err());
        assert!(parse_overrides(Some("[]"), &[]).is_err());
    }

    #[test]
    fn party_kinds() {
        assert!(!is_player_character(1_000_125, None)); // NPC corp
        assert!(!is_player_character(3_008_416, None)); // agent
        assert!(!is_player_character(500_001, None)); // faction
        assert!(is_player_character(2_120_829_300, None));
        assert!(!is_player_character(98_000_001, Some("corporation")));
    }
}
