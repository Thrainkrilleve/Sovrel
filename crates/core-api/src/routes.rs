#![cfg_attr(not(test), allow(dead_code))]
// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Account-data routes and the rank guard they must call.
//!
//! Rule: every endpoint that returns a pilot's mail, wallet, assets, location or the same
//! class of character data goes through `account::access` (owner, ranked leader, or superadmin)
//! or, for the member roster, through `hide_live_location`. A new `.route(` in those modules
//! fails the test below until it is listed here as guarded or given an explicit exemption.
//!
//! Every route in the app, in any module, is also asked what it does for a member without
//! permissions: see [`PUBLIC_ROUTES`] and `routes/scan.rs`.

/// `file` is the module source under `src/`. `guard` must appear in the handler body.
pub struct GuardedRoute {
    pub file: &'static str,
    pub path: &'static str,
    pub handler: &'static str,
    pub guard: &'static str,
}

pub struct ExemptRoute {
    pub file: &'static str,
    pub path: &'static str,
    pub reason: &'static str,
}

/// Character and account reads. The roster hides live location instead of returning 404,
/// because the rest of the row (name, corporation, token state) is what the page is for.
pub const GUARDED: &[GuardedRoute] = &[
    GuardedRoute {
        file: "pilot.rs",
        path: "/characters/{id}/profile",
        handler: "profile",
        guard: "access(",
    },
    GuardedRoute {
        file: "account.rs",
        path: "/characters/{id}/account",
        handler: "account_of",
        guard: "access(",
    },
    GuardedRoute {
        file: "account.rs",
        path: "/accounts/{id}",
        handler: "overview",
        guard: "access(",
    },
    GuardedRoute {
        file: "account.rs",
        path: "/accounts/{id}/skills",
        handler: "skills",
        guard: "access(",
    },
    GuardedRoute {
        file: "account.rs",
        path: "/accounts/{id}/clones",
        handler: "clones",
        guard: "access(",
    },
    GuardedRoute {
        file: "account.rs",
        path: "/accounts/{id}/assets",
        handler: "assets",
        guard: "access(",
    },
    GuardedRoute {
        file: "account.rs",
        path: "/accounts/{id}/wallet",
        handler: "wallet",
        guard: "access(",
    },
    GuardedRoute {
        file: "account_activity.rs",
        path: "/accounts/{id}/market",
        handler: "market",
        guard: "open_tab(",
    },
    GuardedRoute {
        file: "account_activity.rs",
        path: "/accounts/{id}/contracts",
        handler: "contracts",
        guard: "open_tab(",
    },
    GuardedRoute {
        file: "account_activity.rs",
        path: "/accounts/{id}/mail",
        handler: "mail",
        guard: "open_tab(",
    },
    GuardedRoute {
        file: "account_activity.rs",
        path: "/accounts/{id}/mail/{character}/{mail_id}",
        handler: "mail_body",
        guard: "access(",
    },
    GuardedRoute {
        file: "account_activity.rs",
        path: "/accounts/{id}/notifications",
        handler: "notifications",
        guard: "open_tab(",
    },
    GuardedRoute {
        file: "account_activity.rs",
        path: "/accounts/{id}/contacts",
        handler: "contacts",
        guard: "open_tab(",
    },
    GuardedRoute {
        file: "account_activity.rs",
        path: "/accounts/{id}/kills",
        handler: "kills",
        guard: "open_tab(",
    },
    GuardedRoute {
        file: "account_activity.rs",
        path: "/accounts/{id}/history",
        handler: "history",
        guard: "access(",
    },
    GuardedRoute {
        file: "leadership.rs",
        path: "/leadership/units/{id}/members",
        handler: "members",
        guard: "load(",
    },
    GuardedRoute {
        file: "leadership.rs",
        path: "/leadership/units/{id}/members.csv",
        handler: "members_csv",
        guard: "load(",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/accounts/{id}/report",
        handler: "view_report",
        guard: "report_access(",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/accounts/{id}/findings",
        handler: "list_findings",
        guard: "report_access(",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/accounts/{id}/blacklist",
        handler: "blacklist_account",
        guard: "blacklist_protected(",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/accounts/{id}/blacklist",
        handler: "lift_account",
        guard: "require(",
    },
    GuardedRoute {
        file: "corp_wallet.rs",
        path: "/leadership/units/{id}/wallet",
        handler: "view",
        guard: "led_unit(",
    },
    GuardedRoute {
        file: "corp_wallet.rs",
        path: "/leadership/units/{id}/wallet",
        handler: "disconnect",
        guard: "led_unit(",
    },
    GuardedRoute {
        file: "structures.rs",
        path: "/leadership/units/{id}/structures",
        handler: "view",
        guard: "led_unit(",
    },
    GuardedRoute {
        file: "structures.rs",
        path: "/leadership/units/{id}/structures",
        handler: "disconnect",
        guard: "led_unit(",
    },
    GuardedRoute {
        file: "structures.rs",
        path: "/leadership/units/{id}/structures/webhook",
        handler: "set_webhook",
        guard: "connected_corp(",
    },
    GuardedRoute {
        file: "structures.rs",
        path: "/leadership/units/{id}/structures/webhook/test",
        handler: "test_webhook",
        guard: "connected_corp(",
    },
    GuardedRoute {
        file: "users.rs",
        path: "/admin/users",
        handler: "directory",
        guard: "require_view(",
    },
    GuardedRoute {
        file: "users.rs",
        path: "/admin/users/{id}",
        handler: "detail",
        guard: "require_view(",
    },
    GuardedRoute {
        file: "users.rs",
        path: "/admin/users/{id}/main",
        handler: "admin_set_main",
        guard: "require_manage(",
    },
    GuardedRoute {
        file: "users.rs",
        path: "/admin/users/{id}/recheck",
        handler: "recheck",
        guard: "require_manage(",
    },
    GuardedRoute {
        file: "users.rs",
        path: "/admin/users/{id}/discord-sync",
        handler: "discord_sync",
        guard: "require_manage(",
    },
    GuardedRoute {
        file: "users.rs",
        path: "/admin/users/{id}/sign-out",
        handler: "sign_out",
        guard: "require_manage(",
    },
    GuardedRoute {
        file: "users.rs",
        path: "/admin/users/{id}/superadmin",
        handler: "set_superadmin",
        guard: "is_superadmin",
    },
    GuardedRoute {
        file: "users.rs",
        path: "/admin/users/{id}/groups",
        handler: "add_group",
        guard: "require_manage(",
    },
    GuardedRoute {
        file: "users.rs",
        path: "/admin/users/{id}/groups/{group_id}",
        handler: "remove_group",
        guard: "require_manage(",
    },
    GuardedRoute {
        file: "users.rs",
        path: "/admin/users/{id}/state-override",
        handler: "set_state_override",
        guard: "require_state_override(",
    },
    GuardedRoute {
        file: "users.rs",
        path: "/admin/users/{id}/state-override",
        handler: "clear_state_override",
        guard: "require_state_override(",
    },
    GuardedRoute {
        file: "users.rs",
        path: "/characters/{id}/main",
        handler: "own_set_main",
        guard: "require_same_origin(",
    },
    GuardedRoute {
        file: "org.rs",
        path: "/org",
        handler: "my_org",
        guard: "member_chain(",
    },
    GuardedRoute {
        file: "org.rs",
        path: "/org/units/{id}",
        handler: "unit_detail",
        guard: "can_see(",
    },
    GuardedRoute {
        file: "org.rs",
        path: "/admin/org",
        handler: "admin_overview",
        guard: "require_admin(",
    },
    GuardedRoute {
        file: "org.rs",
        path: "/admin/org/root",
        handler: "create_root",
        guard: "require_admin",
    },
    GuardedRoute {
        file: "org.rs",
        path: "/admin/org/alliances",
        handler: "add_alliance",
        guard: "require_admin",
    },
    GuardedRoute {
        file: "org.rs",
        path: "/admin/org/units/{id}",
        handler: "update_unit",
        guard: "require_admin",
    },
    GuardedRoute {
        file: "org.rs",
        path: "/admin/org/units/{id}",
        handler: "delete_unit",
        guard: "require_admin",
    },
    GuardedRoute {
        file: "org.rs",
        path: "/admin/org/sync",
        handler: "sync_now",
        guard: "require_admin",
    },
    GuardedRoute {
        file: "org.rs",
        path: "/org/units/{id}/holdings",
        handler: "list_holdings",
        guard: "holding_owner(",
    },
    GuardedRoute {
        file: "org.rs",
        path: "/org/units/{id}/holdings",
        handler: "add_holding",
        guard: "holding_owner(",
    },
    GuardedRoute {
        file: "org.rs",
        path: "/org/units/{id}/holdings/{holding}",
        handler: "remove_holding",
        guard: "holding_owner(",
    },
    GuardedRoute {
        file: "org.rs",
        path: "/org/holdings/lookup",
        handler: "lookup_holding",
        guard: "org_unit_leaders",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/reporter/findings/{id}/status",
        handler: "set_status",
        guard: "has_permission(",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/reporter/settings",
        handler: "settings",
        guard: "require(",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/reporter/settings",
        handler: "save_settings",
        guard: "require(",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/reporter/webhook",
        handler: "save_webhook",
        guard: "is_superadmin",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/reporter/actions/{action}",
        handler: "action",
        guard: "require(",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/reporter/lists",
        handler: "lists",
        guard: "require(",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/reporter/lists",
        handler: "add_list_entry",
        guard: "require(",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/reporter/lists/{id}",
        handler: "remove_list_entry",
        guard: "require(",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/reporter/patterns/{key}",
        handler: "save_pattern",
        guard: "require(",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/blacklist",
        handler: "list_blacklist",
        guard: "may_read_blacklist(",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/blacklist",
        handler: "add_blacklist_entry",
        guard: "require(",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/blacklist/{id}",
        handler: "remove_blacklist_entry",
        guard: "require(",
    },
    GuardedRoute {
        file: "aa_import.rs",
        path: "/admin/imports",
        handler: "list",
        guard: "require_superadmin(",
    },
    GuardedRoute {
        file: "aa_import.rs",
        path: "/admin/imports",
        handler: "upload",
        guard: "require_superadmin(",
    },
    GuardedRoute {
        file: "aa_import.rs",
        path: "/admin/imports/{id}",
        handler: "preview",
        guard: "require_superadmin(",
    },
    GuardedRoute {
        file: "aa_import.rs",
        path: "/admin/imports/{id}/apply",
        handler: "apply",
        guard: "require_superadmin(",
    },
    GuardedRoute {
        file: "aa_import.rs",
        path: "/admin/imports/{id}/discard",
        handler: "discard",
        guard: "require_superadmin(",
    },
    GuardedRoute {
        file: "smart_groups.rs",
        path: "/admin/groups/{id}/rules",
        handler: "get_rules",
        guard: "require_read(",
    },
    GuardedRoute {
        file: "smart_groups.rs",
        path: "/admin/groups/{id}/rules",
        handler: "put_rules",
        guard: "require_write(",
    },
    GuardedRoute {
        file: "smart_groups.rs",
        path: "/admin/groups/{id}/rules/preview",
        handler: "preview",
        guard: "require_write(",
    },
    GuardedRoute {
        file: "hr_snapshot.rs",
        path: "/accounts/{id}/hr-snapshots",
        handler: "list",
        guard: "access(",
    },
    GuardedRoute {
        file: "recruitment.rs",
        path: "/recruitment/{unit}/settings",
        handler: "settings",
        guard: "require_leader(",
    },
    GuardedRoute {
        file: "recruitment.rs",
        path: "/recruitment/{unit}/settings",
        handler: "save_settings",
        guard: "require_leader(",
    },
    GuardedRoute {
        file: "recruitment.rs",
        path: "/applications",
        handler: "list",
        guard: "reviewer_units(",
    },
    GuardedRoute {
        file: "recruitment.rs",
        path: "/applications",
        handler: "submit",
        guard: "viewer.account_id",
    },
    GuardedRoute {
        file: "recruitment.rs",
        path: "/applications/{id}",
        handler: "detail",
        guard: "reviewable(",
    },
    GuardedRoute {
        file: "recruitment.rs",
        path: "/applications/{id}",
        handler: "decide",
        guard: "reviewable(",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/hr/applicants",
        handler: "applicants",
        guard: "has_permission(",
    },
    GuardedRoute {
        file: "reporter/api.rs",
        path: "/hr/applicants/{id}",
        handler: "review_applicant",
        guard: "require(",
    },
    GuardedRoute {
        file: "fleets.rs",
        path: "/fleets",
        handler: "list",
        guard: "reach_of(",
    },
    GuardedRoute {
        file: "fleets.rs",
        path: "/fleets/{id}",
        handler: "detail",
        guard: "fleet_for(",
    },
    GuardedRoute {
        file: "fleets.rs",
        path: "/fleets/{id}/paps/{character}",
        handler: "remove_pap",
        guard: "must_manage(",
    },
    GuardedRoute {
        file: "fleets.rs",
        path: "/fleets/pap/{code}",
        handler: "link_info",
        guard: "linked_fleet(",
    },
    GuardedRoute {
        file: "fleets.rs",
        path: "/fleets/units/{unit}/stats",
        handler: "stats",
        guard: "load_stats(",
    },
    GuardedRoute {
        file: "fleets.rs",
        path: "/fleets/units/{unit}/stats.csv",
        handler: "stats_csv",
        guard: "load_stats(",
    },
    GuardedRoute {
        file: "fleets.rs",
        path: "/fleets",
        handler: "create",
        guard: "reach_of(",
    },
    GuardedRoute {
        file: "fleets.rs",
        path: "/fleets/{id}",
        handler: "update",
        guard: "fleet_for(",
    },
    GuardedRoute {
        file: "fleets.rs",
        path: "/fleets/{id}",
        handler: "remove",
        guard: "fleet_for(",
    },
    GuardedRoute {
        file: "fleets.rs",
        path: "/fleets/{id}/link",
        handler: "open_link",
        guard: "fleet_for(",
    },
    GuardedRoute {
        file: "fleets.rs",
        path: "/fleets/{id}/link",
        handler: "close_link",
        guard: "fleet_for(",
    },
    GuardedRoute {
        file: "fleets.rs",
        path: "/fleets/{id}/record",
        handler: "record_now",
        guard: "fleet_for(",
    },
    GuardedRoute {
        file: "fleets.rs",
        path: "/fleets/pap/{code}",
        handler: "claim",
        guard: "linked_fleet(",
    },
    GuardedRoute {
        file: "doctrines.rs",
        path: "/doctrines",
        handler: "list",
        guard: "reach_of(",
    },
    GuardedRoute {
        file: "doctrines.rs",
        path: "/doctrines",
        handler: "create",
        guard: "must_manage(",
    },
    GuardedRoute {
        file: "doctrines.rs",
        path: "/doctrines/{id}",
        handler: "update",
        guard: "doctrine_unit(",
    },
    GuardedRoute {
        file: "doctrines.rs",
        path: "/doctrines/{id}",
        handler: "remove",
        guard: "doctrine_unit(",
    },
    GuardedRoute {
        file: "doctrines.rs",
        path: "/doctrines/{id}/fits",
        handler: "add_fit",
        guard: "doctrine_unit(",
    },
    GuardedRoute {
        file: "doctrines.rs",
        path: "/doctrines/fits/{fit}",
        handler: "fit_detail",
        guard: "fit_unit(",
    },
    GuardedRoute {
        file: "doctrines.rs",
        path: "/doctrines/fits/{fit}",
        handler: "update_fit",
        guard: "fit_unit(",
    },
    GuardedRoute {
        file: "doctrines.rs",
        path: "/doctrines/fits/{fit}",
        handler: "remove_fit",
        guard: "fit_unit(",
    },
    GuardedRoute {
        file: "doctrines.rs",
        path: "/doctrines/fits/{fit}/pilots",
        handler: "fit_pilots",
        guard: "fit_unit(",
    },
    GuardedRoute {
        file: "doctrines.rs",
        path: "/doctrines/fits/{fit}/stats",
        handler: "fit_stats",
        guard: "fit_unit(",
    },
    GuardedRoute {
        file: "doctrines.rs",
        path: "/doctrines/fits/{fit}/stats",
        handler: "fit_stats_with",
        guard: "fit_unit(",
    },
    GuardedRoute {
        file: "doctrines.rs",
        path: "/doctrines/fits/{fit}/save",
        handler: "save_to_game",
        guard: "fit_unit(",
    },
    GuardedRoute {
        file: "srp.rs",
        path: "/srp",
        handler: "create",
        guard: "reach_of(",
    },
    GuardedRoute {
        file: "srp.rs",
        path: "/srp/queue",
        handler: "queue",
        guard: "reach_of(",
    },
    GuardedRoute {
        file: "srp.rs",
        path: "/srp/queue.csv",
        handler: "queue_csv",
        guard: "reach_of(",
    },
    GuardedRoute {
        file: "srp.rs",
        path: "/srp/paid",
        handler: "mark_paid",
        guard: "reach_of(",
    },
    GuardedRoute {
        file: "srp.rs",
        path: "/srp/{id}/decision",
        handler: "decide",
        guard: "request_for(",
    },
    GuardedRoute {
        file: "buyback.rs",
        path: "/buyback",
        handler: "overview",
        guard: "reach_of(",
    },
    GuardedRoute {
        file: "buyback.rs",
        path: "/buyback/units/{unit}",
        handler: "save_program",
        guard: "must_manage(",
    },
    GuardedRoute {
        file: "buyback.rs",
        path: "/buyback/units/{unit}",
        handler: "remove_program",
        guard: "must_manage(",
    },
    GuardedRoute {
        file: "buyback.rs",
        path: "/buyback/programs/{id}/quote",
        handler: "quote",
        guard: "program_for(",
    },
    GuardedRoute {
        file: "buyback.rs",
        path: "/buyback/programs/{id}/quotes",
        handler: "program_quotes",
        guard: "must_manage(",
    },
    GuardedRoute {
        file: "buyback.rs",
        path: "/buyback/programs/{id}/check",
        handler: "check_now",
        guard: "must_manage(",
    },
    GuardedRoute {
        file: "buyback.rs",
        path: "/buyback/programs/{id}",
        handler: "program_detail",
        guard: "must_manage(",
    },
    GuardedRoute {
        file: "buyback.rs",
        path: "/buyback/places",
        handler: "search_places",
        guard: "must_manage_any(",
    },
];

