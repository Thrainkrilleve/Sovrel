// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Runs add-ons: WebAssembly components in Wasmtime, one fresh instance per call.
//!
//! - **No reach.** WASI gives a clock and random numbers only: no files, environment,
//!   arguments, sockets or name lookups. Everything else is the `sovrel:addon` imports, which
//!   Sovrel answers for that one add-on.
//! - **Limits.** 64 MB of memory per instance; 5 seconds of wall time per request and 60 per
//!   job (epoch interruption, ticked every 100 ms, and a host call such as `fetch` is cut off
//!   at the same moment); at most [`CONCURRENCY`] calls of one add-on at once, requests and
//!   jobs together.
//! - **Network.** `fetch` reaches only the hosts the admin approved ([`super::net`]).
//! - **Sovrel.** Members, ESI tokens, Discord and pages only as approved ([`super::org`]);
//!   fleets and PAPs likewise ([`super::fleets`]), and structures ([`super::structures`]); audit entries only under the add-on's own
//!   name ([`super::usage`]).
//! - **Storage.** `batch-if` writes only when its checks hold, inside the same transaction and
//!   lock as every write. Keys under the manifest's `storage.append_only` prefixes can be added
//!   (or written again with the same value) but never changed or deleted.
//! - **Compiled once.** A component is compiled the first time it runs in this process (or at
//!   install) and kept by the sha256 of its `addon.wasm`, until an update or uninstall replaces
//!   it. A package under review is compiled but not kept.
//!
//! Calls run on a blocking thread. The host imports reach the database with
//! `Handle::block_on`, which is allowed there.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use sqlx::PgPool;
use tokio::sync::Semaphore;
use uuid::Uuid;
use wasmtime::component::{HasSelf, Linker, ResourceTable};
use wasmtime::{Config, Engine, Store, StoreLimits, StoreLimitsBuilder};
use wasmtime_wasi::{WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

wasmtime::component::bindgen!({
    path: "../addon-kit/wit",
    world: "addon",
});

pub use sovrel::addon::fleets::{Fleet, FleetList, Pap};
pub use sovrel::addon::host::Level;
pub use sovrel::addon::kv::{Check, Op};
pub use sovrel::addon::net::{HttpRequest, HttpResponse};
pub use sovrel::addon::org::{
    Character as OrgCharacter, Lead as OrgLead, LentToken as OrgEsiToken, Member as OrgMember,
    Named as OrgNamed, Page as OrgPage, Roles as OrgPageRoles, Slugged as OrgSlugged,
};
pub use sovrel::addon::structures::Structure;

use super::org::{self, Who};
use super::package::{Reads, is_append_only};
use crate::AppState;
pub use sovrel::addon::types::Caller;

pub const MEMORY_BYTES: usize = 64 * 1024 * 1024;
pub const REQUEST_SECONDS: u64 = 5;
pub const JOB_SECONDS: u64 = 60;
/// The export a component needs to run jobs (the `addon-with-jobs` world).
pub const RUN_JOB: &str = "run-job";
pub const CONCURRENCY: usize = 4;
const TICK: Duration = Duration::from_millis(100);
/// How long a call waits for a free slot before the request is refused.
const QUEUE_WAIT: Duration = Duration::from_secs(10);
pub const MAX_KEY: usize = 512;
pub const MAX_VALUE: usize = 1024 * 1024;
const MAX_LIST: u32 = 1000;
const MAX_OPS: usize = 1000;
const MAX_CHECKS: usize = 100;
const MAX_LOG_LINES: usize = 100;
const MAX_LOG_LINE: usize = 2000;
/// Log lines kept per add-on.
pub const LOG_KEEP: i64 = 1000;

struct Runtime {
    engine: Engine,
    linker: Linker<Ctx>,
    compiled: Mutex<HashMap<[u8; 32], AddonPre<Ctx>>>,
    slots: Mutex<HashMap<Uuid, Arc<Semaphore>>>,
}

fn runtime() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        let mut config = Config::new();
        config.epoch_interruption(true);
        config.wasm_component_model(true);
        let engine = Engine::new(&config).expect("the add-on engine's settings are valid");
        let mut linker = Linker::new(&engine);
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker).expect("WASI links");
        Addon::add_to_linker::<_, HasSelf<_>>(&mut linker, |c| c).expect("Sovrel's imports link");
        let ticker = engine.clone();
        std::thread::Builder::new()
            .name("addon-epoch".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(TICK);
                    ticker.increment_epoch();
                }
            })
            .expect("the add-on clock thread starts");
        Runtime {
            engine,
            linker,
            compiled: Mutex::default(),
            slots: Mutex::default(),
        }
    })
}

