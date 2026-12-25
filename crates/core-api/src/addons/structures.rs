// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Structures for add-ons (`sovrel:addon/structures`, WIT 0.1.4).
//!
//! - **Asked for and approved.** Only an add-on whose manifest says `[sovrel] structures = true`,
//!   which the admin approved at install, reads anything here. Read-only.
//! - **Least data.** Name, type, system, fuel, state and its timer, and when it unanchors. No
//!   reinforcement hour, services, notifications, who connected the corporation, or whose
//!   character reads it.
//! - **No holding corporations.** Sovrel shows their structures only to their own corporation's
//!   leaders and superadmins, not to the alliance, so an add-on doesn't get them at all.
//! - **The page comes with it,** so an add-on can show structures only to that page's leaders,
//!   as Sovrel does (`org.page-roles` for the caller).
//! - **Counted.** Rows read are counted per day ([`super::usage`]).
//! - **Structures off.** While the Structures module is switched off every call is refused.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use super::org::Who;
use super::runtime::Structure;
use super::usage;

/// Structures returned at most.
const MAX: i64 = 5000;

fn unavailable(_: sqlx::Error) -> String {
    "Sovrel's data isn't available right now".into()
}

#[derive(sqlx::FromRow)]
struct Row {
    structure_id: i64,
    page_id: Uuid,
    name: Option<String>,
    type_id: i32,
    type_name: Option<String>,
    system_id: i32,
    system_name: Option<String>,
    state: String,
    fuel_expires: Option<DateTime<Utc>>,
    state_timer_end: Option<DateTime<Utc>>,
    unanchors_at: Option<DateTime<Utc>>,
    updated_at: DateTime<Utc>,
}

