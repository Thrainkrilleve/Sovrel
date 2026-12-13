// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Alliance Auth import, slice 2 (docs/design/aa-import.md): app data. Blacklist (aa-blacklist),
//! fleets and PAPs (AFAT), doctrines and fits (Fittings), SRP (aasrp) and buyback program
//! settings (Buyback Program).
//!
//! Runs inside the import's transaction, after the accounts and characters are in, so AA users
//! map to Sovrel accounts through `import_links`. Everything is added, never overwritten: an
//! entry Sovrel already has stays as it is, so importing a newer export adds what is new.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    AppState,
    admin::{AdminError, Tx, db_error},
};

// ---------------------------------------------------------------------------
// The export's sections
// ---------------------------------------------------------------------------

#[derive(Deserialize, Debug)]
pub struct AaBlacklistNote {
    pub eve_id: i64,
    pub name: String,
    pub category: String,
    #[serde(default)]
    pub blacklisted: bool,
    #[serde(default)]
    pub restricted: bool,
    #[serde(default)]
    pub ultra_restricted: bool,
    #[serde(default)]
    pub added_by: String,
    #[serde(default)]
    pub added_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub reason: String,
}

#[derive(Deserialize, Debug)]
pub struct AaFleet {
    pub id: i64,
    #[serde(default)]
    pub name: String,
    pub created: DateTime<Utc>,
    #[serde(default)]
    pub creator_user_id: Option<i64>,
    #[serde(default)]
    pub fc_character_id: Option<i64>,
    #[serde(default)]
    pub fleet_type: String,
    #[serde(default)]
    pub doctrine: String,
    #[serde(default)]
    pub duration_minutes: Option<i64>,
}

#[derive(Deserialize, Debug)]
pub struct AaPap {
    pub fleet_id: i64,
    pub character_id: i64,
    #[serde(default)]
    pub ship_type_id: Option<i32>,
    #[serde(default)]
    pub solar_system_id: Option<i32>,
}

#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct AaFitItem {
    pub type_id: i32,
    pub flag: String,
    pub quantity: i32,
}

#[derive(Deserialize, Debug)]
pub struct AaFitting {
    pub id: i64,
    pub name: String,
    pub ship_type_id: i32,
    #[serde(default)]
    pub items: Vec<AaFitItem>,
}

#[derive(Deserialize, Debug)]
pub struct AaDoctrine {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub fittings: Vec<i64>,
}

#[derive(Deserialize, Debug)]
pub struct AaSrpLink {
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub fleet_time: Option<DateTime<Utc>>,
}

#[derive(Deserialize, Debug)]
pub struct AaSrpRequest {
    pub id: i64,
    #[serde(default)]
    pub srp_link_id: Option<i64>,
    #[serde(default)]
    pub creator_user_id: Option<i64>,
    #[serde(default)]
    pub character_id: Option<i64>,
    #[serde(default)]
    pub killmail_id: Option<i64>,
    #[serde(default)]
    pub killboard_link: String,
    #[serde(default)]
    pub info: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub payout_amount: Option<i64>,
    #[serde(default)]
    pub reject_info: String,
    #[serde(default)]
    pub post_time: Option<DateTime<Utc>>,
}

#[derive(Deserialize, Debug)]
pub struct AaBuybackProgram {
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub tax: f64,
    #[serde(default)]
    pub price_type: String,
    #[serde(default)]
    pub receiver_character_id: Option<i64>,
    #[serde(default)]
    pub locations: Vec<String>,
    #[serde(default)]
    pub item_rules: i64,
}

/// The app sections of an export. Flattened into the import's body.
#[derive(Deserialize, Default, Debug)]
pub struct Apps {
    #[serde(default)]
    pub blacklist_notes: Vec<AaBlacklistNote>,
    #[serde(default)]
    pub fleets: Vec<AaFleet>,
    #[serde(default)]
    pub paps: Vec<AaPap>,
    #[serde(default)]
    pub fittings: Vec<AaFitting>,
    #[serde(default)]
    pub doctrines: Vec<AaDoctrine>,
    #[serde(default)]
    pub srp_links: Vec<AaSrpLink>,
    #[serde(default)]
    pub srp_requests: Vec<AaSrpRequest>,
    #[serde(default)]
    pub buyback_programs: Vec<AaBuybackProgram>,
    #[serde(default)]
    pub buyback_contract_count: Option<u64>,
}

