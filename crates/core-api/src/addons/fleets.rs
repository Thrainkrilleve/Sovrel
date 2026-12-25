// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Fleets and PAPs for add-ons (`sovrel:addon/fleets`, WIT 0.1.3).
//!
//! - **Asked for and approved.** Only an add-on whose manifest says `[sovrel] fleets = true`,
//!   which the admin approved at install, reads anything here.
//! - **Narrowed by the admin.** On Admin → Add-ons an admin can limit the reads to chosen pages,
//!   each with every page under it (`addon_fleet_pages`). An add-on narrowed to pages that were
//!   since deleted reads nothing.
//! - **Least data.** A fleet is its id, page, name, type, start and end; a PAP is the character,
//!   its account (none when unregistered), how it was recorded and when. No FC, ship, system,
//!   PAP link or tracking detail.
//! - **Counted.** Reads are counted per day ([`super::usage`]) and shown on the admin card, not
//!   written one by one to the audit log.
//! - **Fleets off.** While the Fleets module is switched off every call is refused.

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::org::Who;
use super::runtime::{Fleet, FleetList, Pap};
use super::usage;
use crate::{
    AppState,
    admin::{AdminError, audit, bad, db_error, not_found},
    client_ip::ClientIp,
    session::{self, CurrentAccount},
};

/// Fleets returned per `list` call.
pub const PAGE_SIZE: i64 = 500;
/// How far back `list` reaches: more than the year Sovrel keeps fleets.
pub const MAX_DAYS: i64 = 400;
/// PAPs returned for one fleet at most.
const MAX_PAPS: i64 = 5000;

fn unavailable(_: sqlx::Error) -> String {
    "Sovrel's data isn't available right now".into()
}

async fn allowed(db: &PgPool, who: &Who) -> Result<(), String> {
    if !who.reads.fleets {
        return Err("This add-on didn't ask to read fleets ([sovrel] fleets = true)".into());
    }
    let off = crate::modules::off(db).await.map_err(unavailable)?;
    if off.contains(&"fleets") {
        return Err("Fleets is switched off on Admin → Organisation".into());
    }
    Ok(())
}

/// The pages whose fleets the add-on may read: `None` for every page.
async fn scope(db: &PgPool, addon: Uuid) -> Result<Option<Vec<Uuid>>, String> {
    let limited: bool = sqlx::query_scalar("SELECT fleet_pages_limited FROM addons WHERE id = $1")
        .bind(addon)
        .fetch_optional(db)
        .await
        .map_err(unavailable)?
        .unwrap_or(true);
    if !limited {
        return Ok(None);
    }
    let units: Vec<Uuid> = sqlx::query_scalar(
        "WITH RECURSIVE allowed AS (
             SELECT unit_id AS id, 0 AS depth FROM addon_fleet_pages WHERE addon_id = $1
             UNION
             SELECT u.id, a.depth + 1 FROM org_units u JOIN allowed a ON u.parent_id = a.id
             WHERE a.depth < 8
         )
         SELECT DISTINCT id FROM allowed",
    )
    .bind(addon)
    .fetch_all(db)
    .await
    .map_err(unavailable)?;
    Ok(Some(units))
}

/// `<microseconds>_<fleet id>`: where the next call starts.
fn cursor_of(started: DateTime<Utc>, id: Uuid) -> String {
    format!("{}_{id}", started.timestamp_micros())
}

fn parse_cursor(c: &str) -> Option<(DateTime<Utc>, Uuid)> {
    let (micros, id) = c.split_once('_')?;
    Some((
        DateTime::from_timestamp_micros(micros.parse().ok()?)?,
        id.parse().ok()?,
    ))
}

type FleetRow = (
    Uuid,
    Uuid,
    String,
    String,
    DateTime<Utc>,
    Option<DateTime<Utc>>,
);