pub async fn list(db: &PgPool, who: &Who) -> Result<Vec<Structure>, String> {
    if !who.reads.structures {
        return Err(
            "This add-on didn't ask to read structures ([sovrel] structures = true)".into(),
        );
    }
    let off = crate::modules::off(db).await.map_err(unavailable)?;
    if off.contains(&"structures") {
        return Err("Structures is switched off on Admin → Organisation".into());
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT st.structure_id, u.id AS page_id, st.name, st.type_id, t.name AS type_name,
                st.system_id, sy.name AS system_name, st.state, st.fuel_expires,
                st.state_timer_end, st.unanchors_at, st.updated_at
         FROM corp_structures st
         JOIN org_units u ON u.kind = 'corporation' AND u.eve_id = st.corporation_id
                         AND NOT u.is_holding
         LEFT JOIN sde_types t ON t.type_id = st.type_id
         LEFT JOIN sde_solar_systems sy ON sy.solar_system_id = st.system_id
         ORDER BY st.fuel_expires NULLS LAST, st.structure_id LIMIT $1",
    )
    .bind(MAX)
    .fetch_all(db)
    .await
    .map_err(unavailable)?;
    usage::count(db, who.addon_id, usage::STRUCTURE_ROWS, rows.len() as i64).await;
    Ok(rows
        .into_iter()
        .map(|r| Structure {
            id: r.structure_id,
            page_id: r.page_id.to_string(),
            name: r.name,
            type_id: r.type_id,
            type_name: r.type_name,
            system_id: r.system_id,
            system_name: r.system_name,
            state: r.state,
            fuel_expires: r.fuel_expires.map(|t| t.timestamp()),
            state_ends: r.state_timer_end.map(|t| t.timestamp()),
            unanchors_at: r.unanchors_at.map(|t| t.timestamp()),
            read_at: r.updated_at.timestamp(),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
                panic!("DATABASE_URL is unset and CI=true: these tests must run, not skip");
            }
            Err(_) => {
                eprintln!("DATABASE_URL not set; skipping");
                None
            }
        }
    }

    fn who(addon: Uuid, structures: bool) -> Who {
        Who {
            addon_id: addon,
            slug: "test".into(),
            name: "Test".into(),
            reads: super::super::package::Reads {
                structures,
                ..Default::default()
            },
            caller: None,
        }
    }

    async fn corp(db: &PgPool, parent: Uuid, holding: bool) -> (Uuid, i64) {
        let eve = 90_000_000 + i64::from(rand::random::<u32>() % 9_000_000);
        let id = sqlx::query_scalar(
            "INSERT INTO org_units (kind, parent_id, eve_id, name, slug, is_holding)
             VALUES ('corporation', $1, $2, 'Unit ' || $2, 'corporation-' || $2, $3)
             RETURNING id",
        )
        .bind(parent)
        .bind(eve)
        .bind(holding)
        .fetch_one(db)
        .await
        .unwrap();
        // The character Sovrel reads the corporation's structures with.
        let account: Uuid = sqlx::query_scalar("INSERT INTO accounts DEFAULT VALUES RETURNING id")
            .fetch_one(db)
            .await
            .unwrap();
        let character = 2_110_000_000 + i64::from(rand::random::<u32>() % 10_000_000);
        sqlx::query(
            "INSERT INTO characters
                 (character_id, account_id, character_name, owner_hash, is_main, corporation_id)
             VALUES ($1, $2, 'Pilot', 'addon-structure-test', TRUE, $3)",
        )
        .bind(character)
        .bind(account)
        .bind(eve)
        .execute(db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO structure_sources (corporation_id, character_id) VALUES ($1, $2)")
            .bind(eve)
            .bind(character)
            .execute(db)
            .await
            .unwrap();
        (id, eve)
    }

    async fn structure(db: &PgPool, corp: i64, fuel_hours: Option<i32>) -> i64 {
        let id = 1_040_000_000_000 + i64::from(rand::random::<u32>());
        sqlx::query(
            "INSERT INTO corp_structures
                 (structure_id, corporation_id, type_id, name, system_id, state, fuel_expires,
                  reinforce_hour)
             VALUES ($1, $2, 35832, 'Test structure', 30000142, 'shield_vulnerable',
                     NOW() + make_interval(hours => $3), 20)",
        )
        .bind(id)
        .bind(corp)
        .bind(fuel_hours)
        .execute(db)
        .await
        .unwrap();
        id
    }

    #[tokio::test]
    async fn only_an_approved_addon_reads_and_holdings_are_left_out() {
        let Some(db) = db().await else {
            return;
        };
        let root: Uuid =
            match sqlx::query_scalar("SELECT id FROM org_units WHERE parent_id IS NULL")
                .fetch_optional(&db)
                .await
                .unwrap()
            {
                Some(id) => id,
                None => sqlx::query_scalar(
                    "INSERT INTO org_units (kind, name, slug)
                 VALUES ('coalition', 'Test', 'coalition') RETURNING id",
                )
                .fetch_one(&db)
                .await
                .unwrap(),
            };
        let slug = format!("t{}", rand::random::<u32>());
        let addon: Uuid = sqlx::query_scalar(
            "INSERT INTO addons (slug, name, version, status, manifest, approved)
             VALUES ($1, 'Test', '1.0.0', 'enabled', $2, '[]') RETURNING id",
        )
        .bind(&slug)
        .bind(json!({ "slug": slug, "sovrel": { "structures": true } }))
        .fetch_one(&db)
        .await
        .unwrap();
        let (page, eve) = corp(&db, root, false).await;
        let (_, hidden) = corp(&db, root, true).await;
        let later = structure(&db, eve, Some(200)).await;
        let soon = structure(&db, eve, Some(10)).await;
        let unfuelled = structure(&db, eve, None).await;
        let holding = structure(&db, hidden, Some(5)).await;

        let refused = list(&db, &who(addon, false)).await.unwrap_err();
        assert!(refused.contains("structures = true"), "{refused}");

        let got = list(&db, &who(addon, true)).await.unwrap();
        let mine: Vec<&Structure> = got
            .iter()
            .filter(|s| s.page_id == page.to_string())
            .collect();
        // The one that runs dry first is at the top; one without fuel is last.
        assert_eq!(
            mine.iter().map(|s| s.id).collect::<Vec<_>>(),
            [soon, later, unfuelled]
        );
        assert!(mine[0].fuel_expires.is_some() && mine[2].fuel_expires.is_none());
        assert_eq!(mine[0].state, "shield_vulnerable");
        assert!(
            got.iter().all(|s| s.id != holding),
            "a holding corporation leaked"
        );

        let week = usage::weeks(&db).await.unwrap().remove(&addon).unwrap();
        assert!(week.structure_rows >= 3);
    }
}