/// Finds `wasm` compiled, or compiles it and keeps it for the next call. Only an installed
/// add-on's current code belongs here: [`forget`] drops it on update and uninstall. Slow the
/// first time (seconds): call it on a blocking thread.
pub fn prepare(wasm: &[u8], sha: [u8; 32]) -> Result<AddonPre<Ctx>, String> {
    if let Some(pre) = runtime().compiled.lock().expect("cache lock").get(&sha) {
        return Ok(pre.clone());
    }
    let pre = compile(wasm)?;
    keep(sha, pre.clone());
    Ok(pre)
}

/// Compiles `wasm` and checks it is a Sovrel add-on, without keeping it: a package under
/// review may never be installed. Slow (seconds): call it on a blocking thread.
pub fn compile(wasm: &[u8]) -> Result<AddonPre<Ctx>, String> {
    let rt = runtime();
    let component = wasmtime::component::Component::new(&rt.engine, wasm)
        .map_err(|e| format!("addon.wasm isn't a WebAssembly component: {e:#}"))?;
    let pre = rt
        .linker
        .instantiate_pre(&component)
        .map_err(|e| format!("addon.wasm asks for something Sovrel doesn't provide: {e:#}"))?;
    AddonPre::new(pre)
        .map_err(|e| format!("addon.wasm isn't built for Sovrel's add-on interface: {e:#}"))
}

/// Keeps compiled code for an installed add-on, so its first call doesn't compile again.
pub fn keep(sha: [u8; 32], pre: AddonPre<Ctx>) {
    runtime()
        .compiled
        .lock()
        .expect("cache lock")
        .insert(sha, pre);
}

/// Whether the component can run jobs.
pub fn runs_jobs(pre: &AddonPre<Ctx>) -> bool {
    pre.instance_pre()
        .component()
        .get_export_index(None, RUN_JOB)
        .is_some()
}

/// What the store holds for one call.
pub struct Ctx {
    wasi: WasiCtx,
    table: ResourceTable,
    limits: StoreLimits,
    caller: Option<Caller>,
    logs: Vec<(Level, String)>,
    addon_id: Uuid,
    slug: String,
    hosts: Vec<String>,
    quota_bytes: i64,
    /// `storage.append_only` from its manifest.
    append_only: Vec<String>,
    db: PgPool,
    state: AppState,
    who: Who,
    rt: tokio::runtime::Handle,
    /// When the call's time runs out: host calls are cut off here.
    deadline: tokio::time::Instant,
}

/// What a host call returns when the call's time ran out while it waited.
const TIME_UP: &str = "Sovrel stopped this host call: the add-on's time ran out";

impl WasiView for Ctx {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl sovrel::addon::types::Host for Ctx {}

impl sovrel::addon::org::Host for Ctx {
    fn characters(&mut self, account_id: String) -> Result<Vec<OrgCharacter>, String> {
        let (state, who) = (&self.state, &self.who);
        self.block(async { org::characters(state, who, &account_id).await })
    }

    fn members(&mut self) -> Result<Vec<OrgMember>, String> {
        let (state, who) = (&self.state, &self.who);
        self.block(async { org::members(state, who).await })
    }

    fn groups(&mut self) -> Result<Vec<OrgSlugged>, String> {
        let (state, who) = (&self.state, &self.who);
        self.block(async { org::groups(state, who).await })
    }

    fn states(&mut self) -> Result<Vec<OrgSlugged>, String> {
        let (state, who) = (&self.state, &self.who);
        self.block(async { org::states(state, who).await })
    }