/// Routes that live next to the guarded ones and do not return another pilot's data.
pub const EXEMPT: &[ExemptRoute] = &[
    ExemptRoute {
        file: "recruitment.rs",
        path: "/recruitment",
        reason: "public recruiting pages a corporation chose to publish, no pilot data",
    },
    ExemptRoute {
        file: "recruitment.rs",
        path: "/recruitment/{unit}",
        reason: "one public recruiting page and its questions, no pilot data",
    },
    ExemptRoute {
        file: "recruitment.rs",
        path: "/applications/mine",
        reason: "the caller's own applications",
    },
    ExemptRoute {
        file: "recruitment.rs",
        path: "/applications/{id}/withdraw",
        reason: "the caller's own application (matched on account_id)",
    },
    ExemptRoute {
        file: "account.rs",
        path: "/skills/{id}",
        reason: "public skill graph from the SDE, not a pilot's skills",
    },
    ExemptRoute {
        file: "pilot.rs",
        path: "/characters/{id}/refresh",
        reason: "the caller's own character",
    },
    ExemptRoute {
        file: "fleets.rs",
        path: "/fleets/mine",
        reason: "the caller's own PAPs",
    },
    ExemptRoute {
        file: "doctrines.rs",
        path: "/doctrines/my-fittings",
        reason: "the caller's own characters' saved fittings",
    },
    ExemptRoute {
        file: "doctrines.rs",
        path: "/doctrines/augments",
        reason: "game data only: the implants and boosters in the simulator's data",
    },
    ExemptRoute {
        file: "srp.rs",
        path: "/srp/mine",
        reason: "the caller's own claims and losses",
    },
    ExemptRoute {
        file: "srp.rs",
        path: "/srp/{id}",
        reason: "withdraws the caller's own pending claim",
    },
    ExemptRoute {
        file: "buyback.rs",
        path: "/buyback/quotes/{id}",
        reason: "cancels the caller's own open quote",
    },
];

