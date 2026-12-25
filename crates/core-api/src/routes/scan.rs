// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Asks every route Sovrel serves what it does for someone who may do nothing.

use super::{MEMBER_SELF_ROUTES, OWNED_ROUTES, PAGE_MEMBER_ROUTES, PUBLIC_ROUTES};
use crate::{
    AppState,
    session::CurrentAccount,
    throttle::{AccountThrottle, OptionalIpThrottle},
};
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use sqlx::PgPool;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    path::Path,
    sync::Arc,
};
use tower::ServiceExt;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Route {
    /// `GET /api/v1/me`, as the lists in `routes.rs` write it.
    key: String,
    /// Where it is registered, for the failure message.
    at: String,
}

/// Routers that aren't under `/api/v1`: the file, the function and where it is mounted.
const MOUNTS: &[(&str, &str, &str)] = &[
    ("main.rs", "site_routes", ""),
    ("sso.rs", "router", "/sso"),
    ("discord.rs", "oauth_router", "/discord"),
    ("oidc/mod.rs", "public_router", ""),
    ("oidc/mod.rs", "read_router", ""),
    ("oidc/mod.rs", "limited_router", ""),
    ("oidc/manifest.rs", "ext_router", ""),
    ("addons/pages.rs", "ui_router", ""),
];

/// Not part of the app: `sovrel setup` serves these itself, on its own port, behind a token.
const OTHER_SERVERS: &[&str] = &["host/web.rs"];