    fn esi_token(&mut self, character_id: i64) -> Result<OrgEsiToken, String> {
        let (state, who) = (&self.state, &self.who);
        self.block(async { org::esi_token(state, who, character_id).await })
    }

    fn discord_send(&mut self, text: String) -> Result<(), String> {
        let (state, who) = (&self.state, &self.who);
        self.block(async { org::discord_send(state, who, &text).await })
    }

    fn pages(&mut self) -> Result<Vec<OrgPage>, String> {
        let (state, who) = (&self.state, &self.who);
        self.block(async { org::pages(state, who).await })
    }

    fn page_roles(&mut self, account_id: String) -> Result<OrgPageRoles, String> {
        let (state, who) = (&self.state, &self.who);
        self.block(async { org::page_roles(state, who, &account_id).await })
    }
}

impl sovrel::addon::fleets::Host for Ctx {
    fn list_fleets(&mut self, since: i64, cursor: Option<String>) -> Result<FleetList, String> {
        let (state, who) = (&self.state, &self.who);
        self.block(async { super::fleets::list(&state.db, who, since, cursor).await })
    }

    fn paps(&mut self, fleet_id: String) -> Result<Vec<Pap>, String> {
        let (state, who) = (&self.state, &self.who);
        self.block(async { super::fleets::paps(&state.db, who, &fleet_id).await })
    }
}

impl sovrel::addon::structures::Host for Ctx {
    fn list_structures(&mut self) -> Result<Vec<Structure>, String> {
        let (state, who) = (&self.state, &self.who);
        self.block(async { super::structures::list(&state.db, who).await })
    }
}

impl sovrel::addon::net::Host for Ctx {
    fn fetch(&mut self, req: HttpRequest) -> Result<HttpResponse, String> {
        let (id, slug, hosts) = (self.addon_id, self.slug.clone(), self.hosts.clone());
        let limiter = &self.state.esi_limiter;
        self.block(async move { super::net::fetch(id, &slug, &hosts, limiter, req).await })
    }
}

impl sovrel::addon::host::Host for Ctx {
    fn get_caller(&mut self) -> Option<Caller> {
        self.caller.clone()
    }

    fn log(&mut self, level: Level, line: String) {
        if self.logs.len() < MAX_LOG_LINES {
            let line: String = line.chars().take(MAX_LOG_LINE).collect();
            self.logs.push((level, line));
        } else if self.logs.len() == MAX_LOG_LINES {
            self.logs.push((
                Level::Warn,
                format!("More than {MAX_LOG_LINES} lines in one call; the rest were dropped"),
            ));
        }
    }

    fn audit(&mut self, action: String, target: String, detail: String) -> Result<(), String> {
        let (state, who) = (&self.state, &self.who);
        self.block(async { super::usage::audit(state, who, &action, &target, &detail).await })
    }
}

fn check_key(key: &str) -> Result<(), String> {
    if key.is_empty() || key.len() > MAX_KEY {
        return Err(format!("Keys must be 1 to {MAX_KEY} bytes"));
    }
    Ok(())
}

impl Ctx {
    /// Runs a host call to the end of the call's time. The epoch deadline stops only the
    /// add-on's own code, so without this one slow `fetch` could hold a request well past it.
    fn block<T>(&self, f: impl Future<Output = Result<T, String>>) -> Result<T, String> {
        let deadline = self.deadline;
        self.rt.block_on(async move {
            tokio::time::timeout_at(deadline, f)
                .await
                .unwrap_or_else(|_| Err(TIME_UP.to_string()))
        })
    }