/// Open to anyone, signed in or not. Everything else answers 401 without a session.
///
/// This list, [`MEMBER_SELF_ROUTES`] and [`OWNED_ROUTES`] are the only ways for a route to
/// answer someone without a permission: any other route must return 403 to a member who holds
/// none (`routes/scan.rs`). To close a new route, put it in a router wrapped in
/// `rbac::require_perm`. To open one, add it here with the reason.
pub const PUBLIC_ROUTES: &[(&str, &str)] = &[
    ("GET /api/v1/health", "is it up, for monitors"),
    ("GET /api/v1/source", "the AGPL source link"),
    (
        "GET /api/v1/showcase",
        "the names and logos on the sign-in page",
    ),
    (
        "GET /api/v1/sign-in/disclosure",
        "what signing in shares, read before signing in",
    ),
    (
        "GET /api/v1/recruitment",
        "recruiting pages a corporation chose to publish",
    ),
    (
        "GET /api/v1/recruitment/{unit}",
        "one published recruiting page",
    ),
    (
        "POST /api/v1/local-admin/login",
        "sign-in with a password, rate limited",
    ),
    (
        "POST /api/v1/local-admin/logout",
        "ends the caller's own session",
    ),
    ("GET /.well-known/openid-configuration", "OIDC discovery"),
    (
        "GET /.well-known/oauth-authorization-server",
        "OAuth discovery",
    ),
    ("GET /oauth/jwks", "public signing keys"),
    (
        "GET /oauth/authorize",
        "starts an app's sign-in; asks for a session itself",
    ),
    ("POST /oauth/token", "authenticates the client, not a pilot"),
    (
        "POST /oauth/revoke",
        "authenticates the client, not a pilot",
    ),
    (
        "GET /oauth/end_session",
        "sign-out from an app; asks before it ends the session",
    ),
    ("GET /oauth/userinfo", "bearer token only"),
    ("POST /oauth/userinfo", "bearer token only"),
    ("GET /ext/v1/me", "bearer token only"),
    ("GET /ext/v1/me/groups", "bearer token only"),
    ("GET /ext/v1/me/characters", "bearer token only"),
    ("POST /ext/v1/esi-token", "bearer token only"),
    ("POST /ext/v1/app-setup", "a one-time setup code"),
    ("GET /ext", "a JSON 404"),
    ("GET /ext/", "a JSON 404"),
    ("GET /ext/{*rest}", "a JSON 404"),
    (
        "GET /addon-ui/sovrel-addon.js",
        "the script add-on pages load, the same for everyone",
    ),
    (
        "GET /addon-ui/{slug}",
        "an add-on's page files; its data needs a session",
    ),
    (
        "GET /addon-ui/{slug}/",
        "an add-on's page files; its data needs a session",
    ),
    (
        "GET /addon-ui/{slug}/{*path}",
        "an add-on's page files; its data needs a session",
    ),
    ("GET /sso/login", "starts EVE sign-in"),
    ("POST /sso/start", "starts EVE sign-in"),
    (
        "GET /sso/callback",
        "ends EVE sign-in, bound to the browser that started it",
    ),
    ("GET /sso/setup", "the one-time superadmin link"),
    ("POST /sso/logout", "ends the caller's own session"),
    (
        "POST /discord/link",
        "asks for a session itself, after checking Discord is set up",
    ),
    (
        "GET /discord/callback",
        "ends Discord linking, bound to the browser that started it",
    ),
];

