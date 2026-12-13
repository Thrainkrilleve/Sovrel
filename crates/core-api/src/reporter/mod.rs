// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Background checks: a port of Reporter (aa-reporter 0.17.1) into Sovrel. Detection rules are
//! data in `reporter_rules`, built under Admin → Background Checks → Rules (`rules/`). The
//! numbers in [`DEFAULT_THRESHOLDS`] are starting values a typical corporation can run with.
//! Change them on that page. `REPORTER_THRESHOLDS_FILE` and `REPORTER_THRESHOLD_*` are an
//! optional extra layer (see `docs/wiki/Configuration.md`). A value saved on the page wins.
//!
//! - **Rules** (`rules/`) are the detection checks: condition primitives combined with AND or
//!   OR, stored in the database, evaluated by `checks.rs`.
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
//! at length and never a mail subject. An operator's saved rules stay in their database.

// Row tuples straight from SQL read more plainly than one-off structs.
#![allow(clippy::type_complexity)]

pub mod alerts;
pub mod api;
pub mod blacklist;
pub mod checks;
pub mod describe;
// List and lookup helpers. Some items are only used while a run is evaluating rules.
#[allow(dead_code)]
pub mod lists;
#[allow(dead_code)]
pub mod lookups;
pub mod purge;
pub mod report;
pub mod rules;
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

/// Starting values for a typical corporation. Tune them on Admin → Background Checks.
/// A key missing from the saved admin config falls back to `REPORTER_THRESHOLD_*`, then
/// `REPORTER_THRESHOLDS_FILE`, then the number here. The third field is the short help line.
pub const DEFAULT_THRESHOLDS: &[(&str, f64, &str)] = &[
    (
        "isk_medium_amount",
        1_000_000_000.0,
        "A player donation at least this large is rated Medium.",
    ),
    (
        "hostile_standing_max",
        -5.0,
        "A standing at or below this counts as hostile. From -10 to 10.",
    ),
    (
        "friendly_standing_min",
        5.0,
        "A standing at or above this counts as friendly. From -10 to 10.",
    ),
    (
        "hostile_mail_days",
        90.0,
        "For members, mail this recent is checked against the hostile list.",
    ),
    (
        "member_report_days",
        90.0,
        "For members, the report shows activity this recent. Applicants are checked on everything.",
    ),
    (
        "applicant_background_days",
        365.0,
        "For applicants, items older than this are listed as background.",
    ),
    (
        "corp_hop_days",
        30.0,
        "A corporation stay shorter than this counts as a hop.",
    ),
    (
        "lookup_batch",
        100.0,
        "How many outside characters are looked up from public data each run.",
    ),
    (
        "lookup_refresh_days",
        7.0,
        "Look an outside character up again after this many days.",
    ),
    (
        "corp_cluster_min_characters",
        3.0,
        "How many outside characters in one corporation count as a cluster.",
    ),
];

/// Plain-English label and unit for each built-in threshold. The help line is the third
/// field of [`DEFAULT_THRESHOLDS`].
const THRESHOLD_LABELS: &[(&str, &str, &str)] = &[
    ("isk_medium_amount", "Medium donation", "ISK"),
    ("hostile_standing_max", "Hostile standing", "standing"),
    ("friendly_standing_min", "Friendly standing", "standing"),
    ("hostile_mail_days", "Hostile mail window", "days"),
    ("member_report_days", "Member report window", "days"),
    ("applicant_background_days", "Applicant background", "days"),
    ("corp_hop_days", "Corporation hop", "days"),
    ("lookup_batch", "Lookup batch", "characters"),
    ("lookup_refresh_days", "Lookup refresh", "days"),
    (
        "corp_cluster_min_characters",
        "Corporation cluster",
        "characters",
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

    /// Saved admin value, then `over` (an environment variable over a file), then the starting value.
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
}

/// Every threshold: [`DEFAULT_THRESHOLDS`], then any extra keys [`checks::declared_thresholds`]
/// still reports. Rules carry their own numbers, so that list is empty. A declared key that
/// repeats a public one is ignored.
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

/// The built-in starting value for `key`: the number in [`DEFAULT_THRESHOLDS`], or the default
/// the installed checks declared. Panics on a name that is in neither.
///
/// The name stays `placeholder_threshold` so a private check file can keep calling it.
pub fn placeholder_threshold(key: &str) -> f64 {
    all_thresholds()
        .find(|(k, _, _)| *k == key)
        .map(|(_, v, _)| *v)
        .unwrap_or_else(|| panic!("unknown Reporter threshold {key}"))
}

/// The value an admin sees as the default: an environment variable or file, else the starting value.
pub fn deployment_default(key: &str) -> f64 {
    deployment_overrides()
        .get(key)
        .copied()
        .unwrap_or_else(|| placeholder_threshold(key))
}

fn is_standing_key(key: &str) -> bool {
    key.ends_with("_standing_max") || key.ends_with("_standing_min")
}

/// Label, unit, help line and the range the settings page checks. Built-in keys have all three
/// strings. A threshold declared by installed checks uses its own description as the label.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThresholdMeta {
    pub key: &'static str,
    pub builtin: f64,
    pub label: &'static str,
    pub unit: &'static str,
    pub help: &'static str,
    pub min: f64,
    pub max: Option<f64>,
}