    /// Applies writes in one transaction, inside the quota, when every check holds; false
    /// when one didn't (nothing is written). The add-on's row is locked first, so two calls
    /// can't both slip under the quota or both pass the same check.
    fn write(&self, checks: Vec<Check>, ops: Vec<Op>) -> Result<bool, String> {
        check_ops(&self.append_only, &checks, &ops)?;
        let (db, id, quota) = (self.db.clone(), self.addon_id, self.quota_bytes);
        let append_only = self.append_only.clone();
        self.block(async move { apply(&db, id, quota, &append_only, checks, ops).await })
    }
}

/// The transaction behind every write: checks, then operations, then the quota.
pub(crate) async fn apply(
    db: &PgPool,
    id: Uuid,
    quota: i64,
    append_only: &[String],
    checks: Vec<Check>,
    ops: Vec<Op>,
) -> Result<bool, String> {
    let err = |_: sqlx::Error| "Storage isn't available right now".to_string();
    let mut tx = db.begin().await.map_err(err)?;
    sqlx::query("SELECT 1 FROM addons WHERE id = $1 FOR UPDATE")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(err)?;
    for check in checks {
        let (key, want) = match check {
            Check::Equals((k, v)) => (k, Some(v)),
            Check::Absent(k) => (k, None),
        };
        let have: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT value FROM addon_kv WHERE addon_id = $1 AND key = $2")
                .bind(id)
                .bind(&key)
                .fetch_optional(&mut *tx)
                .await
                .map_err(err)?;
        if have != want {
            return Ok(false);
        }
    }
    for op in ops {
        match op {
            Op::Set((k, v)) if is_append_only(append_only, &k) => {
                let kept: Option<Vec<u8>> = sqlx::query_scalar(
                    "WITH added AS (
                             INSERT INTO addon_kv (addon_id, key, value) VALUES ($1, $2, $3)
                             ON CONFLICT (addon_id, key) DO NOTHING RETURNING 1
                         )
                         SELECT value FROM addon_kv
                         WHERE addon_id = $1 AND key = $2 AND NOT EXISTS (SELECT 1 FROM added)",
                )
                .bind(id)
                .bind(&k)
                .bind(&v)
                .fetch_optional(&mut *tx)
                .await
                .map_err(err)?;
                if kept.is_some_and(|old| old != v) {
                    return Err(append_only_error(&k));
                }
            }
            Op::Set((k, v)) => {
                sqlx::query(
                    "INSERT INTO addon_kv (addon_id, key, value) VALUES ($1, $2, $3)
                         ON CONFLICT (addon_id, key)
                         DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
                )
                .bind(id)
                .bind(k)
                .bind(v)
                .execute(&mut *tx)
                .await
                .map_err(err)?;
            }
            Op::Delete(k) => {
                sqlx::query("DELETE FROM addon_kv WHERE addon_id = $1 AND key = $2")
                    .bind(id)
                    .bind(k)
                    .execute(&mut *tx)
                    .await
                    .map_err(err)?;
            }
        }
    }
    let used = usage(&mut *tx, id).await.map_err(err)?;
    if used > quota {
        return Err(format!(
            "Storage is full: this would use {used} of {quota} bytes"
        ));
    }
    tx.commit().await.map_err(err)?;
    Ok(true)
}

fn append_only_error(key: &str) -> String {
    format!(
        "'{key}' is append-only (storage.append_only): it can be added once, never changed or \
         deleted"
    )
}

/// Checks keys, values, sizes and append-only deletes before anything runs. Pure.
pub(crate) fn check_ops(
    append_only: &[String],
    checks: &[Check],
    ops: &[Op],
) -> Result<(), String> {
    if ops.len() > MAX_OPS {
        return Err(format!("At most {MAX_OPS} operations in one batch"));
    }
    if checks.len() > MAX_CHECKS {
        return Err(format!("At most {MAX_CHECKS} checks in one batch"));
    }
    for c in checks {
        match c {
            Check::Equals((k, _)) | Check::Absent(k) => check_key(k)?,
        }
    }
    for op in ops {
        match op {
            Op::Set((k, v)) => {
                check_key(k)?;
                if v.len() > MAX_VALUE {
                    return Err(format!("Values are at most {MAX_VALUE} bytes"));
                }
            }
            Op::Delete(k) => {
                check_key(k)?;
                if is_append_only(append_only, k) {
                    return Err(append_only_error(k));
                }
            }
        }
    }
    Ok(())
}

/// Bytes an add-on stores: keys and values.
pub async fn usage<'e, E: sqlx::PgExecutor<'e>>(db: E, addon: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(octet_length(key) + octet_length(value)), 0)::BIGINT
         FROM addon_kv WHERE addon_id = $1",
    )
    .bind(addon)
    .fetch_one(db)
    .await
}