impl Apps {
    /// Blacklisted entities, once each: AA can hold several notes on one.
    fn blacklisted(&self) -> impl Iterator<Item = &AaBlacklistNote> {
        let mut seen = HashSet::new();
        self.blacklist_notes
            .iter()
            .filter(|n| n.blacklisted && entity_type(&n.category).is_some())
            .filter(move |n| seen.insert(n.eve_id))
    }

    /// Sections that go to a corporation or alliance (the one picked in the preview).
    pub fn needs_unit(&self) -> bool {
        !(self.fleets.is_empty()
            && self.fittings.is_empty()
            && self.doctrines.is_empty()
            && self.srp_requests.is_empty()
            && self.buyback_programs.is_empty())
    }

    /// Fits in no doctrine land in one doctrine of their own.
    fn loose_fits(&self) -> Vec<&AaFitting> {
        let listed: HashSet<i64> = self
            .doctrines
            .iter()
            .flat_map(|d| d.fittings.iter().copied())
            .collect();
        self.fittings
            .iter()
            .filter(|f| !listed.contains(&f.id))
            .collect()
    }
}

fn entity_type(category: &str) -> Option<&'static str> {
    match category.to_ascii_lowercase().as_str() {
        "character" => Some("character"),
        "corporation" => Some("corporation"),
        "alliance" => Some("alliance"),
        _ => None,
    }
}

/// AFAT's free-text fleet type, as one of Sovrel's kinds.
pub fn fleet_kind(text: &str) -> &'static str {
    let t = text.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| t.contains(w));
    if has(&["cta", "call to arms"]) {
        "cta"
    } else if has(&["strat"]) {
        "stratop"
    } else if has(&["roam", "gate camp", "gatecamp"]) {
        "roam"
    } else if has(&["home", "defen", "defence", "def "]) {
        "home_defense"
    } else if has(&["mining", "mine"]) {
        "mining"
    } else if has(&["train", "class", "newbro", "1st timer", "first timer"]) {
        "training"
    } else {
        "other"
    }
}

/// aasrp's request status, as Sovrel's. `Approved` in a link that is closed or completed was
/// paid out; otherwise it is approved and not yet paid.
pub fn srp_status(request: &str, link: &str) -> Option<&'static str> {
    let link_done = matches!(link.to_ascii_lowercase().as_str(), "completed" | "closed");
    match request.to_ascii_lowercase().as_str() {
        "pending" => Some("pending"),
        "approved" if link_done => Some("paid"),
        "approved" => Some("approved"),
        "rejected" => Some("rejected"),
        _ => None,
    }
}

/// AA's tax (the share kept back) as Sovrel's rate (the share paid), 1 to 100.
pub fn buyback_rate(tax: f64) -> i16 {
    (100.0 - tax).round().clamp(1.0, 100.0) as i16
}

fn cut(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect()
}

// ---------------------------------------------------------------------------
// Preview
// ---------------------------------------------------------------------------

#[derive(Serialize, Debug)]
pub struct UnitOption {
    pub id: Uuid,
    pub kind: String,
    pub name: String,
}

#[derive(Serialize, Default, Debug)]
pub struct AppsPlan {
    pub blacklist: usize,
    /// Already on Sovrel's blacklist (or our own corporations and alliances): left as they are.
    pub blacklist_already: usize,
    /// Blacklisted characters that are on a Sovrel account: blacklist those accounts by hand.
    pub blacklist_on_sovrel: Vec<String>,
    pub fleets: usize,
    pub paps: usize,
    pub doctrines: usize,
    pub fits: usize,
    pub srp_requests: usize,
    pub buyback_programs: usize,
    pub buyback_contracts: Option<u64>,
    /// Where fleets, doctrines, SRP and buyback go; the admin picks one.
    pub needs_unit: bool,
    pub units: Vec<UnitOption>,
}

