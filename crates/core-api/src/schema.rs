// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The database schema: migrations as a step of their own, and the check the app makes at
//! start.
//!
//! `core-api migrate` applies the migrations as the schema owner (`DATABASE_MIGRATE_URL`) and
//! exits. Compose runs it as the `migrate` service before `sovrel` starts, and the installer and
//! the bare-metal `update` run it as a step, so the running app never holds the owner's
//! password. At start the app compares `_sqlx_migrations` with the migrations it was built with
//! and refuses a schema that is behind, ahead, half-applied or edited, with a message that says
//! what to do. Starting an old release on a newer schema is refused on purpose: rolling back
//! after an update that migrated means restoring the backup taken before it.

use sqlx::PgPool;
use sqlx::migrate::Migrator;

pub static MIGRATOR: Migrator = sqlx::migrate!("../../migrations");

/// One row of `_sqlx_migrations`.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Applied {
    pub version: i64,
    pub success: bool,
    pub checksum: Vec<u8>,
}

/// Why the app can't run on this database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// No `_sqlx_migrations`: a new database, never migrated.
    Empty,
    /// A migration failed part-way.
    Failed(i64),
    /// Migrations this release doesn't know: a newer release migrated the database.
    Newer { newest: i64 },
    /// A migration applied with different contents than this release's copy.
    Edited(i64),
    /// Migrations this release needs that haven't run.
    Older { at: i64, missing: usize },
}

const RUN_MIGRATE: &str = "Run the migrations as the schema owner: with Docker Compose, \
    `docker compose up -d` does it through the migrate service (or `docker compose run --rm \
    migrate`); otherwise `core-api migrate` with DATABASE_MIGRATE_URL set.";

impl Problem {
    pub fn message(&self) -> String {
        let release = env!("CARGO_PKG_VERSION");
        match self {
            Problem::Empty => format!("The database has no Sovrel tables yet. {RUN_MIGRATE}"),
            Problem::Failed(v) => format!(
                "Migration {v} failed part-way, so the database is in between two versions. \
                 Restore the backup taken before it, or fix the cause and run the migrations again."
            ),
            Problem::Newer { newest } => format!(
                "The database was updated by a newer Sovrel (it has migration {newest}, which \
                 v{release} doesn't know). Start that release again, or restore the backup taken \
                 before the update; the installer's rollback does this."
            ),
            Problem::Edited(v) => format!(
                "Migration {v} in the database differs from v{release}'s copy. A released \
                 migration must never change; this database or this build is not what it seems."
            ),
            Problem::Older { at, missing } => format!(
                "The database is at migration {at}, and v{release} needs {missing} more. \
                 {RUN_MIGRATE}"
            ),
        }
    }
}

/// The migrations this build carries: version and checksum, up migrations only.
fn known() -> Vec<(i64, &'static [u8])> {
    MIGRATOR
        .iter()
        .filter(|m| !m.migration_type.is_down_migration())
        .map(|m| (m.version, &*m.checksum))
        .collect()
}

/// Compares what the database has applied with what this build knows. `None` for an empty
/// database (no migrations table).
pub fn compare(known: &[(i64, &[u8])], applied: Option<&[Applied]>) -> Result<i64, Problem> {
    let Some(applied) = applied else {
        return Err(Problem::Empty);
    };
    if let Some(a) = applied.iter().find(|a| !a.success) {
        return Err(Problem::Failed(a.version));
    }
    if let Some(newest) = applied
        .iter()
        .filter(|a| !known.iter().any(|(v, _)| *v == a.version))
        .map(|a| a.version)
        .max()
    {
        return Err(Problem::Newer { newest });
    }
    for a in applied {
        if let Some((_, sum)) = known.iter().find(|(v, _)| *v == a.version)
            && *sum != a.checksum.as_slice()
        {
            return Err(Problem::Edited(a.version));
        }
    }
    let at = applied.iter().map(|a| a.version).max().unwrap_or(0);
    let missing = known
        .iter()
        .filter(|(v, _)| !applied.iter().any(|a| a.version == *v))
        .count();
    if missing > 0 {
        return Err(Problem::Older { at, missing });
    }
    Ok(at)
}

/// What the database has applied, or `None` when it has no migrations table.
async fn applied(db: &PgPool) -> Result<Option<Vec<Applied>>, sqlx::Error> {
    let exists: bool = sqlx::query_scalar("SELECT to_regclass('_sqlx_migrations') IS NOT NULL")
        .fetch_one(db)
        .await?;
    if !exists {
        return Ok(None);
    }
    sqlx::query_as("SELECT version, success, checksum FROM _sqlx_migrations ORDER BY version")
        .fetch_all(db)
        .await
        .map(Some)
}

/// The start-up check. `Ok` carries the newest migration applied.
pub async fn check(db: &PgPool) -> Result<i64, String> {
    let rows = applied(db)
        .await
        .map_err(|e| format!("can't read the migrations table: {e}"))?;
    compare(&known(), rows.as_deref()).map_err(|p| p.message())
}