impl sovrel::addon::kv::Host for Ctx {
    fn get(&mut self, key: String) -> Result<Option<Vec<u8>>, String> {
        check_key(&key)?;
        let db = self.db.clone();
        let id = self.addon_id;
        self.block(async move {
            sqlx::query_scalar("SELECT value FROM addon_kv WHERE addon_id = $1 AND key = $2")
                .bind(id)
                .bind(key)
                .fetch_optional(&db)
                .await
                .map_err(|_| "Storage isn't available right now".to_string())
        })
    }

    fn set(&mut self, key: String, value: Vec<u8>) -> Result<(), String> {
        self.write(Vec::new(), vec![Op::Set((key, value))])
            .map(drop)
    }

    fn delete(&mut self, key: String) -> Result<(), String> {
        self.write(Vec::new(), vec![Op::Delete(key)]).map(drop)
    }

    fn list_keys(
        &mut self,
        prefix: String,
        after: Option<String>,
        limit: u32,
    ) -> Result<Vec<String>, String> {
        let db = self.db.clone();
        let id = self.addon_id;
        let limit = i64::from(limit.clamp(1, MAX_LIST));
        self.block(async move {
            sqlx::query_scalar(
                "SELECT key FROM addon_kv
                 WHERE addon_id = $1 AND starts_with(key, $2) AND ($3::TEXT IS NULL OR key > $3)
                 ORDER BY key COLLATE \"C\" LIMIT $4",
            )
            .bind(id)
            .bind(prefix)
            .bind(after)
            .bind(limit)
            .fetch_all(&db)
            .await
            .map_err(|_| "Storage isn't available right now".to_string())
        })
    }

    fn batch(&mut self, ops: Vec<Op>) -> Result<(), String> {
        self.write(Vec::new(), ops).map(drop)
    }

    fn batch_if(&mut self, checks: Vec<Check>, ops: Vec<Op>) -> Result<bool, String> {
        self.write(checks, ops)
    }
}

/// One add-on, ready to call.
pub struct Target {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    /// `[sovrel]` from its manifest: what it may read.
    pub reads: Reads,
    pub wasm_sha256: [u8; 32],
    pub quota_mb: u32,
    /// `network.hosts` from its manifest.
    pub hosts: Vec<String>,
    /// `storage.append_only` from its manifest.
    pub append_only: Vec<String>,
}

#[derive(Debug)]
pub enum CallError {
    /// Too many calls at once.
    Busy,
    /// Ran past its time.
    TimedOut,
    /// Trapped, ran out of memory, or couldn't start.
    Failed(String),
}

/// Calls the add-on's `handle-request`. Log lines (its own, and Sovrel's note when the call
/// fails) are written to its log.
pub async fn handle(
    state: &AppState,
    target: &Target,
    caller: Caller,
    request: Request,
) -> Result<Response, CallError> {
    match invoke(state, target, Work::Request(caller, request)).await? {
        Done::Response(r) => Ok(r),
        Done::Job(_) => unreachable!("a request answers with a response"),
    }
}

/// Runs one of the add-on's jobs: `Ok(Err(..))` is the job's own error.
pub async fn run_job(
    state: &AppState,
    target: &Target,
    name: String,
) -> Result<Result<(), String>, CallError> {
    match invoke(state, target, Work::Job(name)).await? {
        Done::Job(r) => Ok(r),
        Done::Response(_) => unreachable!("a job answers with its result"),
    }
}

enum Work {
    Request(Caller, Request),
    Job(String),
}

enum Done {
    Response(Response),
    Job(Result<(), String>),
}

