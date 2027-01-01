// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `core-api superadmin grant|revoke <main character name>`.
//!
//! Replaces the install-time SQL that set `accounts.is_superadmin`. Run on the server
//! (`docker compose exec sovrel core-api superadmin grant "Main Name"`): shell access to the
//! install is the proof. The name is a query parameter, so an apostrophe in an EVE name cannot
//! break the statement. Writes `account.superadmin_granted` or `account.superadmin_removed` to
//! the audit log with no actor and `"via": "cli"`. Needs only `DATABASE_URL`.

use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

pub const USAGE: &str = "\
usage: core-api superadmin <grant|revoke> <main character name>

The name is the character's main, exactly as in EVE. Sign in with that character first.
Example: core-api superadmin grant \"Your Main Name\"";

pub async fn run(args: &[String]) -> i32 {
    dotenvy::dotenv().ok();
    let Some(command) = args.first().map(String::as_str) else {
        eprintln!("{USAGE}");
        return 2;
    };
    let grant = match command {
        "grant" => true,
        "revoke" => false,
        _ => {
            eprintln!("{USAGE}");
            return 2;
        }
    };
    let name = args[1..].join(" ");
    if name.trim().is_empty() {
        eprintln!("{USAGE}");
        return 2;
    }
    let url = match crate::secrets::var("DATABASE_URL") {
        Ok(Some(url)) => url,
        Ok(None) => {
            eprintln!("DATABASE_URL is not set");
            return 2;
        }
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let db = match PgPool::connect(&url).await {
        Ok(db) => db,
        Err(e) => {
            eprintln!("can't reach the database: {e}");
            return 1;
        }
    };
    match set_by_main_name(&db, name.trim(), grant).await {
        Ok(msg) => {
            println!("{msg}");
            0
        }
        Err(msg) => {
            eprintln!("{msg}");
            1
        }
    }
}

/// Sets `is_superadmin` on the account whose main character is `main_name`.
/// `grant` true promotes; false removes it. Already in that state is success and writes no audit row.
pub async fn set_by_main_name(db: &PgPool, main_name: &str, grant: bool) -> Result<String, String> {
    let fail = |e: sqlx::Error| format!("database error: {e}");
    let mut tx = db.begin().await.map_err(fail)?;
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT account_id FROM characters WHERE character_name = $1 AND is_main",
    )
    .bind(main_name)
    .fetch_all(&mut *tx)
    .await
    .map_err(fail)?;
    let account = match ids.as_slice() {
        [id] => *id,
        [] => {
            return Err(format!(
                "No account has the main character {main_name:?} (the exact name, as in EVE). \
                 Sign in with that character first."
            ));
        }
        _ => {
            return Err(format!(
                "More than one account has the main character {main_name:?}. Nothing changed."
            ));
        }
    };
    let current: Option<bool> =
        sqlx::query_scalar("SELECT is_superadmin FROM accounts WHERE id = $1 FOR UPDATE")
            .bind(account)
            .fetch_optional(&mut *tx)
            .await
            .map_err(fail)?;
    let Some(current) = current else {
        return Err(format!(
            "The character {main_name:?} points at an account that is not there. Nothing changed."
        ));
    };
    if current == grant {
        let msg = if grant {
            format!("{main_name:?} is already a superadmin. Nothing changed.")
        } else {
            format!("{main_name:?} is not a superadmin. Nothing changed.")
        };
        return Ok(msg);
    }
    sqlx::query("UPDATE accounts SET is_superadmin = $2, updated_at = NOW() WHERE id = $1")
        .bind(account)
        .bind(grant)
        .execute(&mut *tx)
        .await
        .map_err(fail)?;
    let action = if grant {
        "account.superadmin_granted"
    } else {
        "account.superadmin_removed"
    };
    sqlx::query(
        "INSERT INTO audit_logs (actor_account_id, action, target_type, target_id, metadata)
         VALUES (NULL, $1, 'account', $2, $3)",
    )
    .bind(action)
    .bind(account.to_string())
    .bind(json!({ "via": "cli" }))
    .execute(&mut *tx)
    .await
    .map_err(fail)?;
    tx.commit().await.map_err(fail)?;
    if grant {
        Ok(format!(
            "Granted superadmin to {main_name:?}. Refresh the page and the Admin section appears."
        ))
    } else {
        Ok(format!("Removed superadmin from {main_name:?}."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn db() -> Option<PgPool> {
        let url = std::env::var("DATABASE_URL").ok()?;
        let pool = PgPool::connect(&url).await.expect("connect DATABASE_URL");
        sqlx::migrate!("../../migrations")
            .run(&pool)
            .await
            .expect("apply migrations");
        Some(pool)
    }

    async fn insert_main(db: &PgPool, name: &str, character_id: i64) -> Uuid {
        let account: Uuid =
            sqlx::query_scalar("INSERT INTO accounts (is_superadmin) VALUES (FALSE) RETURNING id")
                .fetch_one(db)
                .await
                .unwrap();
        sqlx::query(
            "INSERT INTO characters (character_id, account_id, character_name, owner_hash, is_main, corporation_id)
             VALUES ($1, $2, $3, $4, TRUE, 98000001)",
        )
        .bind(character_id)
        .bind(account)
        .bind(name)
        .bind(format!("owner-{character_id}"))
        .execute(db)
        .await
        .unwrap();
        account
    }

    async fn cleanup(db: &PgPool, account: Uuid) {
        let id = account.to_string();
        let _ = sqlx::query("DELETE FROM audit_logs WHERE target_id = $1")
            .bind(&id)
            .execute(db)
            .await;
        let _ = sqlx::query("DELETE FROM accounts WHERE id = $1")
            .bind(account)
            .execute(db)
            .await;
    }

    #[tokio::test]
    async fn usage_does_not_touch_the_database() {
        assert_eq!(run(&[]).await, 2);
        assert_eq!(run(&["grant".into()]).await, 2);
        assert_eq!(run(&["nope".into(), "Ada".into()]).await, 2);
    }

    #[tokio::test]
    async fn grant_and_revoke_use_parameters_and_audit() {
        let Some(db) = db().await else {
            eprintln!("DATABASE_URL not set; skipping");
            return;
        };
        // The setup link's test needs a moment without any superadmin.
        let _lock = crate::exclusive_db_test(&std::env::var("DATABASE_URL").unwrap()).await;
        let character_id = 3_000_000_000_000 + (rand::random::<u32>() as i64);
        // An apostrophe must be data, not a broken SQL literal.
        let name = format!("O'Brien {character_id}");
        let account = insert_main(&db, &name, character_id).await;

        let granted = set_by_main_name(&db, &name, true).await.unwrap();
        assert!(granted.contains("Granted superadmin"), "{granted}");
        let flag: bool = sqlx::query_scalar("SELECT is_superadmin FROM accounts WHERE id = $1")
            .bind(account)
            .fetch_one(&db)
            .await
            .unwrap();
        assert!(flag);
        let audits: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_logs
             WHERE action = 'account.superadmin_granted' AND target_id = $1
               AND actor_account_id IS NULL AND metadata->>'via' = 'cli'",
        )
        .bind(account.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(audits, 1);

        let again = set_by_main_name(&db, &name, true).await.unwrap();
        assert!(again.contains("already a superadmin"), "{again}");
        let audits_after: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_logs
             WHERE action = 'account.superadmin_granted' AND target_id = $1",
        )
        .bind(account.to_string())
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(audits_after, 1, "a second grant writes no audit row");

        // An alt with the same name is not the main, so it is not a second match.
        let alt_id = character_id + 1;
        let alt_account: Uuid =
            sqlx::query_scalar("INSERT INTO accounts (is_superadmin) VALUES (FALSE) RETURNING id")
                .fetch_one(&db)
                .await
                .unwrap();
        sqlx::query(
            "INSERT INTO characters (character_id, account_id, character_name, owner_hash, is_main, corporation_id)
             VALUES ($1, $2, $3, $4, FALSE, 98000001)",
        )
        .bind(alt_id)
        .bind(alt_account)
        .bind(&name)
        .bind(format!("owner-{alt_id}"))
        .execute(&db)
        .await
        .unwrap();
        assert!(
            set_by_main_name(&db, &name, true)
                .await
                .unwrap()
                .contains("already")
        );

        let removed = set_by_main_name(&db, &name, false).await.unwrap();
        assert!(removed.contains("Removed superadmin"), "{removed}");
        let flag: bool = sqlx::query_scalar("SELECT is_superadmin FROM accounts WHERE id = $1")
            .bind(account)
            .fetch_one(&db)
            .await
            .unwrap();
        assert!(!flag);

        let missing = set_by_main_name(&db, "No Such Pilot", true).await;
        assert!(missing.is_err(), "{missing:?}");

        cleanup(&db, account).await;
        cleanup(&db, alt_account).await;
    }
}