pub fn threshold_meta(key: &str) -> Option<ThresholdMeta> {
    let (k, builtin, described) = all_thresholds().find(|(k, _, _)| *k == key)?;
    let (label, unit, help) = match THRESHOLD_LABELS.iter().find(|(name, _, _)| *name == *k) {
        Some((_, label, unit)) => (*label, *unit, *described),
        None => {
            let unit = if is_standing_key(k) {
                "standing"
            } else if k.ends_with("_days") {
                "days"
            } else {
                ""
            };
            (*described, unit, "")
        }
    };
    let (min, max) = if is_standing_key(k) {
        (-10.0, Some(10.0))
    } else {
        (0.0, None)
    };
    Some(ThresholdMeta {
        key: k,
        builtin: *builtin,
        label,
        unit,
        help,
        min,
        max,
    })
}

/// Same rules as the settings page: known key, finite, standings in -10..=10, nothing else negative.
pub fn validate_threshold(key: &str, value: f64) -> Result<(), String> {
    if !known_threshold(key) {
        return Err(format!("Unknown setting {key}"));
    }
    if !value.is_finite() || value.abs() > 1e15 {
        return Err(format!("{key} must be a number"));
    }
    if is_standing_key(key) && !(-10.0..=10.0).contains(&value) {
        return Err("Standings run from -10 to 10".into());
    }
    if !is_standing_key(key) && value < 0.0 {
        return Err(format!("{key} can't be negative"));
    }
    Ok(())
}