async fn invoke(state: &AppState, target: &Target, work: Work) -> Result<Done, CallError> {
    let db = &state.db;
    let slot = {
        let mut slots = runtime().slots.lock().expect("slot lock");
        slots
            .entry(target.id)
            .or_insert_with(|| Arc::new(Semaphore::new(CONCURRENCY)))
            .clone()
    };
    let _permit = tokio::time::timeout(QUEUE_WAIT, slot.acquire_owned())
        .await
        .map_err(|_| CallError::Busy)?
        .map_err(|_| CallError::Busy)?;

    let pre = runtime()
        .compiled
        .lock()
        .expect("cache lock")
        .get(&target.wasm_sha256)
        .cloned();
    let pre = match pre {
        Some(p) => p,
        None => {
            let wasm: Vec<u8> = sqlx::query_scalar(
                "SELECT wasm FROM addon_packages WHERE addon_id = $1 AND sha256 = $2",
            )
            .bind(target.id)
            .bind(&target.wasm_sha256[..])
            .fetch_one(db)
            .await
            .map_err(|e| CallError::Failed(format!("The add-on's code wasn't found: {e}")))?;
            let sha = target.wasm_sha256;
            tokio::task::spawn_blocking(move || prepare(&wasm, sha))
                .await
                .map_err(|e| CallError::Failed(e.to_string()))?
                .map_err(CallError::Failed)?
        }
    };

    let ctx = Ctx {
        wasi: sealed_wasi(),
        table: ResourceTable::new(),
        limits: StoreLimitsBuilder::new()
            .memory_size(MEMORY_BYTES)
            .instances(32)
            .tables(64)
            .memories(32)
            .table_elements(100_000)
            .trap_on_grow_failure(true)
            .build(),
        caller: match &work {
            Work::Request(c, _) => Some(c.clone()),
            Work::Job(_) => None,
        },
        logs: Vec::new(),
        addon_id: target.id,
        slug: target.slug.clone(),
        hosts: target.hosts.clone(),
        quota_bytes: i64::from(target.quota_mb) * 1024 * 1024,
        append_only: target.append_only.clone(),
        db: db.clone(),
        state: state.clone(),
        who: Who {
            addon_id: target.id,
            slug: target.slug.clone(),
            name: target.name.clone(),
            reads: target.reads.clone(),
            caller: match &work {
                Work::Request(c, _) => c.account_id.parse().ok(),
                Work::Job(_) => None,
            },
        },
        rt: tokio::runtime::Handle::current(),
        deadline: tokio::time::Instant::now(),
    };
    let engine = runtime().engine.clone();
    let seconds = match work {
        Work::Request(..) => REQUEST_SECONDS,
        Work::Job(_) => JOB_SECONDS,
    };
    let (result, mut logs) = tokio::task::spawn_blocking(move || {
        let mut ctx = ctx;
        ctx.deadline = tokio::time::Instant::now() + Duration::from_secs(seconds);
        let mut store = Store::new(&engine, ctx);
        store.limiter(|c| &mut c.limits);
        store.set_epoch_deadline(seconds * 1000 / TICK.as_millis() as u64);
        store.epoch_deadline_trap();
        let result = match work {
            Work::Request(_, request) => pre
                .instantiate(&mut store)
                .and_then(|addon| addon.call_handle_request(&mut store, &request))
                .map(Done::Response),
            Work::Job(name) => pre
                .instance_pre()
                .instantiate(&mut store)
                .and_then(|instance| {
                    instance.get_typed_func::<(&str,), (Result<(), String>,)>(&mut store, RUN_JOB)
                })
                .and_then(|f| f.call(&mut store, (name.as_str(),)))
                .map(|(r,)| Done::Job(r)),
        };
        let logs = std::mem::take(&mut store.data_mut().logs);
        (result, logs)
    })
    .await
    .map_err(|e| CallError::Failed(e.to_string()))?;

    let what = if seconds == JOB_SECONDS {
        "job"
    } else {
        "request"
    };
    let outcome = result.map_err(|e| {
        if e.downcast_ref::<wasmtime::Trap>() == Some(&wasmtime::Trap::Interrupt) {
            CallError::TimedOut
        } else {
            // The root cause ("memory growth failure", "unreachable") without the backtrace.
            CallError::Failed(e.root_cause().to_string())
        }
    });
    match &outcome {
        Err(CallError::TimedOut) => logs.push((
            Level::Error,
            format!("Sovrel stopped a {what} that ran longer than {seconds} seconds"),
        )),
        Err(CallError::Failed(why)) => logs.push((
            Level::Error,
            format!(
                "Sovrel stopped a {what}: {}",
                why.chars().take(500).collect::<String>()
            ),
        )),
        _ => {}
    }
    write_logs(db, target.id, &logs).await;
    outcome
}