/// Open to every member, because the answer is only about the caller or is the same for all.
pub const MEMBER_SELF_ROUTES: &[(&str, &str)] = &[
    ("GET /api/v1/me", "the caller"),
    ("GET /api/v1/me/sessions", "the caller's sessions"),
    (
        "POST /api/v1/me/sessions/revoke-others",
        "the caller's sessions",
    ),
    ("GET /api/v1/me/export", "the caller's data"),
    ("POST /api/v1/me/erase", "the caller's data"),
    ("GET /api/v1/me/menu", "the caller's menu"),
    ("PUT /api/v1/me/menu", "the caller's menu"),
    ("DELETE /api/v1/me/menu", "the caller's menu"),
    ("GET /api/v1/me/mfa", "the caller's second factors"),
    (
        "POST /api/v1/me/mfa/webauthn/register/start",
        "the caller's second factors",
    ),
    (
        "POST /api/v1/me/mfa/webauthn/register/finish",
        "the caller's second factors",
    ),
    (
        "DELETE /api/v1/me/mfa/webauthn/{id}",
        "the caller's second factors",
    ),
    (
        "POST /api/v1/me/mfa/totp/start",
        "the caller's second factors",
    ),
    (
        "POST /api/v1/me/mfa/totp/confirm",
        "the caller's second factors",
    ),
    ("DELETE /api/v1/me/mfa/totp", "the caller's second factors"),
    (
        "POST /api/v1/me/mfa/verify/webauthn/start",
        "the caller's second factors",
    ),
    (
        "POST /api/v1/me/mfa/verify/webauthn/finish",
        "the caller's second factors",
    ),
    (
        "POST /api/v1/me/mfa/verify/totp",
        "the caller's second factors",
    ),
    (
        "POST /api/v1/local-admin/recovery-codes",
        "the local admin's own codes",
    ),
    ("GET /api/v1/me/addon-consents", "the caller's consents"),
    (
        "PUT /api/v1/me/addon-consents/{slug}",
        "the caller's consents",
    ),
    (
        "DELETE /api/v1/me/addon-consents/{slug}",
        "the caller's consents",
    ),
    (
        "GET /api/v1/addon-pages",
        "add-on pages the caller may open",
    ),
    (
        "GET /api/v1/addons/{slug}",
        "the add-on decides, from the caller's permissions",
    ),
    (
        "GET /api/v1/addons/{slug}/",
        "the add-on decides, from the caller's permissions",
    ),
    (
        "GET /api/v1/addons/{slug}/{*rest}",
        "the add-on decides, from the caller's permissions",
    ),
    ("GET /api/v1/discord", "the caller's Discord link"),
    ("POST /api/v1/discord/unlink", "the caller's Discord link"),
    ("POST /api/v1/discord/sync", "the caller's Discord roles"),
    ("GET /api/v1/apps", "apps the caller may open"),
    ("GET /api/v1/services/apps", "apps the caller has allowed"),
    (
        "POST /api/v1/services/apps/{client_id}/revoke",
        "the caller's own grant",
    ),
    (
        "GET /api/v1/oauth/consent",
        "the caller's pending app sign-in",
    ),
    (
        "POST /api/v1/oauth/consent",
        "the caller's pending app sign-in",
    ),
    ("GET /api/v1/oauth/logout", "the caller's sign-out"),
    ("POST /api/v1/oauth/logout", "the caller's sign-out"),
    ("GET /api/v1/universe/names", "EVE names, rate limited"),
    ("GET /api/v1/universe/types", "EVE item types, rate limited"),
    (
        "GET /api/v1/skills/{id}",
        "the skill tree from EVE's static data",
    ),
    ("GET /api/v1/groups", "groups the caller may see"),
    (
        "POST /api/v1/groups/{id}/leave",
        "the caller's own membership",
    ),
    (
        "GET /api/v1/org",
        "the caller's own corporation, alliance and coalition",
    ),
    ("GET /api/v1/memorials", "a page for every member"),
    (
        "GET /api/v1/applications",
        "applications in units the caller reviews, or none",
    ),
    ("POST /api/v1/applications", "the caller's own application"),
    (
        "GET /api/v1/applications/mine",
        "the caller's own applications",
    ),
    ("GET /api/v1/timers", "timers on the caller's own pages"),
    ("GET /api/v1/timers/systems", "solar system names"),
    ("GET /api/v1/fleets", "fleets on the caller's own pages"),
    ("GET /api/v1/fleets/mine", "the caller's PAPs"),
    (
        "GET /api/v1/fleets/pap/{code}",
        "whoever holds the link the FC posted",
    ),
    (
        "POST /api/v1/fleets/pap/{code}",
        "whoever holds the link the FC posted",
    ),
    (
        "GET /api/v1/doctrines",
        "doctrines on the caller's own pages",
    ),
    (
        "GET /api/v1/doctrines/my-fittings",
        "the caller's own fittings",
    ),
    (
        "GET /api/v1/doctrines/augments",
        "implants and boosters from EVE's data",
    ),
    ("GET /api/v1/srp/mine", "the caller's claims"),
    ("POST /api/v1/srp", "a claim for the caller's own loss"),
    ("GET /api/v1/buyback", "programs on the caller's own pages"),
];