/// Applies the migrations through `db`, which must be the schema owner. Refuses a database
/// this build can't move forward (newer, edited or failed) before touching it.
pub async fn migrate(db: &PgPool) -> Result<Migrated, String> {
    let rows = applied(db)
        .await
        .map_err(|e| format!("can't read the migrations table: {e}"))?;
    let before = rows.as_ref().map(|r| r.len()).unwrap_or(0);
    match compare(&known(), rows.as_deref()) {
        Ok(_) | Err(Problem::Empty) | Err(Problem::Older { .. }) => {}
        Err(p) => return Err(p.message()),
    }
    MIGRATOR
        .run(db)
        .await
        .map_err(|e| format!("the migrations failed: {e}"))?;
    let at = check(db).await?;
    let after = applied(db)
        .await
        .map_err(|e| format!("can't read the migrations table: {e}"))?
        .map(|r| r.len())
        .unwrap_or(0);
    Ok(Migrated {
        at,
        applied_now: after.saturating_sub(before),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Migrated {
    pub at: i64,
    pub applied_now: usize,
}

/// `core-api migrate`: exit code 0 when the schema is current.
pub async fn cli() -> i32 {
    dotenvy::dotenv().ok();
    let url = match crate::secrets::var("DATABASE_MIGRATE_URL") {
        Ok(Some(url)) if !url.trim().is_empty() => url,
        Ok(_) => match crate::secrets::var("DATABASE_URL") {
            Ok(Some(url)) if !url.trim().is_empty() => url,
            Ok(_) => {
                eprintln!(
                    "DATABASE_MIGRATE_URL is not set: the schema owner's connection (DATABASE_URL on a single-role database)"
                );
                return 2;
            }
            Err(e) => {
                eprintln!("{e}");
                return 2;
            }
        },
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let db = match sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
    {
        Ok(db) => db,
        Err(e) => {
            eprintln!("can't reach the database: {e}");
            return 1;
        }
    };
    let result = migrate(&db).await;
    db.close().await;
    match result {
        Ok(m) if m.applied_now == 0 => {
            println!("The database is up to date (migration {}).", m.at);
            0
        }
        Ok(m) => {
            println!(
                "Applied {} migration{}; the database is at migration {}.",
                m.applied_now,
                if m.applied_now == 1 { "" } else { "s" },
                m.at
            );
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(version: i64, sum: &[u8]) -> Applied {
        Applied {
            version,
            success: true,
            checksum: sum.to_vec(),
        }
    }

    const KNOWN: [(i64, &[u8]); 3] = [(1, b"a"), (2, b"b"), (3, b"c")];

    #[test]
    fn current() {
        let rows = [row(1, b"a"), row(2, b"b"), row(3, b"c")];
        assert_eq!(compare(&KNOWN, Some(&rows)), Ok(3));
    }

    #[test]
    fn empty_and_older() {
        assert_eq!(compare(&KNOWN, None), Err(Problem::Empty));
        let rows = [row(1, b"a")];
        assert_eq!(
            compare(&KNOWN, Some(&rows)),
            Err(Problem::Older { at: 1, missing: 2 })
        );
        // A table with no rows is a database that was never migrated past the start.
        assert_eq!(
            compare(&KNOWN, Some(&[])),
            Err(Problem::Older { at: 0, missing: 3 })
        );
    }

    #[test]
    fn newer_wins_over_older() {
        // The database has 4, which this build doesn't know, and lacks 3: a newer release
        // with a different set. Starting is refused as newer, not migrated forward.
        let rows = [row(1, b"a"), row(2, b"b"), row(4, b"d"), row(5, b"e")];
        assert_eq!(
            compare(&KNOWN, Some(&rows)),
            Err(Problem::Newer { newest: 5 })
        );
    }

    #[test]
    fn edited_and_failed() {
        let rows = [row(1, b"a"), row(2, b"X"), row(3, b"c")];
        assert_eq!(compare(&KNOWN, Some(&rows)), Err(Problem::Edited(2)));
        let mut failed = row(3, b"c");
        failed.success = false;
        let rows = [row(1, b"a"), row(2, b"b"), failed];
        assert_eq!(compare(&KNOWN, Some(&rows)), Err(Problem::Failed(3)));
    }

    #[test]
    fn messages_say_what_to_do() {
        assert!(Problem::Empty.message().contains("core-api migrate"));
        assert!(
            Problem::Older { at: 59, missing: 1 }
                .message()
                .contains("migrate")
        );
        assert!(
            Problem::Newer { newest: 61 }
                .message()
                .contains("restore the backup")
        );
    }

    #[test]
    fn this_build_knows_its_migrations() {
        let k = known();
        assert!(k.len() >= 60, "{} migrations", k.len());
        assert!(k.windows(2).all(|w| w[0].0 < w[1].0));
    }

    async fn db() -> Option<PgPool> {
        let url = std::env::var("DATABASE_URL").ok()?;
        Some(PgPool::connect(&url).await.expect("connect DATABASE_URL"))
    }

    /// Against the CI database: migrating is idempotent, the start check reads the real table,
    /// and a migration this build doesn't know reads as a newer database. The future row is
    /// added in memory only, since other tests share the database.
    #[tokio::test]
    async fn check_on_a_real_database() {
        let Some(pool) = db().await else {
            return;
        };
        let m = migrate(&pool).await.expect("migrate");
        assert_eq!(check(&pool).await, Ok(m.at));
        let again = migrate(&pool).await.expect("migrate again");
        assert_eq!(again.applied_now, 0);

        let mut rows = applied(&pool).await.unwrap().expect("migrations table");
        assert_eq!(compare(&known(), Some(&rows)), Ok(m.at));
        rows.push(row(m.at + 1_000_000, b"future"));
        let refused = compare(&known(), Some(&rows)).unwrap_err().message();
        assert!(refused.contains("newer Sovrel"), "{refused}");
    }
}