fn sealed_wasi() -> WasiCtx {
    let mut b = WasiCtxBuilder::new();
    b.allow_tcp(false)
        .allow_udp(false)
        .allow_ip_name_lookup(false)
        .socket_addr_check(|_, _| Box::pin(async { false }));
    b.build()
}

pub fn level_name(l: Level) -> &'static str {
    match l {
        Level::Debug => "debug",
        Level::Info => "info",
        Level::Warn => "warn",
        Level::Error => "error",
    }
}

/// Appends log lines and trims to the last [`LOG_KEEP`]. Failures are only traced: a log must
/// never break the request.
pub async fn write_logs(db: &PgPool, addon: Uuid, lines: &[(Level, String)]) {
    if lines.is_empty() {
        return;
    }
    let levels: Vec<&str> = lines.iter().map(|(l, _)| level_name(*l)).collect();
    let texts: Vec<&str> = lines.iter().map(|(_, t)| t.as_str()).collect();
    let res = sqlx::query(
        "WITH added AS (
             INSERT INTO addon_logs (addon_id, level, line)
             SELECT $1, l, t FROM UNNEST($2::TEXT[], $3::TEXT[]) WITH ORDINALITY AS x(l, t, n)
             ORDER BY n
         )
         DELETE FROM addon_logs WHERE addon_id = $1 AND id <= (
             SELECT id FROM addon_logs WHERE addon_id = $1 ORDER BY id DESC OFFSET $4 LIMIT 1
         )",
    )
    .bind(addon)
    .bind(&levels)
    .bind(&texts)
    .bind(LOG_KEEP - lines.len() as i64)
    .execute(db)
    .await;
    if let Err(e) = res {
        tracing::warn!(error = %e, %addon, "Add-on log lines weren't saved");
    }
}