pub async fn list(
    db: &PgPool,
    who: &Who,
    since: i64,
    cursor: Option<String>,
) -> Result<FleetList, String> {
    allowed(db, who).await?;
    let floor = Utc::now() - chrono::Duration::days(MAX_DAYS);
    let since = DateTime::from_timestamp(since, 0)
        .ok_or("`since` isn't a time")?
        .max(floor);
    let after = match cursor.as_deref() {
        Some(c) => Some(parse_cursor(c).ok_or("That cursor isn't one Sovrel gave")?),
        None => None,
    };
    let scope = scope(db, who.addon_id).await?;
    let mut rows: Vec<FleetRow> = sqlx::query_as(
        "SELECT id, unit_id, name, kind, started_at, ended_at FROM fleets
         WHERE started_at >= $1
           AND ($2::UUID[] IS NULL OR unit_id = ANY($2))
           AND ($3::TIMESTAMPTZ IS NULL OR (started_at, id) > ($3, $4))
         ORDER BY started_at, id LIMIT $5",
    )
    .bind(since)
    .bind(scope.as_deref())
    .bind(after.map(|a| a.0))
    .bind(after.map(|a| a.1).unwrap_or_default())
    .bind(PAGE_SIZE + 1)
    .fetch_all(db)
    .await
    .map_err(unavailable)?;
    let more = rows.len() as i64 > PAGE_SIZE;
    rows.truncate(PAGE_SIZE as usize);
    let next = more
        .then(|| rows.last().map(|r| cursor_of(r.4, r.0)))
        .flatten();
    usage::count(db, who.addon_id, usage::FLEET_READS, 1).await;
    Ok(FleetList {
        fleets: rows
            .into_iter()
            .map(|r| Fleet {
                id: r.0.to_string(),
                page_id: r.1.to_string(),
                name: r.2,
                kind: r.3,
                started_at: r.4.timestamp(),
                ended_at: r.5.map(|e| e.timestamp()),
            })
            .collect(),
        next,
    })
}

pub async fn paps(db: &PgPool, who: &Who, fleet: &str) -> Result<Vec<Pap>, String> {
    allowed(db, who).await?;
    const GONE: &str = "No such fleet, or this add-on may not read it";
    let fleet: Uuid = fleet.parse().map_err(|_| GONE.to_string())?;
    let scope = scope(db, who.addon_id).await?;
    let visible: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM fleets WHERE id = $1
                        AND ($2::UUID[] IS NULL OR unit_id = ANY($2)))",
    )
    .bind(fleet)
    .bind(scope.as_deref())
    .fetch_one(db)
    .await
    .map_err(unavailable)?;
    if !visible {
        return Err(GONE.into());
    }
    let rows: Vec<(i64, Option<Uuid>, String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT p.character_id, c.account_id, p.source, p.recorded_at
         FROM fleet_paps p LEFT JOIN characters c ON c.character_id = p.character_id
         WHERE p.fleet_id = $1 ORDER BY p.recorded_at, p.character_id LIMIT $2",
    )
    .bind(fleet)
    .bind(MAX_PAPS)
    .fetch_all(db)
    .await
    .map_err(unavailable)?;
    usage::count(db, who.addon_id, usage::PAP_ROWS, rows.len() as i64).await;
    Ok(rows
        .into_iter()
        .map(|r| Pap {
            character_id: r.0,
            account_id: r.1.map(|a| a.to_string()),
            source: r.2,
            recorded_at: r.3.timestamp(),
        })
        .collect())
}

// ---- Admin: which pages an add-on reads fleets of ---------------------------------------

#[derive(Serialize)]
pub struct FleetPages {
    /// False: every page.
    pub limited: bool,
    pub pages: Vec<Uuid>,
}

pub async fn chosen(db: &PgPool, addon: Uuid) -> Result<FleetPages, sqlx::Error> {
    let limited: bool = sqlx::query_scalar("SELECT fleet_pages_limited FROM addons WHERE id = $1")
        .bind(addon)
        .fetch_one(db)
        .await?;
    let pages = sqlx::query_scalar(
        "SELECT unit_id FROM addon_fleet_pages WHERE addon_id = $1 ORDER BY unit_id",
    )
    .bind(addon)
    .fetch_all(db)
    .await?;
    Ok(FleetPages { limited, pages })
}