/// Store `value` on the admin config, or clear it (`None`) so the next layer applies.
pub fn set_saved_threshold(
    config: &mut Config,
    key: &str,
    value: Option<f64>,
) -> Result<(), String> {
    match value {
        Some(v) => {
            validate_threshold(key, v)?;
            config.thresholds.insert(key.to_string(), v);
        }
        None => {
            if !known_threshold(key) {
                return Err(format!("Unknown setting {key}"));
            }
            config.thresholds.remove(key);
        }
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

/// `SOVREL_REPORTER_CHECKS` used to compile a private Rust file into the binary. That hook is
/// gone. A set variable is logged and ignored so an old install still boots.
pub fn warn_retired_checks_hook() {
    let Ok(path) = std::env::var("SOVREL_REPORTER_CHECKS") else {
        return;
    };
    let path = path.trim();
    if path.is_empty() {
        return;
    }
    tracing::error!(
        path,
        "SOVREL_REPORTER_CHECKS is ignored. Detection rules are data in your database. Build them under Admin → Background Checks → Rules. See docs/wiki/Development.md."
    );
}

/// Read `REPORTER_THRESHOLDS_FILE` and `REPORTER_THRESHOLD_*` once, at startup.
/// A bad file or variable refuses to boot. Unset keys stay on the starting value.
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
    fn starting_values_are_a_typical_corp_and_labelled() {
        assert_eq!(placeholder_threshold("isk_medium_amount"), 1_000_000_000.0);
        assert_eq!(placeholder_threshold("hostile_standing_max"), -5.0);
        assert_eq!(placeholder_threshold("friendly_standing_min"), 5.0);
        assert_eq!(placeholder_threshold("hostile_mail_days"), 90.0);
        assert_eq!(placeholder_threshold("member_report_days"), 90.0);
        assert_eq!(placeholder_threshold("applicant_background_days"), 365.0);
        assert_eq!(placeholder_threshold("corp_hop_days"), 30.0);
        assert_eq!(placeholder_threshold("lookup_batch"), 100.0);
        assert_eq!(placeholder_threshold("lookup_refresh_days"), 7.0);
        assert_eq!(placeholder_threshold("corp_cluster_min_characters"), 3.0);
        assert_eq!(THRESHOLD_LABELS.len(), DEFAULT_THRESHOLDS.len());
        for (key, value, help) in DEFAULT_THRESHOLDS {
            let meta = threshold_meta(key).unwrap();
            assert_eq!(meta.builtin, *value);
            assert_eq!(meta.help, *help);
            assert!(!meta.label.is_empty(), "{key} needs a label");
            assert!(!meta.unit.is_empty(), "{key} needs a unit");
            assert!(validate_threshold(key, *value).is_ok(), "{key}");
        }
    }

    #[test]
    fn saved_value_beats_env_which_beats_file_which_beats_starting_value() {
        let file = r#"{"corp_hop_days": 12, "isk_medium_amount": 8}"#;
        let over =
            parse_overrides(Some(file), &[("REPORTER_THRESHOLD_CORP_HOP_DAYS", "4")]).unwrap();
        assert_eq!(
            over["isk_medium_amount"], 8.0,
            "the file supplies a missing env key"
        );
        assert_eq!(over["corp_hop_days"], 4.0, "an env var wins over the file");
        let mut c = Config::default();
        assert_eq!(
            c.resolve("lookup_batch", &over),
            100.0,
            "a key in neither layer uses the starting value"
        );
        assert_eq!(c.resolve("corp_hop_days", &over), 4.0);
        assert_eq!(c.resolve("corp_hop_days", &BTreeMap::new()), 30.0);
        set_saved_threshold(&mut c, "corp_hop_days", Some(9.0)).unwrap();
        assert_eq!(c.resolve("corp_hop_days", &over), 9.0, "a saved value wins");
        assert_eq!(c.days("corp_hop_days"), chrono::Duration::days(9));
        set_saved_threshold(&mut c, "corp_hop_days", None).unwrap();
        assert_eq!(
            c.resolve("corp_hop_days", &over),
            4.0,
            "reset clears the saved value and the env var applies again"
        );
        assert!(
            !c.thresholds.contains_key("corp_hop_days"),
            "reset removes the key rather than storing the starting value"
        );
    }

    #[test]
    fn threshold_ranges_match_the_settings_page() {
        for (key, _, _) in DEFAULT_THRESHOLDS {
            let meta = threshold_meta(key).unwrap();
            assert!(validate_threshold(key, meta.min).is_ok(), "{key} min");
            if let Some(max) = meta.max {
                assert!(validate_threshold(key, max).is_ok(), "{key} max");
                assert!(validate_threshold(key, max + 0.1).is_err(), "{key}");
            }
            assert!(validate_threshold(key, meta.min - 0.1).is_err(), "{key}");
        }
        assert!(validate_threshold("hostile_standing_max", -10.0).is_ok());
        assert!(validate_threshold("friendly_standing_min", 10.0).is_ok());
        assert_eq!(
            validate_threshold("hostile_standing_max", 11.0).unwrap_err(),
            "Standings run from -10 to 10"
        );
        assert!(validate_threshold("friendly_standing_min", -10.1).is_err());
        assert_eq!(
            validate_threshold("corp_hop_days", -1.0).unwrap_err(),
            "corp_hop_days can't be negative"
        );
        assert!(validate_threshold("isk_medium_amount", 0.0).is_ok());
        assert!(validate_threshold("lookup_batch", f64::NAN).is_err());
        assert!(validate_threshold("lookup_batch", f64::INFINITY).is_err());
        assert!(validate_threshold("lookup_batch", 1e15 + 1.0).is_err());
        assert!(
            validate_threshold("not_a_threshold", 1.0)
                .unwrap_err()
                .contains("Unknown setting")
        );
        let mut c = Config::default();
        assert!(set_saved_threshold(&mut c, "corp_hop_days", Some(-1.0)).is_err());
        assert!(c.thresholds.is_empty(), "a rejected value is not stored");
        assert!(set_saved_threshold(&mut c, "no_such", None).is_err());
        assert!(set_saved_threshold(&mut c, "hostile_standing_max", Some(-5.0)).is_ok());
    }

    #[test]
    fn the_public_build_declares_no_extra_thresholds() {
        assert_eq!(all_thresholds().count(), DEFAULT_THRESHOLDS.len());
        assert!(!known_threshold("donor_burst_min_payers"));
    }

    #[test]
    fn private_threshold_config_rejects_bad_input() {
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