async fn on_sovrel(tx: &mut Tx<'_>, ids: &[i64]) -> Result<HashSet<i64>, AdminError> {
    let rows: Vec<i64> =
        sqlx::query_scalar("SELECT character_id FROM characters WHERE character_id = ANY($1)")
            .bind(ids)
            .fetch_all(&mut **tx)
            .await
            .map_err(db_error)?;
    Ok(rows.into_iter().collect())
}

/// EVE IDs on Sovrel's own blacklist, plus our own corporations and alliances: neither is added.
async fn present_on_blacklist(tx: &mut Tx<'_>, ids: &[i64]) -> Result<HashSet<i64>, AdminError> {
    let rows: Vec<Option<i64>> = sqlx::query_scalar(
        "SELECT entity_id FROM blacklist_entries WHERE source = 'sovrel' AND entity_id = ANY($1)
         UNION SELECT eve_id FROM org_units WHERE eve_id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(rows.into_iter().flatten().collect())
}

/// `characters` are the characters the import adds, so a blacklisted one that is about to join
/// an account is caught too.
pub async fn plan(
    tx: &mut Tx<'_>,
    apps: &Apps,
    characters: &HashSet<i64>,
) -> Result<AppsPlan, AdminError> {
    let ids: Vec<i64> = apps
        .blacklisted()
        .filter(|n| n.category.eq_ignore_ascii_case("character"))
        .map(|n| n.eve_id)
        .collect();
    let mut sovrel = on_sovrel(tx, &ids).await?;
    sovrel.extend(characters.iter().copied());
    let (on, off): (Vec<&AaBlacklistNote>, Vec<&AaBlacklistNote>) = apps
        .blacklisted()
        .partition(|n| n.category.eq_ignore_ascii_case("character") && sovrel.contains(&n.eve_id));
    let all: Vec<i64> = apps.blacklisted().map(|n| n.eve_id).collect();
    let present = present_on_blacklist(tx, &all).await?;
    let (already, off): (Vec<&AaBlacklistNote>, Vec<&AaBlacklistNote>) =
        off.into_iter().partition(|n| present.contains(&n.eve_id));
    let units = sqlx::query_as::<_, (Uuid, String, String)>(
        "SELECT id, kind, name FROM org_units
         ORDER BY CASE kind WHEN 'coalition' THEN 0 WHEN 'alliance' THEN 1 ELSE 2 END, name",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?
    .into_iter()
    .map(|(id, kind, name)| UnitOption { id, kind, name })
    .collect();
    let fleet_ids: HashSet<i64> = apps.fleets.iter().map(|f| f.id).collect();
    let loose = apps.loose_fits().len();
    Ok(AppsPlan {
        blacklist: off.len(),
        blacklist_already: already.len(),
        blacklist_on_sovrel: on.iter().map(|n| n.name.clone()).collect(),
        fleets: apps.fleets.len(),
        paps: apps
            .paps
            .iter()
            .filter(|p| fleet_ids.contains(&p.fleet_id))
            .count(),
        doctrines: apps.doctrines.len() + usize::from(loose > 0),
        fits: apps
            .doctrines
            .iter()
            .map(|d| d.fittings.len())
            .sum::<usize>()
            + loose,
        srp_requests: apps.srp_requests.len(),
        buyback_programs: apps.buyback_programs.len(),
        buyback_contracts: apps.buyback_contract_count,
        needs_unit: apps.needs_unit(),
        units,
    })
}

// ---------------------------------------------------------------------------
// Killmails for SRP, before the transaction
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ZkbEntry {
    killmail_id: i64,
    zkb: ZkbInfo,
}

#[derive(Deserialize)]
struct ZkbInfo {
    hash: String,
}

/// A killmail's hash from zKillboard, for AA links that carry only the ID.
async fn zkill_hash(state: &AppState, id: i64) -> Option<String> {
    let url = format!("https://zkillboard.com/api/killID/{id}/");
    let entries: Vec<ZkbEntry> = state
        .http
        .get(url)
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    entries
        .into_iter()
        .find(|e| e.killmail_id == id)
        .map(|e| e.zkb.hash)
        .filter(|h| h.len() == 40 && h.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Reads the killmails SRP requests point at that Sovrel hasn't read: the hash from the link,
/// from Kills a pilot shares, or from zKillboard; then the killmail from EVE. Runs before the
/// import's transaction (it calls out). Returns the killmails it couldn't read.
pub async fn fetch_srp_killmails(state: &AppState, apps: &Apps) -> BTreeSet<i64> {
    let mut wanted: BTreeMap<i64, Option<String>> = BTreeMap::new();
    for r in &apps.srp_requests {
        let parsed = crate::srp::parse_link(&r.killboard_link);
        let Some(id) = r.killmail_id.or(parsed.as_ref().map(|(id, _)| *id)) else {
            continue;
        };
        let hash = parsed.filter(|(p, _)| *p == id).and_then(|(_, h)| h);
        wanted.entry(id).or_insert(hash);
    }
    let ids: Vec<i64> = wanted.keys().copied().collect();
    let known: HashSet<i64> =
        sqlx::query_scalar("SELECT killmail_id FROM killmails WHERE killmail_id = ANY($1)")
            .bind(&ids)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default()
            .into_iter()
            .collect();
    let shared: HashMap<i64, String> = sqlx::query_as(
        "SELECT DISTINCT ON (killmail_id) killmail_id, killmail_hash FROM character_killmails
         WHERE killmail_id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default()
    .into_iter()
    .collect();
    let mut failed = BTreeSet::new();
    for (id, hash) in wanted {
        if known.contains(&id) {
            continue;
        }
        let hash = match hash.or_else(|| shared.get(&id).cloned()) {
            Some(h) => Some(h),
            None => zkill_hash(state, id).await,
        };
        let ok = match hash {
            Some(h) => crate::pilot::fetch_killmail(state, id, &h).await.is_ok(),
            None => false,
        };
        if !ok {
            tracing::warn!(killmail_id = id, "Imported SRP request: killmail not read");
            failed.insert(id);
        }
    }
    failed
}

// ---------------------------------------------------------------------------
// Apply
// ---------------------------------------------------------------------------

#[derive(Serialize, Default, Debug)]
pub struct AppsReport {
    pub blacklist_added: usize,
    pub fleets_added: usize,
    pub paps_added: usize,
    pub doctrines_added: usize,
    pub fits_added: usize,
    pub srp_added: usize,
    pub buyback_added: usize,
    /// What didn't come across, one line each, for the admin to do by hand.
    pub left_out: Vec<String>,
}

#[derive(sqlx::FromRow)]
struct TypeName {
    type_id: i32,
    name: String,
}

pub async fn run(
    tx: &mut Tx<'_>,
    apps: &Apps,
    import: Uuid,
    unit: Option<Uuid>,
    unread_killmails: &BTreeSet<i64>,
) -> Result<AppsReport, AdminError> {
    let mut r = AppsReport::default();
    let accounts = crate::aa_import::linked(tx, "user").await?;
    blacklist(tx, apps, &mut r).await?;
    match unit {
        Some(unit) => {
            let fleets = fleets(tx, apps, import, unit, &accounts, &mut r).await?;
            doctrines(tx, apps, import, unit, &mut r).await?;
            srp(tx, apps, unit, &accounts, &fleets, unread_killmails, &mut r).await?;
            buyback(tx, apps, import, unit, &mut r).await?;
        }
        None if apps.needs_unit() => r.left_out.push(
            "Fleets, doctrines, SRP and buyback: no corporation or alliance was picked, so none \
             were imported"
                .into(),
        ),
        None => {}
    }
    Ok(r)
}

async fn blacklist(tx: &mut Tx<'_>, apps: &Apps, r: &mut AppsReport) -> Result<(), AdminError> {
    let notes: Vec<&AaBlacklistNote> = apps.blacklisted().collect();
    let ids: Vec<i64> = notes.iter().map(|n| n.eve_id).collect();
    let sovrel = on_sovrel(tx, &ids).await?;
    let home: HashSet<i64> =
        sqlx::query_scalar("SELECT eve_id FROM org_units WHERE eve_id = ANY($1)")
            .bind(&ids)
            .fetch_all(&mut **tx)
            .await
            .map_err(db_error)?
            .into_iter()
            .collect();
    let mut already = 0;
    for n in notes {
        let kind = entity_type(&n.category).unwrap_or("character");
        if kind == "character" && sovrel.contains(&n.eve_id) {
            r.left_out.push(format!(
                "Blacklist: {} is on a Sovrel account; blacklist the account from its page",
                n.name
            ));
            continue;
        }
        if home.contains(&n.eve_id) {
            r.left_out.push(format!(
                "Blacklist: {} is one of our own corporations or alliances",
                n.name
            ));
            continue;
        }
        let restriction: i16 = if n.ultra_restricted {
            2
        } else if n.restricted {
            1
        } else {
            0
        };
        let added_on = n
            .added_at
            .map(|d| d.format("%b %-d, %Y").to_string())
            .unwrap_or_default();
        let done = sqlx::query(
            "INSERT INTO blacklist_entries (source, entity_id, entity_type, name, reason, added_by,
                                            added_on, restriction)
             VALUES ('sovrel', $1, $2, $3, $4, $5, $6, $7)
             ON CONFLICT (entity_id) WHERE source = 'sovrel' DO NOTHING",
        )
        .bind(n.eve_id)
        .bind(kind)
        .bind(cut(&n.name, 200))
        .bind(cut(&n.reason, 2000))
        .bind(cut(&n.added_by, 200))
        .bind(added_on)
        .bind(restriction)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        if done.rows_affected() == 0 {
            already += 1;
        }
        r.blacklist_added += done.rows_affected() as usize;
    }
    if already > 0 {
        r.left_out.push(format!(
            "Blacklist: {already} entries were already on Sovrel's blacklist and were left as they are"
        ));
    }
    Ok(())
}

/// AA fleet ID → Sovrel fleet, for linking SRP requests.
async fn fleets(
    tx: &mut Tx<'_>,
    apps: &Apps,
    import: Uuid,
    unit: Uuid,
    accounts: &HashMap<i64, Uuid>,
    r: &mut AppsReport,
) -> Result<HashMap<i64, Uuid>, AdminError> {
    let mut ids = crate::aa_import::linked(tx, "fleet").await?;
    let fcs: Vec<i64> = apps
        .fleets
        .iter()
        .filter_map(|f| f.fc_character_id)
        .collect();
    let registered = on_sovrel(tx, &fcs).await?;
    for f in &apps.fleets {
        if ids.contains_key(&f.id) {
            continue;
        }
        let name = match cut(&f.name, 100) {
            n if n.is_empty() => format!("Fleet {}", f.created.format("%Y-%m-%d %H:%M")),
            n => n,
        };
        let ended = f.created + Duration::minutes(f.duration_minutes.unwrap_or(0).max(0));
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO fleets (unit_id, name, kind, doctrine, fc_character_id, created_by,
                                 created_at, started_at, ended_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $7, $8) RETURNING id",
        )
        .bind(unit)
        .bind(&name)
        .bind(fleet_kind(&f.fleet_type))
        .bind(cut(&f.doctrine, 100))
        .bind(f.fc_character_id.filter(|c| registered.contains(c)))
        .bind(f.creator_user_id.and_then(|u| accounts.get(&u)))
        .bind(f.created)
        .bind(ended)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?;
        crate::aa_import::link(tx, "fleet", f.id, id, import).await?;
        ids.insert(f.id, id);
        r.fleets_added += 1;
    }
    let created: HashMap<i64, DateTime<Utc>> =
        apps.fleets.iter().map(|f| (f.id, f.created)).collect();
    for p in &apps.paps {
        let (Some(fleet), Some(at)) = (ids.get(&p.fleet_id), created.get(&p.fleet_id)) else {
            continue;
        };
        let done = sqlx::query(
            "INSERT INTO fleet_paps (fleet_id, character_id, ship_type_id, solar_system_id, source,
                                     recorded_at)
             VALUES ($1, $2, $3, $4, 'import', $5)
             ON CONFLICT (fleet_id, character_id) DO NOTHING",
        )
        .bind(fleet)
        .bind(p.character_id)
        .bind(p.ship_type_id)
        .bind(p.solar_system_id)
        .bind(at)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        r.paps_added += done.rows_affected() as usize;
    }
    Ok(ids)
}

/// AA ID for the doctrine that holds fits in no doctrine: AA IDs start at 1.
const LOOSE_FITS: i64 = 0;

async fn doctrines(
    tx: &mut Tx<'_>,
    apps: &Apps,
    import: Uuid,
    unit: Uuid,
    r: &mut AppsReport,
) -> Result<(), AdminError> {
    let by_id: HashMap<i64, &AaFitting> = apps.fittings.iter().map(|f| (f.id, f)).collect();
    let mut groups: Vec<(i64, String, String, Vec<&AaFitting>)> = apps
        .doctrines
        .iter()
        .map(|d| {
            let fits = d
                .fittings
                .iter()
                .filter_map(|id| by_id.get(id).copied())
                .collect();
            (d.id, d.name.clone(), d.description.clone(), fits)
        })
        .collect();
    let loose = apps.loose_fits();
    if !loose.is_empty() {
        groups.push((
            LOOSE_FITS,
            "Fittings from Alliance Auth".into(),
            "Fits that were in no doctrine in Alliance Auth.".into(),
            loose,
        ));
    }
    if groups.is_empty() {
        return Ok(());
    }
    let type_ids: Vec<i32> = apps
        .fittings
        .iter()
        .flat_map(|f| std::iter::once(f.ship_type_id).chain(f.items.iter().map(|i| i.type_id)))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let names: HashMap<i32, String> = sqlx::query_as::<_, TypeName>(
        "SELECT type_id, name FROM sde_types WHERE type_id = ANY($1)",
    )
    .bind(&type_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?
    .into_iter()
    .map(|t| (t.type_id, t.name))
    .collect();
    let mut linked = crate::aa_import::linked(tx, "doctrine").await?;
    for (aa_id, name, description, fits) in groups {
        let doctrine = match linked.get(&aa_id) {
            Some(id) => *id,
            None => {
                let name = match cut(&name, 100) {
                    n if n.is_empty() => "Doctrine from Alliance Auth".to_string(),
                    n => n,
                };
                let id: Uuid = sqlx::query_scalar(
                    "INSERT INTO doctrines (unit_id, name, description) VALUES ($1, $2, $3)
                     RETURNING id",
                )
                .bind(unit)
                .bind(name)
                .bind(cut(&description, 2000))
                .fetch_one(&mut **tx)
                .await
                .map_err(db_error)?;
                crate::aa_import::link(tx, "doctrine", aa_id, id, import).await?;
                linked.insert(aa_id, id);
                r.doctrines_added += 1;
                id
            }
        };
        for f in fits {
            let fit_name = match cut(&f.name, 100) {
                n if n.is_empty() => format!("Fit {}", f.id),
                n => n,
            };
            let Some(ship) = names.get(&f.ship_type_id) else {
                r.left_out.push(format!(
                    "Fit {fit_name}: the ship isn't in Sovrel's item list (load the SDE, then import again)"
                ));
                continue;
            };
            let missing = f
                .items
                .iter()
                .filter(|i| !names.contains_key(&i.type_id))
                .count();
            if missing > 0 {
                r.left_out.push(format!(
                    "Fit {fit_name}: {missing} item(s) aren't in Sovrel's item list (load the SDE, then import again)"
                ));
                continue;
            }
            let lines: Vec<(String, String, i32)> = f
                .items
                .iter()
                .map(|i| (names[&i.type_id].clone(), i.flag.clone(), i.quantity))
                .collect();
            let eft = crate::doctrines::to_eft(ship, &fit_name, &lines);
            let done = sqlx::query(
                "INSERT INTO doctrine_fits (doctrine_id, name, ship_type_id, eft, items)
                 SELECT $1, $2, $3, $4, $5
                 WHERE NOT EXISTS (SELECT 1 FROM doctrine_fits WHERE doctrine_id = $1 AND name = $2)",
            )
            .bind(doctrine)
            .bind(&fit_name)
            .bind(f.ship_type_id)
            .bind(&eft)
            .bind(sqlx::types::Json(&f.items))
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
            r.fits_added += done.rows_affected() as usize;
        }
    }
    Ok(())
}

async fn srp(
    tx: &mut Tx<'_>,
    apps: &Apps,
    unit: Uuid,
    accounts: &HashMap<i64, Uuid>,
    fleets: &HashMap<i64, Uuid>,
    unread: &BTreeSet<i64>,
    r: &mut AppsReport,
) -> Result<(), AdminError> {
    let links: HashMap<i64, &AaSrpLink> = apps.srp_links.iter().map(|l| (l.id, l)).collect();
    for q in &apps.srp_requests {
        let label = format!("SRP request {}", q.id);
        let killmail = q
            .killmail_id
            .or_else(|| crate::srp::parse_link(&q.killboard_link).map(|(id, _)| id));
        let Some(killmail) = killmail.filter(|k| !unread.contains(k)) else {
            r.left_out
                .push(format!("{label}: its killmail couldn't be read"));
            continue;
        };
        let Some(account) = q.creator_user_id.and_then(|u| accounts.get(&u)) else {
            r.left_out
                .push(format!("{label}: its pilot wasn't imported"));
            continue;
        };
        let link = q.srp_link_id.and_then(|l| links.get(&l));
        let Some(status) = srp_status(&q.status, link.map_or("", |l| l.status.as_str())) else {
            r.left_out
                .push(format!("{label}: unknown status '{}'", q.status));
            continue;
        };
        let character: Option<i64> =
            sqlx::query_scalar("SELECT victim_character_id FROM killmails WHERE killmail_id = $1")
                .bind(killmail)
                .fetch_optional(&mut **tx)
                .await
                .map_err(db_error)?
                .flatten();
        let Some(character) = character.or(q.character_id) else {
            r.left_out
                .push(format!("{label}: its killmail has no pilot"));
            continue;
        };
        let payout = q
            .payout_amount
            .filter(|_| status != "pending" && status != "rejected");
        if matches!(status, "approved" | "paid") && payout.is_none() {
            r.left_out
                .push(format!("{label}: approved without a payout"));
            continue;
        }
        // AFAT and aasrp don't link SRP to fleets; a fleet that was imported is used when an
        // SRP link names it exactly.
        let fleet = link.and_then(|l| {
            apps.fleets
                .iter()
                .find(|f| !l.name.is_empty() && f.name.trim() == l.name.trim())
                .and_then(|f| fleets.get(&f.id))
        });
        let mut note = q.info.trim().to_string();
        if let Some(l) = link.filter(|l| !l.name.is_empty()) {
            note = format!("{} (SRP link: {})", note, l.name)
                .trim()
                .to_string();
        }
        let decided =
            (status != "pending").then(|| q.post_time.or(link.and_then(|l| l.fleet_time)));
        let done = sqlx::query(
            "INSERT INTO srp_requests (unit_id, account_id, character_id, killmail_id, fleet_id, note,
                                       status, payout, reason, decided_at, paid_at, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, COALESCE($12, NOW()))
             ON CONFLICT (killmail_id) DO NOTHING",
        )
        .bind(unit)
        .bind(account)
        .bind(character)
        .bind(killmail)
        .bind(fleet)
        .bind(cut(&note, 500))
        .bind(status)
        .bind(payout)
        .bind(cut(&q.reject_info, 500))
        .bind(decided.flatten())
        .bind((status == "paid").then_some(decided.flatten()).flatten())
        .bind(q.post_time)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        if done.rows_affected() == 0 {
            r.left_out.push(format!(
                "{label}: this loss already has an SRP claim in Sovrel, left as it is"
            ));
        }
        r.srp_added += done.rows_affected() as usize;
    }
    Ok(())
}

async fn buyback(
    tx: &mut Tx<'_>,
    apps: &Apps,
    import: Uuid,
    unit: Uuid,
    r: &mut AppsReport,
) -> Result<(), AdminError> {
    if let Some(n) = apps.buyback_contract_count.filter(|n| *n > 0) {
        r.left_out.push(format!(
            "Buyback: {n} past contracts stay in Alliance Auth (Sovrel starts with new quotes)"
        ));
    }
    let linked = crate::aa_import::linked(tx, "buyback").await?;
    for p in &apps.buyback_programs {
        let name = match cut(&p.name, 100) {
            n if n.is_empty() => "Buyback".to_string(),
            n => n,
        };
        if linked.contains_key(&p.id) {
            continue;
        }
        let taken: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM buyback_programs WHERE unit_id = $1)")
                .bind(unit)
                .fetch_one(&mut **tx)
                .await
                .map_err(db_error)?;
        if taken {
            r.left_out.push(format!(
                "Buyback {name}: this corporation or alliance already has a program (one each)"
            ));
            continue;
        }
        let receiver = match p.receiver_character_id {
            Some(c) if !on_sovrel(tx, &[c]).await?.is_empty() => c,
            _ => {
                r.left_out.push(format!(
                    "Buyback {name}: its contract character isn't on Sovrel; set the program up by hand"
                ));
                continue;
            }
        };
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO buyback_programs (unit_id, name, receiver_character_id, location,
                                           rate_percent, enabled)
             VALUES ($1, $2, $3, $4, $5, FALSE) RETURNING id",
        )
        .bind(unit)
        .bind(&name)
        .bind(receiver)
        .bind(cut(&p.locations.join(", "), 100))
        .bind(buyback_rate(p.tax))
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?;
        crate::aa_import::link(tx, "buyback", p.id, id, import).await?;
        r.buyback_added += 1;
        r.left_out.push(format!(
            "Buyback {name}: imported turned off. Check it (Sovrel pays a share of the Jita buy \
             price; AA used {} prices) and turn it on",
            if p.price_type.is_empty() {
                "its own"
            } else {
                &p.price_type
            }
        ));
        if p.item_rules > 0 {
            r.left_out.push(format!(
                "Buyback {name}: {} per-item rules (taxes, items refused) have no place in Sovrel",
                p.item_rules
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fleet_kinds() {
        assert_eq!(fleet_kind("CTA - Home"), "cta");
        assert_eq!(fleet_kind("STRAT"), "stratop");
        assert_eq!(fleet_kind("Gate Camp"), "roam");
        assert_eq!(fleet_kind("Mining"), "mining");
        assert_eq!(fleet_kind("1st timer"), "training");
        assert_eq!(fleet_kind("Corp"), "other");
        assert_eq!(fleet_kind(""), "other");
    }

    #[test]
    fn srp_statuses() {
        assert_eq!(srp_status("Pending", "Active"), Some("pending"));
        assert_eq!(srp_status("Approved", "Active"), Some("approved"));
        assert_eq!(srp_status("Approved", "Completed"), Some("paid"));
        assert_eq!(srp_status("Rejected", "Closed"), Some("rejected"));
        assert_eq!(srp_status("Odd", "Active"), None);
    }

    #[test]
    fn tax_becomes_rate() {
        assert_eq!(buyback_rate(10.0), 90);
        assert_eq!(buyback_rate(0.0), 100);
        assert_eq!(buyback_rate(150.0), 1);
    }

    #[test]
    fn one_blacklist_entry_per_entity() {
        let apps: Apps = serde_json::from_value(serde_json::json!({
            "blacklist_notes": [
                {"eve_id": 1, "name": "A", "category": "character", "blacklisted": true},
                {"eve_id": 1, "name": "A", "category": "character", "blacklisted": true},
                {"eve_id": 2, "name": "B", "category": "corporation", "blacklisted": false},
                {"eve_id": 3, "name": "C", "category": "faction", "blacklisted": true}
            ]
        }))
        .unwrap();
        let ids: Vec<i64> = apps.blacklisted().map(|n| n.eve_id).collect();
        assert_eq!(ids, vec![1]);
    }

    #[test]
    fn fits_in_no_doctrine_are_loose() {
        let apps: Apps = serde_json::from_value(serde_json::json!({
            "fittings": [
                {"id": 1, "name": "A", "ship_type_id": 1},
                {"id": 2, "name": "B", "ship_type_id": 1}
            ],
            "doctrines": [{"id": 1, "name": "D", "fittings": [1]}]
        }))
        .unwrap();
        let loose: Vec<i64> = apps.loose_fits().iter().map(|f| f.id).collect();
        assert_eq!(loose, vec![2]);
        assert!(apps.needs_unit());
        assert!(!Apps::default().needs_unit());
    }
}