/// The argument list starting at the `(` that opens `src`.
fn arguments(src: &str) -> &str {
    let mut depth = 0;
    let mut quoted = false;
    for (i, c) in src.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => {
                depth -= 1;
                if depth == 0 {
                    return &src[..=i];
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced call: {}", &src[..src.len().min(80)]);
}

fn word_before(src: &str, end: usize) -> &str {
    let start = src[..end]
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map_or(0, |i| i + 1);
    &src[start..end]
}

/// Every `.route(` in one source file, outside its tests.
fn routes_in(file: &str, src: &str) -> Vec<Route> {
    let src = src.replace("\r\n", "\n");
    let tests = ["mod ", "pub(crate) mod ", "pub mod "]
        .iter()
        .filter_map(|m| src.find(&format!("\n#[cfg(test)]\n{m}tests {{")))
        .min();
    let code = &src[..tests.unwrap_or(src.len())];
    let mut out = Vec::new();
    for (at, _) in code.match_indices(".route(") {
        if code[..at].rsplit('\n').next().unwrap().contains("//") {
            continue;
        }
        let function = code[..at]
            .rfind("fn ")
            .map(|i| code[i + 3..].split(['(', '<']).next().unwrap())
            .unwrap_or_default();
        let call = arguments(&code[at + ".route".len()..]);
        let path = call
            .split('"')
            .nth(1)
            .unwrap_or_else(|| panic!("{file}: a route's path must be written out: {call}"));
        let mount = MOUNTS
            .iter()
            .find(|(f, name, _)| *f == file && *name == function)
            .map_or("/api/v1", |m| m.2);
        let before = out.len();
        for (open, _) in call.match_indices('(') {
            let method = match word_before(call, open) {
                "get" => "GET",
                "post" => "POST",
                "put" => "PUT",
                "delete" => "DELETE",
                "patch" => "PATCH",
                "any" => "GET",
                _ => continue,
            };
            out.push(Route {
                key: format!("{method} {mount}{path}"),
                at: format!("{file} {function}()"),
            });
        }
        assert!(
            out.len() > before,
            "{file}: no method found for {path}; teach the scan how it is registered"
        );
    }
    out
}

fn all_routes() -> BTreeSet<Route> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeSet<Route>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
                continue;
            }
            let file = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let ours = file.ends_with(".rs")
                && !file.ends_with("tests.rs")
                && !file.starts_with("routes")
                && !OTHER_SERVERS.contains(&file.as_str());
            if ours {
                out.extend(routes_in(&file, &std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
    let mut out = BTreeSet::new();
    walk(root, root, &mut out);
    out
}

/// Someone else's things, for the `{id}`s in a path.
#[derive(Debug, Clone, Default)]
struct Theirs {
    account: Uuid,
    character: i64,
    unit: Uuid,
    post: Uuid,
    group: Uuid,
    timer: Uuid,
    fleet: Uuid,
    doctrine: Uuid,
    fit: Uuid,
    claim: Uuid,
    program: Uuid,
    quote: Uuid,
    application: Uuid,
    finding: i64,
}

impl Theirs {
    /// The `$names` in the lists' queries and bodies.
    fn body(&self, text: &str) -> String {
        text.replace("$unit", &self.unit.to_string())
            .replace("$account", &self.account.to_string())
            .replace("$character", &self.character.to_string())
            .replace("$claim", &self.claim.to_string())
    }

    fn fill(&self, path: &str) -> String {
        let mut out: Vec<String> = Vec::new();
        for part in path.split('/') {
            let owner = out.last().cloned().unwrap_or_default();
            let of = |name: &str| owner == name;
            let value = match part {
                "{id}" if of("characters") => self.character.to_string(),
                "{id}" if of("accounts") || of("users") => self.account.to_string(),
                "{id}" if of("units") => self.unit.to_string(),
                "{id}" if of("posts") => self.post.to_string(),
                "{id}" if of("groups") => self.group.to_string(),
                "{id}" if of("timers") => self.timer.to_string(),
                "{id}" if of("fleets") => self.fleet.to_string(),
                "{id}" if of("doctrines") => self.doctrine.to_string(),
                "{id}" if of("srp") => self.claim.to_string(),
                "{id}" if of("programs") => self.program.to_string(),
                "{id}" if of("quotes") => self.quote.to_string(),
                "{id}" if of("applications") => self.application.to_string(),
                "{id}" if of("findings") => self.finding.to_string(),
                "{id}" if of("skills") || of("memorials") => "3300".into(),
                "{unit}" | "{holding}" => self.unit.to_string(),
                "{fit}" => self.fit.to_string(),
                "{account_id}" => self.account.to_string(),
                "{character}" | "{character_id}" => self.character.to_string(),
                "{mail_id}" => "1".into(),
                "{key}" => "wallet".into(),
                p if p.starts_with("{*") => "x".into(),
                p if p.starts_with('{') && p.ends_with("id}") => Uuid::nil().to_string(),
                p if p.starts_with('{') => "demo".into(),
                p => p.into(),
            };
            out.push(value);
        }
        out.join("/")
    }
}

async fn state(db: PgPool) -> AppState {
    let vault = crate::vault::TokenVault::from_env_str(
        "1:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    )
    .unwrap();
    let mut state =
        crate::emergency::tests::test_state(db, vault, "http://127.0.0.1:9".into()).await;
    // The scan is one client asking for everything at once.
    let many = || Arc::new(OptionalIpThrottle::new(10_000));
    state.sign_in_throttle = many();
    state.oidc_authorize_throttle = many();
    state.oidc_token_ip_throttle = many();
    state.oidc_jwks_throttle = many();
    state.oidc_userinfo_throttle = many();
    state.lookup_throttle = Arc::new(AccountThrottle::new(10_000));
    state
}

/// Who is asking.
enum As<'a> {
    Nobody,
    /// A real session, read from the database.
    Session(&'a str),
    /// As if a permission layer had read the session, for tests without a database.
    Account(&'a CurrentAccount),
}

async fn ask(app: &axum::Router, key: &str, who: As<'_>, their: &Theirs, body: &str) -> StatusCode {
    respond(app, key, who, their, body).await.status()
}

async fn respond(
    app: &axum::Router,
    key: &str,
    who: As<'_>,
    their: &Theirs,
    body: &str,
) -> axum::response::Response {
    let (method, path) = key.split_once(' ').unwrap();
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let mut uri = their.fill(path);
    if !query.is_empty() {
        uri = format!("{uri}?{}", their.body(query));
    }
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::ORIGIN, "http://localhost:8080")
        .header(header::CONTENT_TYPE, "application/json");
    if let As::Session(token) = who {
        let name = crate::session::SESSION_COOKIE_NAME;
        req = req.header(header::COOKIE, format!("{name}={token}"));
    }
    let mut req = req.body(Body::from(their.body(body))).unwrap();
    let peer = std::net::SocketAddr::from(([127, 0, 0, 1], 9));
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo(peer));
    if let As::Account(account) = who {
        req.extensions_mut().insert(account.clone());
    }
    app.clone().oneshot(req).await.unwrap()
}

fn owned() -> BTreeMap<String, (&'static str, &'static str)> {
    OWNED_ROUTES
        .iter()
        .map(|(key, body)| (key.split('?').next().unwrap().to_string(), (*key, *body)))
        .collect()
}

/// An account in a State of its own (not a Guest) that holds no permission.
fn plain_member() -> CurrentAccount {
    CurrentAccount {
        account_id: Uuid::new_v4(),
        state_id: Some(Uuid::new_v4()),
        is_superadmin: false,
        permissions: HashSet::new(),
        authenticated_at: chrono::Utc::now(),
        session_id: Uuid::nil(),
        mfa_at: None,
        mfa_method: None,
        local: false,
        recovery: false,
        guest: false,
    }
}

/// A pool that never connects: a route that gets as far as the database answers 500.
fn no_database() -> PgPool {
    sqlx::postgres::PgPoolOptions::new()
        .acquire_timeout(std::time::Duration::from_millis(50))
        .connect_lazy("postgres://nobody@127.0.0.1:9/none")
        .unwrap()
}

#[test]
fn the_lists_name_real_routes_once() {
    let routes: BTreeSet<String> = all_routes().into_iter().map(|r| r.key).collect();
    assert!(routes.len() > 250, "the scan found only {}", routes.len());
    let mut seen = BTreeSet::new();
    let owned = owned();
    let open = PUBLIC_ROUTES.iter().chain(MEMBER_SELF_ROUTES);
    for (key, why) in open {
        assert!(!why.is_empty(), "{key} needs a reason");
        assert!(routes.contains(*key), "{key} is listed but not served");
        assert!(seen.insert(key.to_string()), "{key} is listed twice");
    }
    for (key, why) in PAGE_MEMBER_ROUTES {
        assert!(!why.is_empty(), "{key} needs a reason");
        assert!(owned.contains_key(*key), "{key} is not in OWNED_ROUTES");
    }
    for key in owned.keys() {
        assert!(routes.contains(key), "{key} is listed but not served");
        assert!(seen.insert(key.clone()), "{key} is listed twice");
    }
}

#[test]
fn the_scan_sees_every_way_a_route_is_written() {
    let src = "pub fn router(state: &AppState) -> Router<AppState> {\n    rbac::require_perm(state, &[P], Router::new()\n        .route(\n            \"/a/{id}\",\n            get(read)\n                .post(write).layer(DefaultBodyLimit::max(MAX)),\n        ))\n        .route(\"/b\", axum::routing::delete(x::gone))\n}\n#[cfg(test)]\nmod tests {\n    fn t() { r.route(\"/no\", get(x)) }\n}\n";
    let keys: Vec<String> = routes_in("x.rs", src).into_iter().map(|r| r.key).collect();
    assert_eq!(
        keys,
        [
            "GET /api/v1/a/{id}",
            "POST /api/v1/a/{id}",
            "DELETE /api/v1/b"
        ]
    );
}

/// Needs no database, so it fails on any `cargo test`: a route that isn't in one of the lists
/// must be behind a permission layer.
#[tokio::test]
async fn an_unlisted_route_refuses_a_member_without_permissions() {
    let state = state(no_database()).await;
    let app = crate::site_routes(&state).with_state(state);
    let member = plain_member();
    let owned = owned();
    let listed: BTreeSet<&str> = PUBLIC_ROUTES
        .iter()
        .chain(MEMBER_SELF_ROUTES)
        .map(|(key, _)| *key)
        .collect();
    let mut open = Vec::new();
    for r in all_routes() {
        if listed.contains(r.key.as_str()) || owned.contains_key(&r.key) {
            continue;
        }
        let got = respond(&app, &r.key, As::Account(&member), &Theirs::default(), "{}").await;
        if got
            .extensions()
            .get::<crate::rbac::RefusedByLayer>()
            .is_none()
        {
            open.push(format!("{} in {}: {}", r.key, r.at, got.status()));
        }
    }
    assert!(
        open.is_empty(),
        "no permission layer refused a member who holds no permission. Put these routes behind \
         rbac::require_perm, or list them in routes.rs with the reason:\n{}",
        open.join("\n")
    );
}

/// Without a session everything but [`PUBLIC_ROUTES`] is 401. No database needed: there is no
/// cookie to look up.
#[tokio::test]
async fn only_public_routes_answer_without_a_session() {
    let state = state(no_database()).await;
    let app = crate::site_routes(&state).with_state(state);
    let mut open = Vec::new();
    for r in all_routes() {
        if PUBLIC_ROUTES.iter().any(|(key, _)| *key == r.key) {
            continue;
        }
        let got = ask(&app, &r.key, As::Nobody, &Theirs::default(), "{}").await;
        if got != StatusCode::UNAUTHORIZED {
            open.push(format!("{} in {}: {got}", r.key, r.at));
        }
    }
    assert!(
        open.is_empty(),
        "these routes answer without a session. Take a CurrentAccount first, or list them in \
         PUBLIC_ROUTES with the reason:\n{}",
        open.join("\n")
    );
}

/// The routes whose handler decides, asked by a member with a real session about another
/// pilot's real things.
#[tokio::test]
async fn owned_routes_refuse_someone_elses() {
    let url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) if std::env::var("CI").is_ok_and(|v| v == "true") => {
            panic!("DATABASE_URL is unset and CI=true: the route scan must run")
        }
        Err(_) => {
            eprintln!("DATABASE_URL not set; skipping");
            return;
        }
    };
    let _lock = crate::exclusive_db_test(&url).await;
    let db = PgPool::connect(&url).await.expect("connect DATABASE_URL");
    sqlx::migrate!("../../migrations")
        .run(&db)
        .await
        .expect("apply migrations");
    let state = state(db.clone()).await;
    let app = crate::site_routes(&state).with_state(state);
    let made = Made::new(&db).await;
    let their = &made.their;

    let before = made.snapshot(&db).await;
    let mut wrong = Vec::new();
    for (key, body) in owned().values() {
        let got = ask(&app, key, As::Session(&made.member), their, body).await;
        if !matches!(got, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND) {
            wrong.push(format!("{key}: {got}"));
        }
    }
    // A pilot in the same corporation sees these pages, and still can't change them.
    for (key, body) in owned().values() {
        if key.starts_with("GET ") || PAGE_MEMBER_ROUTES.iter().any(|(k, _)| k == key) {
            continue;
        }
        let got = ask(&app, key, As::Session(&made.neighbour), their, body).await;
        if !matches!(got, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND) {
            wrong.push(format!("{key}, from the same corporation: {got}"));
        }
    }
    let after = made.snapshot(&db).await;

    // The control: the same addresses do lead somewhere, for someone who may look.
    let mut dead = Vec::new();
    for (key, body) in owned().values() {
        if !key.starts_with("GET ") || NO_CONTROL.contains(key) {
            continue;
        }
        let got = ask(&app, key, As::Session(&made.superadmin), their, body).await;
        if matches!(got, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND) || got.is_server_error() {
            dead.push(format!("{key}: {got}"));
        }
    }
    made.remove(&db).await;
    assert!(
        wrong.is_empty(),
        "these routes didn't refuse another pilot's data (403, or 404 to hide it):\n{}",
        wrong.join("\n")
    );
    assert_eq!(before, after, "a refused request changed something");
    assert!(
        dead.is_empty(),
        "a superadmin should reach these, or the refusal above proves nothing:\n{}",
        dead.join("\n")
    );
}

/// 404 for a superadmin too, in this test: there is no such mail, and the character has to be
/// the caller's own.
const NO_CONTROL: &[&str] = &[
    "GET /api/v1/accounts/{id}/mail/{character}/{mail_id}",
    "GET /api/v1/buyback/places?character_id=$character&q=Jita",
];

struct Made {
    /// Session tokens.
    member: String,
    superadmin: String,
    /// In the other pilot's corporation, and holds no permission either.
    neighbour: String,
    their: Theirs,
    state: Uuid,
    accounts: Vec<Uuid>,
    killmail: i64,
    /// The top of the tree, when this test had to make it.
    root: Option<Uuid>,
}

impl Made {
    /// A member in one corporation, and another pilot in another with one of everything.
    async fn new(db: &PgPool) -> Made {
        async fn one<T>(db: &PgPool, sql: &'static str, binds: &[&str]) -> T
        where
            T: Send + Unpin + for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
        {
            let mut q = sqlx::query_scalar::<_, T>(sql);
            for b in binds {
                q = q.bind((*b).to_string());
            }
            q.fetch_one(db)
                .await
                .unwrap_or_else(|e| panic!("{sql}: {e}"))
        }
        let tag = Uuid::new_v4().simple().to_string();
        let n = 900_000_000 + i64::from(rand::random::<u32>() / 100);
        let (mine, other) = (n.to_string(), (n + 1).to_string());
        let (my_corp, corp) = ((n + 2).to_string(), (n + 3).to_string());
        let state: Uuid = one(db, "INSERT INTO states (slug, name, priority, is_default)
             VALUES ('scan-' || $1, 'Demo Member', 1000 + ($2::bigint % 1000000)::int, FALSE) RETURNING id", &[&tag, &mine]).await;
        let st = state.to_string();
        let mut accounts = Vec::new();
        for superadmin in ["false", "false", "true", "false"] {
            let id: Uuid = one(db, "INSERT INTO accounts (state_id, is_superadmin) VALUES ($1::uuid, $2::boolean) RETURNING id", &[&st, superadmin]).await;
            accounts.push(id);
        }
        let ids: Vec<String> = accounts.iter().map(Uuid::to_string).collect();
        let third = (n + 4).to_string();
        for (who, character, corp) in [(0, &mine, &my_corp), (1, &other, &corp), (3, &third, &corp)]
        {
            let _: i64 = one(db, "INSERT INTO characters (character_id, account_id, character_name, owner_hash, is_main, corporation_id)
                 VALUES ($1::bigint, $2::uuid, 'Demo ' || $1, 'hash-' || $1, TRUE, $3::bigint) RETURNING character_id", &[character, &ids[who], corp]).await;
        }
        let (member, superadmin, neighbour) =
            (format!("m{tag}"), format!("s{tag}"), format!("n{tag}"));
        for (who, token) in [(0, &member), (2, &superadmin), (3, &neighbour)] {
            sqlx::query("INSERT INTO sessions (account_id, token_hash, expires_at) VALUES ($1, $2, NOW() + INTERVAL '1 hour')")
                .bind(accounts[who])
                .bind(crate::session::hash_token(token))
                .execute(db)
                .await
                .unwrap();
        }
        let root: Option<Uuid> = sqlx::query_scalar("INSERT INTO org_units (kind, name, slug)
             SELECT 'coalition', 'Demo', 'coalition' WHERE NOT EXISTS (SELECT 1 FROM org_units WHERE parent_id IS NULL)
             RETURNING id")
            .fetch_optional(db)
            .await
            .unwrap();
        let unit: Uuid = one(db, "INSERT INTO org_units (kind, parent_id, eve_id, name, slug)
             SELECT 'corporation', id, $1::bigint, 'Demo Corp', 'corp-' || $1 FROM org_units WHERE parent_id IS NULL RETURNING id", &[&corp]).await;
        let (u, them) = (unit.to_string(), &ids[1]);
        let doctrine: Uuid = one(
            db,
            "INSERT INTO doctrines (unit_id, name) VALUES ($1::uuid, 'Demo') RETURNING id",
            &[&u],
        )
        .await;
        let program: Uuid = one(db, "INSERT INTO buyback_programs (unit_id, name, receiver_character_id) VALUES ($1::uuid, 'Demo', $2::bigint) RETURNING id", &[&u, &other]).await;
        let _: i64 = one(db, "INSERT INTO killmails (killmail_id, killmail_time, solar_system_id, ship_type_id, attackers) VALUES ($1::bigint, NOW(), 30000142, 587, 1) RETURNING killmail_id", &[&mine]).await;
        let their = Theirs {
            account: accounts[1],
            character: n + 1,
            unit,
            post: one(db, "INSERT INTO home_posts (org_unit_id, title, body) VALUES ($1::uuid, 'Demo', 'x') RETURNING id", &[&u]).await,
            group: one(db, "INSERT INTO groups (slug, name) VALUES ($1, 'Demo') RETURNING id", &[&tag]).await,
            timer: one(db, "INSERT INTO timers (unit_id, kind, side, system_id, ends_at) VALUES ($1::uuid, 'armor', 'friendly', 30000142, NOW()) RETURNING id", &[&u]).await,
            fleet: one(db, "INSERT INTO fleets (unit_id, name, kind, created_by) VALUES ($1::uuid, 'Demo', 'cta', $2::uuid) RETURNING id", &[&u, them]).await,
            doctrine,
            fit: one(db, "INSERT INTO doctrine_fits (doctrine_id, name, ship_type_id, eft, items) VALUES ($1::uuid, 'Demo', 587, '[Rifter, Demo]', '[]') RETURNING id", &[&doctrine.to_string()]).await,
            claim: one(db, "INSERT INTO srp_requests (unit_id, account_id, character_id, killmail_id, status, payout) VALUES ($1::uuid, $2::uuid, $3::bigint, $4::bigint, 'approved', 1) RETURNING id", &[&u, them, &other, &mine]).await,
            program,
            quote: one(db, "INSERT INTO buyback_quotes (program_id, account_id, code, items, total, rate_percent, expires_at) VALUES ($1::uuid, $2::uuid, $3, '[]', 1, 90, NOW() + INTERVAL '1 day') RETURNING id", &[&program.to_string(), them, &tag]).await,
            application: one(db, "INSERT INTO hr_applications (account_id, character_id, org_unit_id) VALUES ($1::uuid, $2::bigint, $3::uuid) RETURNING id", &[them, &other, &u]).await,
            finding: one(db, "INSERT INTO reporter_findings (account_id, check_name, severity, evidence, dedup_key) VALUES ($1::uuid, 'demo', 10, '{}', $2) RETURNING id", &[them, &tag]).await,
        };
        Made {
            member,
            superadmin,
            neighbour,
            their,
            state,
            accounts,
            killmail: n,
            root,
        }
    }

    /// Every row a refused request could have touched.
    async fn snapshot(&self, db: &PgPool) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for (table, of) in [
            ("org_units", "id = $1"),
            ("org_units", "parent_id = $1"),
            ("home_posts", "org_unit_id = $1"),
            ("timers", "unit_id = $1"),
            ("timer_webhooks", "unit_id = $1"),
            ("fleets", "unit_id = $1"),
            ("doctrines", "unit_id = $1"),
            (
                "doctrine_fits",
                "doctrine_id IN (SELECT id FROM doctrines WHERE unit_id = $1)",
            ),
            ("srp_requests", "unit_id = $1"),
            ("buyback_programs", "unit_id = $1"),
            (
                "buyback_quotes",
                "program_id IN (SELECT id FROM buyback_programs WHERE unit_id = $1)",
            ),
            ("hr_applications", "org_unit_id = $1"),
            ("reporter_findings", "account_id = $2"),
            ("characters", "account_id = $2"),
            ("group_memberships", "group_id = $3"),
        ] {
            let sql = format!(
                "SELECT COALESCE(string_agg(t::text, ';' ORDER BY t::text), '') FROM {table} t
                 WHERE {of} AND ($1::uuid, $2::uuid, $3::uuid) IS NOT NULL"
            );
            let rows: String = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .bind(self.their.unit)
                .bind(self.their.account)
                .bind(self.their.group)
                .fetch_one(db)
                .await
                .unwrap_or_else(|e| panic!("{table}: {e}"));
            out.push((format!("{table} {of}"), rows));
        }
        out
    }

    async fn remove(&self, db: &PgPool) {
        let unit = self.root.unwrap_or(self.their.unit);
        for sql in [
            "DELETE FROM org_units WHERE id = $1",
            "DELETE FROM groups WHERE id = $2",
            "DELETE FROM accounts WHERE id = ANY($3)",
            "DELETE FROM states WHERE id = $4",
            "DELETE FROM killmails WHERE killmail_id = $5",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "WITH b AS (SELECT $1::uuid, $2::uuid, $3::uuid[], $4::uuid, $5::bigint) {sql}"
            )))
            .bind(unit)
            .bind(self.their.group)
            .bind(&self.accounts)
            .bind(self.state)
            .bind(self.killmail)
            .execute(db)
            .await
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
        }
    }
}