/// Forgets compiled code that no add-on uses (after an update or uninstall).
pub fn forget(sha: &[u8; 32]) {
    runtime().compiled.lock().expect("cache lock").remove(sha);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A module that adds, spins forever, reads outside its memory and recurses without end.
    fn misbehaving_module() -> Vec<u8> {
        use wasm_encoder::{
            BlockType, CodeSection, ExportKind, ExportSection, Function, FunctionSection,
            Instruction as I, MemArg, MemorySection, MemoryType, Module, TypeSection, ValType,
        };
        let mut types = TypeSection::new();
        types
            .ty()
            .function([ValType::I32, ValType::I32], [ValType::I32]); // 0: add
        types.ty().function([], []); // 1: spin
        types.ty().function([], [ValType::I32]); // 2: oob
        types.ty().function([ValType::I32], [ValType::I32]); // 3: deep
        let mut funcs = FunctionSection::new();
        for t in 0..4 {
            funcs.function(t);
        }
        let mut memory = MemorySection::new();
        memory.memory(MemoryType {
            minimum: 1,
            maximum: Some(1),
            memory64: false,
            shared: false,
            page_size_log2: None,
        });
        let mut exports = ExportSection::new();
        for (i, name) in ["add", "spin", "oob", "deep"].into_iter().enumerate() {
            exports.export(name, ExportKind::Func, i as u32);
        }
        let mut code = CodeSection::new();
        let body = |ins: &[I]| {
            let mut f = Function::new([]);
            for i in ins {
                f.instruction(i);
            }
            f.instruction(&I::End);
            f
        };
        code.function(&body(&[I::LocalGet(0), I::LocalGet(1), I::I32Add]));
        code.function(&body(&[I::Loop(BlockType::Empty), I::Br(0), I::End]));
        code.function(&body(&[
            I::I32Const(0x7fff_fff0),
            I::I32Load(MemArg {
                offset: 0,
                align: 2,
                target: wasm_encoder::MemArgTarget::Memory(0),
                ordering: None,
            }),
        ]));
        code.function(&body(&[
            I::LocalGet(0),
            I::Call(3),
            I::I32Const(1),
            I::I32Add,
        ]));
        let mut m = Module::new();
        m.section(&types)
            .section(&funcs)
            .section(&memory)
            .section(&exports)
            .section(&code);
        m.finish()
    }

    /// The add-on engine contains code that misbehaves, on every platform Sovrel ships for
    /// (Windows traps through its own exception handling): a runaway loop meets the deadline,
    /// a stray read and unbounded recursion trap, and the engine keeps working.
    #[test]
    fn the_engine_contains_misbehaving_code() {
        let engine = &runtime().engine;
        let module = wasmtime::Module::new(engine, misbehaving_module()).expect("valid module");
        let fresh = || {
            let mut store = Store::new(engine, ());
            store.set_epoch_deadline(5); // half a second at TICK
            store.epoch_deadline_trap();
            let instance = wasmtime::Instance::new(&mut store, &module, &[]).expect("instantiates");
            (store, instance)
        };
        let trap = |e: wasmtime::Error| *e.downcast_ref::<wasmtime::Trap>().expect("a trap");

        let (mut s, i) = fresh();
        let add = i.get_typed_func::<(i32, i32), i32>(&mut s, "add").unwrap();
        assert_eq!(add.call(&mut s, (2, 40)).unwrap(), 42);

        let (mut s, i) = fresh();
        let spin = i.get_typed_func::<(), ()>(&mut s, "spin").unwrap();
        let started = std::time::Instant::now();
        assert_eq!(
            trap(spin.call(&mut s, ()).unwrap_err()),
            wasmtime::Trap::Interrupt
        );
        assert!(started.elapsed() < std::time::Duration::from_secs(10));

        let (mut s, i) = fresh();
        let oob = i.get_typed_func::<(), i32>(&mut s, "oob").unwrap();
        assert_eq!(
            trap(oob.call(&mut s, ()).unwrap_err()),
            wasmtime::Trap::MemoryOutOfBounds
        );

        let (mut s, i) = fresh();
        let deep = i.get_typed_func::<i32, i32>(&mut s, "deep").unwrap();
        assert_eq!(
            trap(deep.call(&mut s, 1).unwrap_err()),
            wasmtime::Trap::StackOverflow
        );

        let (mut s, i) = fresh();
        let add = i.get_typed_func::<(i32, i32), i32>(&mut s, "add").unwrap();
        assert_eq!(add.call(&mut s, (1, 1)).unwrap(), 2);
    }

    /// Real add-ons, built for `wasm32-wasip2`, compile and link against Sovrel's interface.
    /// Runs when `SOVREL_TEST_ADDON_WASM` lists files, separated like `PATH` (CI's Windows job
    /// builds the ones in `addons/` and the starter). All of them have jobs.
    #[test]
    fn real_addons_compile_and_link() {
        let Some(list) = std::env::var_os("SOVREL_TEST_ADDON_WASM") else {
            eprintln!("SOVREL_TEST_ADDON_WASM not set; skipping");
            return;
        };
        for path in std::env::split_paths(&list) {
            let wasm = std::fs::read(&path).expect("read the add-on");
            let pre = compile(&wasm).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert!(runs_jobs(&pre), "{} has jobs", path.display());
            eprintln!("{} compiles and links", path.display());
        }
    }

    #[test]
    fn append_only_keys_cant_be_deleted_and_batches_have_limits() {
        let ao = vec!["ledger/".to_string()];
        let del = |k: &str| Op::Delete(k.to_string());
        assert!(check_ops(&ao, &[], &[del("ledger/1")]).is_err());
        assert!(check_ops(&ao, &[], &[del("bal/1")]).is_ok());
        assert!(check_ops(&[], &[], &[del("ledger/1")]).is_ok());
        let many: Vec<Op> = (0..=MAX_OPS).map(|i| del(&format!("k{i}"))).collect();
        assert!(check_ops(&ao, &[], &many).is_err());
        let checks: Vec<Check> = (0..=MAX_CHECKS)
            .map(|i| Check::Absent(format!("k{i}")))
            .collect();
        assert!(check_ops(&ao, &checks, &[]).is_err());
        assert!(check_ops(&ao, &[Check::Absent(String::new())], &[]).is_err());
    }
}