/// Decided by the handler, from who owns the thing or who leads the unit. The scan asks for
/// someone else's, with this body. The answer must be 403, or 404 where telling a member that
/// the thing exists would already say too much, and nothing may change. `$unit`, `$account`
/// and `$character` stand for the other pilot's.
pub const OWNED_ROUTES: &[(&str, &str)] = &[
    ("GET /api/v1/accounts/{id}", ""),
    ("GET /api/v1/accounts/{id}/assets", ""),
    ("GET /api/v1/accounts/{id}/clones", ""),
    ("GET /api/v1/accounts/{id}/contacts", ""),
    ("GET /api/v1/accounts/{id}/contracts", ""),
    ("GET /api/v1/accounts/{id}/findings", ""),
    ("GET /api/v1/accounts/{id}/history", ""),
    ("GET /api/v1/accounts/{id}/hr-snapshots", ""),
    ("GET /api/v1/accounts/{id}/kills", ""),
    ("GET /api/v1/accounts/{id}/mail", ""),
    ("GET /api/v1/accounts/{id}/mail/{character}/{mail_id}", ""),
    ("GET /api/v1/accounts/{id}/market", ""),
    ("GET /api/v1/accounts/{id}/notifications", ""),
    ("GET /api/v1/accounts/{id}/report", ""),
    ("GET /api/v1/accounts/{id}/skills", ""),
    ("GET /api/v1/accounts/{id}/wallet", ""),
    ("GET /api/v1/characters/{id}/account", ""),
    ("GET /api/v1/characters/{id}/profile", ""),
    ("POST /api/v1/characters/{id}/refresh", ""),
    ("PUT /api/v1/characters/{id}/main", ""),
    ("DELETE /api/v1/characters/{id}", ""),
    (
        "POST /api/v1/characters/{id}/categories",
        r#"{"enabled":true}"#,
    ),
    (
        "POST /api/v1/characters/{id}/categories/{key}",
        r#"{"enabled":true}"#,
    ),
    (
        "POST /api/v1/characters/{id}/categories/{key}/decline",
        r#"{"declined":true}"#,
    ),
    ("GET /api/v1/org/units/{id}", ""),
    ("GET /api/v1/org/units/{id}/holdings", ""),
    (
        "POST /api/v1/org/units/{id}/holdings",
        r#"{"corporation_id":98000001}"#,
    ),
    ("DELETE /api/v1/org/units/{id}/holdings/{holding}", ""),
    ("GET /api/v1/org/holdings/lookup?name=Demo", ""),
    ("GET /api/v1/org/units/{id}/posts", ""),
    ("POST /api/v1/org/units/{id}/posts", r#"{"title":"Demo"}"#),
    ("PUT /api/v1/org/units/{id}/about", r#"{"about":"Demo"}"#),
    ("PUT /api/v1/org/posts/{id}", r#"{"title":"Changed"}"#),
    ("DELETE /api/v1/org/posts/{id}", ""),
    ("GET /api/v1/leadership/units/{id}/members", ""),
    ("GET /api/v1/leadership/units/{id}/members.csv", ""),
    ("GET /api/v1/leadership/units/{id}/wallet", ""),
    ("DELETE /api/v1/leadership/units/{id}/wallet", ""),
    ("GET /api/v1/leadership/units/{id}/structures", ""),
    ("DELETE /api/v1/leadership/units/{id}/structures", ""),
    (
        "PUT /api/v1/leadership/units/{id}/structures/webhook",
        r#"{"url":null}"#,
    ),
    (
        "POST /api/v1/leadership/units/{id}/structures/webhook/test",
        "",
    ),
    ("POST /api/v1/groups/{id}/join", "{}"),
    ("GET /api/v1/groups/{id}/manage", ""),
    ("GET /api/v1/groups/{id}/pilots?q=Demo", ""),
    (
        "POST /api/v1/groups/{id}/requests/{request_id}",
        r#"{"approve":true}"#,
    ),
    (
        "POST /api/v1/groups/{id}/members",
        r#"{"account_id":"$account"}"#,
    ),
    ("DELETE /api/v1/groups/{id}/members/{account_id}", ""),
    (
        "PUT /api/v1/groups/{id}/members/{account_id}/manager",
        r#"{"is_manager":true}"#,
    ),
    ("GET /api/v1/recruitment/{unit}/settings", ""),
    ("PUT /api/v1/recruitment/{unit}/settings", r#"{}"#),
    ("GET /api/v1/applications/{id}", ""),
    ("POST /api/v1/applications/{id}", r#"{"action":"claim"}"#),
    ("POST /api/v1/applications/{id}/withdraw", ""),
    (
        "POST /api/v1/reporter/findings/{id}/status",
        r#"{"status":"expected"}"#,
    ),
    (
        "POST /api/v1/timers",
        r#"{"unit_id":"$unit","kind":"armor","side":"friendly","system_id":30000142,"ends_at":"2030-01-01T00:00:00Z"}"#,
    ),
    (
        "PUT /api/v1/timers/{id}",
        r#"{"unit_id":"$unit","kind":"armor","side":"friendly","system_id":30000142,"ends_at":"2030-01-01T00:00:00Z"}"#,
    ),
    ("DELETE /api/v1/timers/{id}", ""),
    ("GET /api/v1/timers/discord-roles", ""),
    ("PUT /api/v1/timers/webhooks/{unit}", r#"{"url":null}"#),
    (
        "PUT /api/v1/timers/webhooks/{unit}/settings",
        r#"{"ping":"none","ping_new":false,"announce_new":false,"remind_minutes":[]}"#,
    ),
    ("POST /api/v1/timers/webhooks/{unit}/test", ""),
    (
        "POST /api/v1/fleets",
        r#"{"unit_id":"$unit","name":"Demo","kind":"cta"}"#,
    ),
    ("GET /api/v1/fleets/{id}", ""),
    ("PUT /api/v1/fleets/{id}", r#"{"name":"Changed"}"#),
    ("DELETE /api/v1/fleets/{id}", ""),
    ("POST /api/v1/fleets/{id}/link", r#"{"minutes":30}"#),
    ("DELETE /api/v1/fleets/{id}/link", ""),
    ("POST /api/v1/fleets/{id}/record", ""),
    ("DELETE /api/v1/fleets/{id}/paps/{character}", ""),
    ("GET /api/v1/fleets/units/{unit}/stats", ""),
    ("GET /api/v1/fleets/units/{unit}/stats.csv", ""),
    (
        "POST /api/v1/doctrines",
        r#"{"unit_id":"$unit","name":"Demo"}"#,
    ),
    ("PUT /api/v1/doctrines/{id}", r#"{"name":"Changed"}"#),
    ("DELETE /api/v1/doctrines/{id}", ""),
    (
        "POST /api/v1/doctrines/{id}/fits",
        r#"{"eft":"[Rifter, Demo]"}"#,
    ),
    ("GET /api/v1/doctrines/fits/{fit}", ""),
    (
        "PUT /api/v1/doctrines/fits/{fit}",
        r#"{"eft":"[Rifter, Demo]"}"#,
    ),
    ("DELETE /api/v1/doctrines/fits/{fit}", ""),
    ("GET /api/v1/doctrines/fits/{fit}/pilots", ""),
    ("GET /api/v1/doctrines/fits/{fit}/stats", ""),
    ("POST /api/v1/doctrines/fits/{fit}/stats", r#"{"items":[]}"#),
    (
        "POST /api/v1/doctrines/fits/{fit}/save",
        r#"{"character_id":$character}"#,
    ),
    ("GET /api/v1/srp/queue", ""),
    ("GET /api/v1/srp/queue.csv", ""),
    ("POST /api/v1/srp/paid", r#"{"ids":["$claim"]}"#),
    (
        "PUT /api/v1/srp/{id}/decision",
        r#"{"approve":true,"payout":1}"#,
    ),
    ("DELETE /api/v1/srp/{id}", ""),
    (
        "PUT /api/v1/buyback/units/{unit}",
        r#"{"name":"Changed","receiver_character_id":$character,"rate_percent":90,"quote_hours":24,"enabled":true}"#,
    ),
    ("DELETE /api/v1/buyback/units/{unit}", ""),
    ("GET /api/v1/buyback/programs/{id}", ""),
    (
        "GET /api/v1/buyback/places?character_id=$character&q=Jita",
        "",
    ),
    (
        "POST /api/v1/buyback/programs/{id}/quote",
        r#"{"items":"Tritanium 1"}"#,
    ),
    ("GET /api/v1/buyback/programs/{id}/quotes", ""),
    ("POST /api/v1/buyback/programs/{id}/check", ""),
    ("DELETE /api/v1/buyback/quotes/{id}", ""),
];

/// From [`OWNED_ROUTES`], what a pilot on the page may do without any permission. They may not
/// do the others that write, even though they can see the page.
pub const PAGE_MEMBER_ROUTES: &[(&str, &str)] = &[
    (
        "POST /api/v1/buyback/programs/{id}/quote",
        "a price for the caller's own items",
    ),
    (
        "POST /api/v1/doctrines/fits/{fit}/stats",
        "the fit simulator; saves nothing",
    ),
    (
        "POST /api/v1/doctrines/fits/{fit}/save",
        "a fit into the caller's own game",
    ),
];

#[cfg(test)]
mod scan;

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: &[&str] = &[
        "account.rs",
        "account_activity.rs",
        "pilot.rs",
        "leadership.rs",
        "users.rs",
        "org.rs",
        "reporter/api.rs",
        "corp_wallet.rs",
        "structures.rs",
        "fleets.rs",
        "doctrines.rs",
        "srp.rs",
        "buyback.rs",
        "hr_snapshot.rs",
        "recruitment.rs",
        "aa_import.rs",
        "smart_groups.rs",
    ];

    fn source(file: &str) -> &'static str {
        match file {
            "account.rs" => include_str!("account.rs"),
            "account_activity.rs" => include_str!("account_activity.rs"),
            "pilot.rs" => include_str!("pilot.rs"),
            "leadership.rs" => include_str!("leadership.rs"),
            "users.rs" => include_str!("users.rs"),
            "org.rs" => include_str!("org.rs"),
            "reporter/api.rs" => include_str!("reporter/api.rs"),
            "corp_wallet.rs" => include_str!("corp_wallet.rs"),
            "structures.rs" => include_str!("structures.rs"),
            "fleets.rs" => include_str!("fleets.rs"),
            "doctrines.rs" => include_str!("doctrines.rs"),
            "srp.rs" => include_str!("srp.rs"),
            "buyback.rs" => include_str!("buyback.rs"),
            "hr_snapshot.rs" => include_str!("hr_snapshot.rs"),
            "aa_import.rs" => include_str!("aa_import.rs"),
            "smart_groups.rs" => include_str!("smart_groups.rs"),
            "recruitment.rs" => include_str!("recruitment.rs"),
            other => panic!("no source for {other}"),
        }
    }

    fn function_source<'a>(src: &'a str, name: &str) -> &'a str {
        let marker = format!("fn {name}(");
        let start = src.find(&marker).unwrap_or_else(|| panic!("no fn {name}"));
        let brace = src[start..].find('{').unwrap() + start;
        let mut depth = 0;
        for (i, c) in src[brace..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return &src[brace..=brace + i];
                    }
                }
                _ => {}
            }
        }
        &src[brace..]
    }

    fn balanced(src: &str) -> &str {
        let mut depth = 0;
        for (i, c) in src.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return &src[..=i];
                    }
                }
                _ => {}
            }
        }
        src
    }

    /// Every `.route(` in `fn router()`, including ones split across lines.
    fn router_routes(file: &str) -> Vec<(String, String)> {
        let body = function_source(source(file), "router");
        let mut out = Vec::new();
        let mut rest = body;
        while let Some(pos) = rest.find(".route(") {
            let start = pos + ".route".len();
            let call = balanced(&rest[start..]);
            let path = call.split('"').nth(1).unwrap_or("").to_string();
            for method in ["get", "post", "put", "delete"] {
                let needle = format!("{method}(");
                let mut search = call;
                while let Some(i) = search.find(&needle) {
                    let after = &search[i + needle.len()..];
                    let name: String = after
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect();
                    if !name.is_empty() && !path.is_empty() {
                        out.push((path.clone(), name));
                    }
                    search = &search[i + needle.len()..];
                }
            }
            rest = &rest[start + 1..];
        }
        out
    }

    fn handler_body<'a>(file_src: &'a str, handler: &str) -> &'a str {
        let markers = [
            format!("\nasync fn {handler}("),
            format!("\nfn {handler}("),
            format!("\npub async fn {handler}("),
            format!("\npub(crate) async fn {handler}("),
        ];
        let start = markers
            .iter()
            .find_map(|m| file_src.find(m.as_str()))
            .unwrap_or_else(|| panic!("no fn {handler}"));
        let rest = &file_src[start + 1..];
        let end = ["\nasync fn ", "\nfn ", "\npub ", "\n#[cfg"]
            .iter()
            .filter_map(|m| rest[1..].find(m).map(|i| i + 1))
            .min()
            .unwrap_or(rest.len());
        &rest[..end]
    }

    #[test]
    fn account_routes_call_the_rank_guard() {
        for file in FILES {
            let found = router_routes(file);
            assert!(!found.is_empty(), "{file} router has no routes");
            for (path, handler) in &found {
                let guarded = GUARDED
                    .iter()
                    .any(|g| g.file == *file && g.path == path && g.handler == handler);
                let exempt = EXEMPT.iter().any(|g| {
                    assert!(!g.reason.is_empty(), "{} {} needs a reason", g.file, g.path);
                    g.file == *file && g.path == path
                });
                assert!(
                    guarded || exempt,
                    "{file} route {path} handler {handler} is not in GUARDED or EXEMPT"
                );
            }
        }
        for route in GUARDED {
            let src = source(route.file);
            assert!(
                src.contains(&format!("\"{}\"", route.path)),
                "{} does not register {}",
                route.file,
                route.path
            );
            let body = handler_body(src, route.handler);
            assert!(
                body.contains(route.guard),
                "{}::{} does not call {}",
                route.file,
                route.handler,
                route.guard
            );
        }
        // The roster's shared loader is what actually drops location. Both GET handlers call it.
        let roster = source("leadership.rs");
        let load_body = handler_body(roster, "load");
        assert!(
            load_body.contains("hide_live_location"),
            "roster load() must hide live location of a higher post"
        );
        let tabs = source("account_activity.rs");
        assert!(
            handler_body(tabs, "open_tab").contains("access("),
            "open_tab() must apply the rank check"
        );
    }

    #[test]
    fn link_flows_are_same_origin_posts() {
        let sso = include_str!("sso.rs");
        assert!(
            sso.contains("Adding a character starts from the sign-in form"),
            "GET /sso/login must not start alt linking"
        );
        let discord = include_str!("discord.rs");
        assert!(discord.contains(".route(\"/link\", post(start_link))"));
        assert!(discord.contains("require_same_origin"));
    }

    /// A `format!` passed straight to sqlx must be wrapped in `AssertSqlSafe`.
    #[test]
    fn dynamic_sql_uses_assert_sql_safe() {
        fn walk(dir: &std::path::Path, bad: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, bad);
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path)
                    .unwrap()
                    .replace(['\n', '\r'], " ");
                let mut i = 0;
                while let Some(rel) = text[i..].find("format!(") {
                    let abs = i + rel;
                    let start = text.floor_char_boundary(abs.saturating_sub(48));
                    let before = &text[start..abs];
                    let sql = before.contains("query(")
                        || before.contains("query_as(")
                        || before.contains("query_scalar(");
                    if sql && !before.contains("AssertSqlSafe(") {
                        bad.push(format!("{}: {before}", path.display()));
                    }
                    i = abs + 7;
                }
            }
        }
        let mut bad = Vec::new();
        walk(
            std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
            &mut bad,
        );
        assert!(
            bad.is_empty(),
            "dynamic SQL must use sqlx::AssertSqlSafe: {bad:?}"
        );
    }
}