#[derive(Serialize, sqlx::FromRow)]
pub struct PageChoice {
    id: Uuid,
    kind: String,
    name: String,
    parent_id: Option<Uuid>,
}

/// `GET /admin/addons/pages`: every page, for choosing which an add-on reads fleets of.
pub async fn page_choices(
    State(state): State<AppState>,
    account: CurrentAccount,
) -> Result<Json<Vec<PageChoice>>, AdminError> {
    super::require(&account)?;
    let rows = sqlx::query_as(
        "SELECT id, kind, name, parent_id FROM org_units
         ORDER BY CASE kind WHEN 'coalition' THEN 0 WHEN 'alliance' THEN 1 ELSE 2 END, name",
    )
    .fetch_all(&state.db)
    .await
    .map_err(db_error)?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FleetPagesInput {
    /// Null: every page. A list: only these pages and the pages under them.
    pages: Option<Vec<Uuid>>,
}

/// `PUT /admin/addons/{slug}/fleet-pages`: narrows (or widens again) what the add-on reads.
pub async fn set_pages(
    State(state): State<AppState>,
    account: CurrentAccount,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Json(input): Json<FleetPagesInput>,
) -> Result<StatusCode, AdminError> {
    session::require_same_origin(&headers, &state.config.public_origin())?;
    super::require(&account)?;
    if input.pages.as_ref().is_some_and(|p| p.len() > 500) {
        return Err(bad("Choose at most 500 pages"));
    }
    let widening = input.pages.is_none();
    if widening {
        // Opening every page's fleets is the bigger grant: it takes a passkey, like installing.
        crate::mfa::require_step_up(
            &state,
            &account,
            crate::mfa::Level::WebAuthn,
            "addon.fleet_pages_set",
        )
        .await?;
    }
    let mut tx = state.db.begin().await.map_err(db_error)?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM addons WHERE slug = $1 AND status <> 'uninstalled'
           AND (manifest->'sovrel'->>'fleets')::BOOLEAN IS TRUE FOR UPDATE",
    )
    .bind(&slug)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?;
    let Some(id) = id else {
        return Err(not_found("Add-on that reads fleets"));
    };
    let pages = input.pages.unwrap_or_default();
    let known: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM org_units WHERE id = ANY($1)")
        .bind(&pages)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
    let mut unique = pages.clone();
    unique.sort();
    unique.dedup();
    if known != unique.len() as i64 {
        return Err(bad(
            "One of those pages doesn't exist any more; reload and choose again",
        ));
    }
    sqlx::query("DELETE FROM addon_fleet_pages WHERE addon_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    sqlx::query("INSERT INTO addon_fleet_pages (addon_id, unit_id) SELECT $1, UNNEST($2::UUID[])")
        .bind(id)
        .bind(&unique)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    sqlx::query("UPDATE addons SET fleet_pages_limited = $2, updated_at = NOW() WHERE id = $1")
        .bind(id)
        .bind(!widening)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    audit(
        &mut tx,
        account.account_id,
        ip,
        "addon.fleet_pages_set",
        "addon",
        id,
        json!({ "slug": slug, "every_page": widening, "pages": unique }),
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn cursors_round_trip_and_refuse_junk() {
        let t = DateTime::from_timestamp_micros(1_765_000_000_123_456).unwrap();
        let id = Uuid::from_u128(42);
        assert_eq!(parse_cursor(&cursor_of(t, id)), Some((t, id)));
        for junk in [
            "",
            "_",
            "12",
            "x_00000000-0000-0000-0000-00000000002a",
            "12_nope",
        ] {
            assert_eq!(parse_cursor(junk), None, "{junk}");
        }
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
                panic!("DATABASE_URL is unset and CI=true: add-on fleet tests must run, not skip");
            }
            Err(_) => {
                eprintln!("DATABASE_URL not set; skipping");
                None
            }
        }
    }

    async fn addon(db: &PgPool, reads: &str) -> Uuid {
        let slug = format!("t{}", rand::random::<u32>());
        sqlx::query_scalar(
            "INSERT INTO addons (slug, name, version, status, manifest, approved)
             VALUES ($1, 'Test', '1.0.0', 'enabled', $2, '[]') RETURNING id",
        )
        .bind(&slug)
        .bind(json!({ "slug": slug, "sovrel": serde_json::from_str::<serde_json::Value>(reads).unwrap() }))
        .fetch_one(db)
        .await
        .unwrap()
    }

    fn who(addon: Uuid, fleets: bool) -> Who {
        Who {
            addon_id: addon,
            slug: "test".into(),
            name: "Test".into(),
            reads: super::super::package::Reads {
                fleets,
                ..Default::default()
            },
            caller: None,
        }
    }

    /// The top page, made if there is none yet. Tests run at the same time, so another one may
    /// be making it too.
    pub(crate) async fn root(db: &PgPool) -> Uuid {
        sqlx::query(
            "INSERT INTO org_units (kind, name, slug)
             SELECT 'coalition', 'Test', 'coalition'
             WHERE NOT EXISTS (SELECT 1 FROM org_units WHERE parent_id IS NULL)
             ON CONFLICT DO NOTHING",
        )
        .execute(db)
        .await
        .unwrap();
        sqlx::query_scalar("SELECT id FROM org_units WHERE parent_id IS NULL")
            .fetch_one(db)
            .await
            .unwrap()
    }

    async fn unit(db: &PgPool, kind: &str, parent: Uuid) -> Uuid {
        let eve = 90_000_000 + i64::from(rand::random::<u32>() % 9_000_000);
        sqlx::query_scalar(
            "INSERT INTO org_units (kind, parent_id, eve_id, name, slug)
             VALUES ($1, $2, $3, 'Unit ' || $3, $1 || '-' || $3) RETURNING id",
        )
        .bind(kind)
        .bind(parent)
        .bind(eve)
        .fetch_one(db)
        .await
        .unwrap()
    }

    async fn fleet(db: &PgPool, unit: Uuid, ago_minutes: i64) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO fleets (unit_id, name, kind, started_at, ended_at)
             VALUES ($1, 'Test fleet', 'roam', NOW() - make_interval(mins => $2::INT),
                     NOW() - make_interval(mins => $2::INT) + INTERVAL '1 hour')
             RETURNING id",
        )
        .bind(unit)
        .bind(ago_minutes as i32)
        .fetch_one(db)
        .await
        .unwrap()
    }

    async fn narrow(db: &PgPool, addon: Uuid, pages: &[Uuid]) {
        sqlx::query("UPDATE addons SET fleet_pages_limited = TRUE WHERE id = $1")
            .bind(addon)
            .execute(db)
            .await
            .unwrap();
        sqlx::query("DELETE FROM addon_fleet_pages WHERE addon_id = $1")
            .bind(addon)
            .execute(db)
            .await
            .unwrap();
        for p in pages {
            sqlx::query("INSERT INTO addon_fleet_pages (addon_id, unit_id) VALUES ($1, $2)")
                .bind(addon)
                .bind(p)
                .execute(db)
                .await
                .unwrap();
        }
    }

    async fn ids(db: &PgPool, who: &Who) -> Vec<Uuid> {
        let mut out = Vec::new();
        let mut cursor = None;
        loop {
            let page = list(db, who, Utc::now().timestamp() - 86_400, cursor)
                .await
                .unwrap();
            out.extend(page.fleets.iter().map(|f| f.id.parse::<Uuid>().unwrap()));
            match page.next {
                Some(n) => cursor = Some(n),
                None => return out,
            }
        }
    }

    #[tokio::test]
    async fn fleets_follow_the_approval_and_the_chosen_pages() {
        let Some(db) = db().await else {
            return;
        };
        let root = root(&db).await;
        let ally_a = unit(&db, "alliance", root).await;
        let corp_a = unit(&db, "corporation", ally_a).await;
        let ally_b = unit(&db, "alliance", root).await;
        let corp_b = unit(&db, "corporation", ally_b).await;
        let in_a = fleet(&db, corp_a, 30).await;
        let in_b = fleet(&db, corp_b, 20).await;

        let id = addon(&db, r#"{"fleets": true}"#).await;
        // Not asked for: refused, whatever the database holds.
        assert!(list(&db, &who(id, false), 0, None).await.is_err());
        assert!(paps(&db, &who(id, false), &in_a.to_string()).await.is_err());

        // Every page.
        let w = who(id, true);
        let all = ids(&db, &w).await;
        assert!(all.contains(&in_a) && all.contains(&in_b));

        // Narrowed to alliance A: its corporation's fleet only, and B's PAPs are refused.
        narrow(&db, id, &[ally_a]).await;
        let a = ids(&db, &w).await;
        assert!(a.contains(&in_a) && !a.contains(&in_b));
        assert!(paps(&db, &w, &in_b.to_string()).await.is_err());
        assert!(paps(&db, &w, &in_a.to_string()).await.is_ok());

        // Narrowed, then the page is deleted: nothing, never everything.
        sqlx::query("DELETE FROM org_units WHERE id = $1")
            .bind(ally_a)
            .execute(&db)
            .await
            .unwrap();
        let none = ids(&db, &w).await;
        assert!(!none.contains(&in_b), "a narrowed add-on must not widen");
        assert!(none.is_empty());

        // Junk ids and cursors are refused, not guessed at.
        assert!(paps(&db, &w, "not-a-uuid").await.is_err());
        assert!(list(&db, &w, 0, Some("junk".into())).await.is_err());

        let week = usage::weeks(&db).await.unwrap().remove(&id).unwrap();
        assert!(week.fleet_reads >= 3);
    }

    #[tokio::test]
    async fn fleets_page_through_and_paps_name_the_account() {
        let Some(db) = db().await else {
            return;
        };
        let root = root(&db).await;
        let ally = unit(&db, "alliance", root).await;
        let corp = unit(&db, "corporation", ally).await;
        let id = addon(&db, r#"{"fleets": true}"#).await;
        narrow(&db, id, &[corp]).await;
        // One more than a page.
        let made: Vec<Uuid> = sqlx::query_scalar(
            "INSERT INTO fleets (unit_id, name, kind, started_at)
             SELECT $1, 'Fleet ' || n, 'cta', NOW() - make_interval(secs => n)
             FROM generate_series(1, $2::INT) n RETURNING id",
        )
        .bind(corp)
        .bind((PAGE_SIZE + 1) as i32)
        .fetch_all(&db)
        .await
        .unwrap();
        let w = who(id, true);
        let first = list(&db, &w, 0, None).await.unwrap();
        assert_eq!(first.fleets.len() as i64, PAGE_SIZE);
        let second = list(&db, &w, 0, first.next.clone()).await.unwrap();
        assert_eq!(second.fleets.len(), 1);
        assert!(second.next.is_none());
        let mut seen: Vec<Uuid> = first
            .fleets
            .iter()
            .chain(&second.fleets)
            .map(|f| f.id.parse().unwrap())
            .collect();
        seen.sort();
        let mut want = made.clone();
        want.sort();
        assert_eq!(seen, want);
        // Oldest first.
        assert!(first.fleets[0].started_at <= first.fleets[1].started_at);

        let account: Uuid = sqlx::query_scalar("INSERT INTO accounts DEFAULT VALUES RETURNING id")
            .fetch_one(&db)
            .await
            .unwrap();
        let registered = 2_100_000_000 + i64::from(rand::random::<u32>() % 10_000_000);
        sqlx::query(
            "INSERT INTO characters
                 (character_id, account_id, character_name, owner_hash, is_main, corporation_id)
             VALUES ($1, $2, 'Pilot', 'addon-fleet-test', TRUE, 98000001)",
        )
        .bind(registered)
        .bind(account)
        .execute(&db)
        .await
        .unwrap();
        let unregistered = registered + 1;
        for (c, source) in [(registered, "esi"), (unregistered, "link")] {
            sqlx::query(
                "INSERT INTO fleet_paps (fleet_id, character_id, source) VALUES ($1, $2, $3)",
            )
            .bind(made[0])
            .bind(c)
            .bind(source)
            .execute(&db)
            .await
            .unwrap();
        }
        let got = paps(&db, &w, &made[0].to_string()).await.unwrap();
        let find = |c: i64| got.iter().find(|p| p.character_id == c).unwrap();
        assert_eq!(find(registered).account_id, Some(account.to_string()));
        assert_eq!(find(registered).source, "esi");
        assert_eq!(find(unregistered).account_id, None);
    }

    #[tokio::test]
    async fn page_roles_say_why_someone_leads() {
        let Some(db) = db().await else {
            return;
        };
        let root = root(&db).await;
        let ally = unit(&db, "alliance", root).await;
        let corp = unit(&db, "corporation", ally).await;
        let corp_eve: i64 = sqlx::query_scalar("SELECT eve_id FROM org_units WHERE id = $1")
            .bind(corp)
            .fetch_one(&db)
            .await
            .unwrap();
        let ally_eve: i64 = sqlx::query_scalar("SELECT eve_id FROM org_units WHERE id = $1")
            .bind(ally)
            .fetch_one(&db)
            .await
            .unwrap();
        let account = || async {
            sqlx::query_scalar::<_, Uuid>("INSERT INTO accounts DEFAULT VALUES RETURNING id")
                .fetch_one(&db)
                .await
                .unwrap()
        };
        let character = |account: Uuid| {
            let db = db.clone();
            async move {
                let id = 2_100_000_000 + i64::from(rand::random::<u32>() % 10_000_000);
                sqlx::query(
                    "INSERT INTO characters
                         (character_id, account_id, character_name, owner_hash, is_main,
                          corporation_id)
                     VALUES ($1, $2, 'Pilot', 'addon-roles-test-' || $1, TRUE, $3)",
                )
                .bind(id)
                .bind(account)
                .bind(corp_eve)
                .execute(&db)
                .await
                .unwrap();
                id
            }
        };
        // The corp's CEO, a Director, and a member of the alliance's leadership group.
        let (ceo_acc, dir_acc, group_acc) = (account().await, account().await, account().await);
        let ceo = character(ceo_acc).await;
        let director = character(dir_acc).await;
        sqlx::query(
            "INSERT INTO eve_corporation_info (corporation_id, name, ceo_id) VALUES ($1, 'C', $2)
             ON CONFLICT (corporation_id) DO UPDATE SET ceo_id = EXCLUDED.ceo_id",
        )
        .bind(corp_eve)
        .bind(ceo)
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO eve_alliance_info (alliance_id, name, executor_corporation_id)
             VALUES ($1, 'A', $2)
             ON CONFLICT (alliance_id) DO UPDATE
             SET executor_corporation_id = EXCLUDED.executor_corporation_id",
        )
        .bind(ally_eve)
        .bind(corp_eve)
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO character_corp_roles (character_id, corporation_id, roles)
             VALUES ($1, $2, '{Director}')",
        )
        .bind(director)
        .bind(corp_eve)
        .execute(&db)
        .await
        .unwrap();
        let group: Uuid = sqlx::query_scalar(
            "INSERT INTO groups (slug, name) VALUES ('lead-' || gen_random_uuid(), 'Leads')
             RETURNING id",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO group_memberships (group_id, account_id) VALUES ($1, $2)")
            .bind(group)
            .bind(group_acc)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("UPDATE org_units SET leader_group_id = $1 WHERE id = $2")
            .bind(group)
            .bind(ally)
            .execute(&db)
            .await
            .unwrap();

        let leads = |a: Uuid, superadmin: bool| {
            let db = db.clone();
            async move {
                crate::addons::org::direct_leads(&db, a, superadmin)
                    .await
                    .unwrap()
                    .into_iter()
                    .filter(|(u, _)| [root, ally, corp].contains(u))
                    .collect::<Vec<_>>()
            }
        };
        let mut want = vec![
            (corp, "ceo".to_string()),
            (ally, "executor-ceo".to_string()),
        ];
        want.sort();
        assert_eq!(leads(ceo_acc, false).await, want);
        let mut want = vec![
            (corp, "director".to_string()),
            (ally, "executor-director".to_string()),
        ];
        want.sort();
        assert_eq!(leads(dir_acc, false).await, want);
        assert_eq!(leads(group_acc, false).await, [(ally, "group".to_string())]);
        let plain = account().await;
        assert!(leads(plain, false).await.is_empty());
        assert_eq!(leads(plain, true).await, [(root, "superadmin".to_string())]);
    }

    #[tokio::test]
    async fn conditional_batches_and_append_only_keys() {
        use super::super::runtime::{Check, Op, apply};
        let Some(db) = db().await else {
            return;
        };
        let id = addon(&db, "{}").await;
        let quota = 1024 * 1024;
        let ao = vec!["ledger/".to_string()];
        let set = |k: &str, v: &[u8]| Op::Set((k.to_string(), v.to_vec()));

        // A ledger entry is added once; the same value again is fine, another is refused.
        assert!(
            apply(&db, id, quota, &ao, vec![], vec![set("ledger/1", b"+5")])
                .await
                .unwrap()
        );
        assert!(
            apply(&db, id, quota, &ao, vec![], vec![set("ledger/1", b"+5")])
                .await
                .unwrap()
        );
        let err = apply(&db, id, quota, &ao, vec![], vec![set("ledger/1", b"+500")])
            .await
            .unwrap_err();
        assert!(err.contains("append-only"), "{err}");
        // And the refused batch wrote nothing, not even its other keys.
        let refused = apply(
            &db,
            id,
            quota,
            &ao,
            vec![],
            vec![set("bal/a", b"9"), set("ledger/1", b"+9")],
        )
        .await;
        assert!(refused.is_err());
        let bal: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT value FROM addon_kv WHERE addon_id = $1 AND key = 'bal/a'")
                .bind(id)
                .fetch_optional(&db)
                .await
                .unwrap();
        assert_eq!(bal, None);
        // Ordinary keys still change.
        assert!(
            apply(&db, id, quota, &ao, vec![], vec![set("bal/a", b"5")])
                .await
                .unwrap()
        );
        assert!(
            apply(&db, id, quota, &ao, vec![], vec![set("bal/a", b"6")])
                .await
                .unwrap()
        );

        // Spending: only one of two calls that read the same balance gets through.
        let spend = |new: &[u8], entry: &str| {
            (
                vec![Check::Equals(("bal/a".into(), b"6".to_vec()))],
                vec![set("bal/a", new), set(entry, b"-1")],
            )
        };
        let (c1, o1) = spend(b"5", "ledger/2");
        let (c2, o2) = spend(b"5", "ledger/3");
        assert!(apply(&db, id, quota, &ao, c1, o1).await.unwrap());
        assert!(!apply(&db, id, quota, &ao, c2, o2).await.unwrap());
        let third: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT value FROM addon_kv WHERE addon_id = $1 AND key = 'ledger/3'",
        )
        .bind(id)
        .fetch_optional(&db)
        .await
        .unwrap();
        assert_eq!(third, None, "a failed check writes nothing");

        // `absent` passes once.
        let once = || {
            (
                vec![Check::Absent("earn/f1".into())],
                vec![set("earn/f1", b"1")],
            )
        };
        let (c, o) = once();
        assert!(apply(&db, id, quota, &ao, c, o).await.unwrap());
        let (c, o) = once();
        assert!(!apply(&db, id, quota, &ao, c, o).await.unwrap());
    }
}
