// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The add-on's API, at `/api/v1/addons/fleet-rewards/...`, for its store front page.
//!
//! Pilots:
//! - `GET /me`: the pilot's programs with balances and rights, and pages they could start one for
//! - `GET /p/{page}/store`, `POST /p/{page}/orders`, `GET /p/{page}/orders/mine`
//! - `POST /p/{page}/orders/{code}/cancel`
//! - `GET /p/{page}/wallet?before=`, `GET /p/{page}/members?q=`
//! - `POST /p/{page}/transfers`, `POST /p/{page}/transfers/{id}/cancel`
//!
//! Officers (see `rights.rs`):
//! - `GET /p/{page}/settings`, `PUT /p/{page}` (start or change a program) — manage
//! - `GET /p/{page}/items`, `POST /p/{page}/items` — manage
//! - `POST /p/{page}/grants` — manage
//! - `GET /p/{page}/export?after=` — manage
//! - `GET /p/{page}/queue`, `POST /p/{page}/orders/{code}/{claim|unclaim|deliver|reject}` — fulfil
//! - `GET /p/{page}/transfer-queue`, `POST /p/{page}/transfers/{id}/{approve|reject}` — transfers
//! - `GET /p/{page}/stats` — any officer
//! - `GET /types?q=`, `GET /price/{type}` — the item form's EVE type lookup and Jita guide

use crate::env::{Caller, Env, Page};
use crate::model::*;
use crate::rights::{self, Rights};
use crate::shop::{self, ItemInput, Step};
use crate::store::{self, Move};
use crate::transfers::{self, Ask, Outcome};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub struct Answer {
    pub status: u16,
    pub body: Value,
}

fn ok(body: Value) -> Result<Answer, Answer> {
    Ok(Answer { status: 200, body })
}

fn fail(status: u16, msg: impl Into<String>) -> Answer {
    Answer {
        status,
        body: json!({ "error": msg.into() }),
    }
}

/// A host or validation error is shown to the pilot as it is.
fn bad(e: String) -> Answer {
    fail(400, e)
}

fn parse<T: for<'de> Deserialize<'de>>(body: &[u8]) -> Result<T, Answer> {
    serde_json::from_slice(body).map_err(|e| fail(400, format!("Couldn't read the request: {e}")))
}

fn query(q: &str, name: &str) -> Option<String> {
    q.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == name).then(|| decode(v))
    })
}

/// `%xx` and `+` in a query value.
fn decode(v: &str) -> String {
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let b = v.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => match (hex(b[i + 1]), hex(b[i + 2])) {
                (Some(h), Some(l)) => {
                    out.push(h * 16 + l);
                    i += 2;
                }
                _ => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn handle<E: Env>(
    env: &mut E,
    caller: &Caller,
    method: &str,
    path: &str,
    q: &str,
    body: &[u8],
) -> Answer {
    route(env, caller, method, path, q, body).unwrap_or_else(|a| a)
}

fn route<E: Env>(
    env: &mut E,
    c: &Caller,
    method: &str,
    path: &str,
    q: &str,
    body: &[u8],
) -> Result<Answer, Answer> {
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    match (method, parts.as_slice()) {
        ("GET", ["me"]) => me(env, c),
        ("GET", ["types"]) => types(env, c, &query(q, "q").unwrap_or_default()),
        ("GET", ["price", t]) => price(env, c, t),
        ("PUT", ["p", page]) => save_program(env, c, page, body),
        ("GET", ["p", page, rest @ ..]) => {
            let (p, r) = program(env, c, page)?;
            match rest {
                ["store"] => store_view(env, c, &p, &r),
                ["orders", "mine"] => {
                    need(r.member || has_balance(env, &p, c).map_err(bad)?, || {
                        ok(
                            json!({ "orders": shop::mine(env, &c.account, &p.page, 100).map_err(bad)? }),
                        )
                    })
                }
                ["wallet"] => wallet(env, c, &p, &r, query(q, "before")),
                ["members"] => need(r.member, || {
                    members(env, c, &p, &query(q, "q").unwrap_or_default())
                }),
                ["settings"] => need(r.manage, || settings(env, &p)),
                ["items"] => need(r.manage, || all_items(env, &p)),
                ["export"] => need(r.manage, || export(env, &p, query(q, "after"))),
                ["queue"] => need(r.fulfil, || {
                    ok(json!({ "orders": shop::queue(env, &p.page).map_err(bad)? }))
                }),
                ["transfer-queue"] => need(r.transfers, || {
                    ok(json!({ "transfers": transfers::queue(env, &p.page).map_err(bad)? }))
                }),
                ["stats"] => need(r.officer(), || stats(env, &p)),
                _ => Err(fail(404, "Not found")),
            }
        }
        ("POST", ["p", page, rest @ ..]) => {
            let (p, r) = program(env, c, page)?;
            match rest {
                ["orders"] => {
                    let b: OrderIn = parse(body)?;
                    need(r.member && p.enabled, || {
                        ok(json!({ "order": shop::order(env, &p, c, &b.item).map_err(bad)? }))
                    })
                }
                ["orders", code, action] => {
                    let ok_right = if *action == "cancel" { true } else { r.fulfil };
                    let reason = parse::<ReasonIn>(body)
                        .ok()
                        .map(|b| b.reason)
                        .unwrap_or_default();
                    need(ok_right, || {
                        let s = match *action {
                            "cancel" => Step::Cancel(c),
                            "claim" => Step::Claim(c),
                            "unclaim" => Step::Unclaim(c),
                            "deliver" => Step::Deliver(c),
                            "reject" => Step::Reject(c, reason),
                            _ => return Err(fail(404, "Not found")),
                        };
                        ok(json!({ "order": shop::step(env, &p.page, code, s).map_err(bad)? }))
                    })
                }
                ["items"] => {
                    let b: ItemInput = parse(body)?;
                    need(r.manage, || {
                        let item = shop::save_item(env, &p, b).map_err(bad)?;
                        env.audit("item_save", &item.id, json!({ "program": p.page, "name": item.name, "price": item.price, "visible": item.visible }));
                        ok(json!({ "item": item }))
                    })
                }
                ["grants"] => {
                    let b: GrantIn = parse(body)?;
                    need(r.manage, || grant(env, c, &p, b))
                }
                ["transfers"] => {
                    let b: TransferIn = parse(body)?;
                    need(r.member && p.enabled, || send(env, c, &p, b))
                }
                ["transfers", id, action] => {
                    let reason = parse::<ReasonIn>(body)
                        .ok()
                        .map(|b| b.reason)
                        .unwrap_or_default();
                    let allowed = if *action == "cancel" {
                        true
                    } else {
                        r.transfers
                    };
                    need(allowed, || {
                        let how = match *action {
                            "cancel" => Outcome::Cancel(c),
                            "approve" => Outcome::Approve(c),
                            "reject" => Outcome::Reject(c, reason),
                            _ => return Err(fail(404, "Not found")),
                        };
                        ok(
                            json!({ "transfer": transfers::finish(env, &p.page, id, how).map_err(bad)? }),
                        )
                    })
                }
                _ => Err(fail(404, "Not found")),
            }
        }
        _ => Err(fail(404, "Not found")),
    }
}

fn need(allowed: bool, f: impl FnOnce() -> Result<Answer, Answer>) -> Result<Answer, Answer> {
    if allowed {
        f()
    } else {
        Err(fail(403, "You can't do that in this program"))
    }
}

#[derive(Deserialize)]
struct OrderIn {
    item: String,
}

#[derive(Deserialize, Default)]
struct ReasonIn {
    #[serde(default)]
    reason: String,
}

#[derive(Deserialize)]
struct GrantIn {
    account: String,
    amount: i64,
    #[serde(default)]
    kind: String,
    reason: String,
}

#[derive(Deserialize)]
struct TransferIn {
    to: String,
    amount: i64,
    #[serde(default)]
    note: String,
}

fn load<E: Env>(env: &E, page: &str) -> Result<Option<Program>, Answer> {
    if page.is_empty() || page.contains('/') || page.len() > 64 {
        return Err(fail(404, "No such program"));
    }
    store::read(env, &format!("program/{page}")).map_err(bad)
}

/// A program and the caller's rights in it. A program the caller has nothing to do with is
/// answered as missing, so its existence doesn't leak.
fn program<E: Env>(env: &E, c: &Caller, page: &str) -> Result<(Program, Rights), Answer> {
    let p = load(env, page)?.ok_or_else(|| fail(404, "No such program"))?;
    let roles = env.roles(&c.account).unwrap_or_default();
    let r = rights::of(c, &roles, &p.page, &p.page_kind);
    if !r.member && !r.officer() && !has_balance(env, &p, c).map_err(bad)? {
        return Err(fail(404, "No such program"));
    }
    Ok((p, r))
}

fn has_balance<E: Env>(env: &E, p: &Program, c: &Caller) -> Result<bool, String> {
    Ok(env.get(&bal_key(&p.page, &c.account))?.is_some())
}

fn balance<E: Env>(env: &E, page: &str, account: &str) -> Result<Balance, Answer> {
    Ok(store::read(env, &bal_key(page, account))
        .map_err(bad)?
        .unwrap_or_default())
}

fn summary(p: &Program) -> Value {
    json!({
        "page": p.page,
        "name": p.page_name,
        "kind": p.page_kind,
        "enabled": p.enabled,
        "categories": p.categories,
        "transfer_cap": p.transfer_cap,
    })
}

fn me<E: Env>(env: &mut E, c: &Caller) -> Result<Answer, Answer> {
    let roles = env.roles(&c.account).unwrap_or_default();
    let mut list = Vec::new();
    let programs = crate::earn::programs(env).map_err(bad)?;
    for p in &programs {
        let r = rights::of(c, &roles, &p.page, &p.page_kind);
        let has = has_balance(env, p, c).map_err(bad)?;
        if !r.member && !r.officer() && !has {
            continue;
        }
        let b = balance(env, &p.page, &c.account)?;
        let mut s = summary(p);
        s["balance"] = json!(b.coins);
        s["held"] = json!(b.held);
        s["frozen"] = json!(!r.member);
        s["rights"] = json!(r);
        list.push(s);
    }
    // Pages the caller could start a program for.
    let mut start = Vec::new();
    let pages = env.pages().map_err(bad)?;
    for page in &pages {
        if programs.iter().any(|p| p.page == page.id) {
            continue;
        }
        if rights::of(c, &roles, &page.id, &page.kind).manage {
            start.push(json!({ "page": page.id, "name": page.name, "kind": page.kind }));
        }
    }
    ok(json!({
        "me": { "account": c.account, "name": c.name, "character_id": c.character_id },
        "programs": list,
        "can_start": start,
    }))
}

#[derive(Deserialize)]
struct ProgramIn {
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    rates: Option<BTreeMap<String, u32>>,
    #[serde(default)]
    hold_hours: Option<u32>,
    #[serde(default)]
    min_pilots: Option<u32>,
    #[serde(default)]
    transfer_cap: Option<i64>,
    #[serde(default)]
    categories: Option<Vec<String>>,
    /// Unix seconds; only when the program is started.
    #[serde(default)]
    backfill_from: Option<i64>,
}

fn save_program<E: Env>(
    env: &mut E,
    c: &Caller,
    page: &str,
    body: &[u8],
) -> Result<Answer, Answer> {
    let b: ProgramIn = parse(body)?;
    let existing = load(env, page)?;
    let pages = env.pages().map_err(bad)?;
    let info: &Page = pages
        .iter()
        .find(|p| p.id == page)
        .ok_or_else(|| fail(404, "No such page"))?;
    let roles = env.roles(&c.account).unwrap_or_default();
    if !rights::of(c, &roles, &info.id, &info.kind).manage {
        return Err(fail(403, "You can't run a program for this page"));
    }
    let now = env.now();
    let mut p = existing.clone().unwrap_or_else(|| Program {
        page: info.id.clone(),
        page_name: info.name.clone(),
        page_kind: info.kind.clone(),
        enabled: true,
        created_at: now,
        created_by: c.account.clone(),
        rates: vec![Rates {
            from: 0,
            per_kind: KINDS.iter().map(|k| (k.to_string(), 1)).collect(),
        }],
        hold_hours: 24,
        min_pilots: 0,
        backfill_from: now - BACKFILL_DAYS * DAY,
        transfer_cap: DEFAULT_TRANSFER_CAP,
        categories: vec![
            "Ships".into(),
            "Doctrine fits".into(),
            "Modules".into(),
            "Other".into(),
        ],
    });
    p.page_name = info.name.clone();
    if let Some(e) = b.enabled {
        p.enabled = e;
    }
    if let Some(rates) = b.rates {
        if let Some((k, _)) = rates.iter().find(|(k, _)| !KINDS.contains(&k.as_str())) {
            return Err(fail(400, format!("'{k}' isn't a fleet type")));
        }
        if rates.values().any(|v| *v > MAX_RATE) {
            return Err(fail(
                400,
                format!("A fleet type pays at most {MAX_RATE} coins"),
            ));
        }
        let mut full = p.current_rates();
        full.extend(rates);
        if p.rates.last().map(|r| &r.per_kind) != Some(&full) {
            // New rates apply to fleets that end from now on.
            p.rates.push(Rates {
                from: if existing.is_some() { now } else { 0 },
                per_kind: full,
            });
            if existing.is_none() {
                p.rates.drain(..p.rates.len() - 1);
            }
        }
    }
    if let Some(h) = b.hold_hours {
        if h > 24 * 14 {
            return Err(fail(400, "The hold is at most 14 days"));
        }
        p.hold_hours = h;
    }
    if let Some(m) = b.min_pilots {
        if m > 1000 {
            return Err(fail(400, "The minimum is at most 1,000 pilots"));
        }
        p.min_pilots = m;
    }
    if let Some(cap) = b.transfer_cap {
        if !(1..=MAX_TRANSFER_CAP).contains(&cap) {
            return Err(fail(
                400,
                format!("The transfer cap must be 1 to {MAX_TRANSFER_CAP} coins"),
            ));
        }
        p.transfer_cap = cap;
    }
    if let Some(cats) = b.categories {
        let cats: Vec<String> = cats
            .into_iter()
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty())
            .collect();
        if cats.len() > 20 || cats.iter().any(|c| c.chars().count() > 40) {
            return Err(fail(400, "At most 20 categories of up to 40 characters"));
        }
        p.categories = cats;
    }
    if let Some(from) = b.backfill_from {
        if existing.is_some() {
            return Err(fail(400, "The backfill date is set when a program starts"));
        }
        // Not before what Sovrel still keeps, and not in the future.
        p.backfill_from = from.clamp(now - 365 * DAY, now);
    }
    store::write(env, &format!("program/{page}"), &p).map_err(bad)?;
    env.audit(
        if existing.is_some() { "program_change" } else { "program_start" },
        page,
        json!({ "enabled": p.enabled, "rates": p.current_rates(), "hold_hours": p.hold_hours, "min_pilots": p.min_pilots, "transfer_cap": p.transfer_cap }),
    );
    settings(env, &p)
}

fn settings<E: Env>(env: &E, p: &Program) -> Result<Answer, Answer> {
    let scan: Scan = store::read(env, &format!("scan/{}", p.page))
        .map_err(bad)?
        .unwrap_or_default();
    ok(json!({
        "program": summary(p),
        "rates": p.current_rates(),
        "hold_hours": p.hold_hours,
        "min_pilots": p.min_pilots,
        "backfill_from": p.backfill_from,
        "backfill_done": scan.backfill_done,
        "last_run": scan.last_run,
        "created_at": p.created_at,
    }))
}

fn store_view<E: Env>(env: &E, c: &Caller, p: &Program, r: &Rights) -> Result<Answer, Answer> {
    let b = balance(env, &p.page, &c.account)?;
    let mut items = Vec::new();
    for i in shop::items(env, &p.page).map_err(bad)? {
        if !i.visible {
            continue;
        }
        let left = shop::stock(env, &p.page, &i).map_err(bad)?;
        let mut v = json!(i);
        v["left"] = json!(left);
        items.push(v);
    }
    ok(json!({
        "program": summary(p),
        "balance": b.coins,
        "held": b.held,
        "frozen": !r.member,
        "items": items,
    }))
}

fn all_items<E: Env>(env: &E, p: &Program) -> Result<Answer, Answer> {
    let mut items = Vec::new();
    for i in shop::items(env, &p.page).map_err(bad)? {
        let left = shop::stock(env, &p.page, &i).map_err(bad)?;
        let mut v = json!(i);
        v["left"] = json!(left);
        items.push(v);
    }
    ok(json!({ "items": items, "categories": p.categories }))
}

fn wallet<E: Env>(
    env: &E,
    c: &Caller,
    p: &Program,
    r: &Rights,
    before: Option<String>,
) -> Result<Answer, Answer> {
    let b = balance(env, &p.page, &c.account)?;
    let end = before
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(b.seq)
        .min(b.seq);
    let start = end.saturating_sub(50);
    let mut entries = Vec::new();
    for seq in (start..end).rev() {
        if let Some(e) =
            store::read::<Entry, _>(env, &ledger_key(&p.page, &c.account, seq)).map_err(bad)?
        {
            let mut v = json!(e);
            v["seq"] = json!(seq);
            entries.push(v);
        }
    }
    ok(json!({
        "program": summary(p),
        "balance": b.coins,
        "held": b.held,
        "frozen": !r.member,
        "entries": entries,
        "more": if start > 0 { Some(start) } else { None },
        "transfers": transfers::mine(env, &c.account, &p.page, 30).map_err(bad)?,
    }))
}

/// Members of the program a pilot can send coins to, by name.
fn members<E: Env>(env: &E, c: &Caller, p: &Program, q: &str) -> Result<Answer, Answer> {
    let q = q.trim().to_lowercase();
    if q.chars().count() < 2 {
        return ok(json!({ "members": [] }));
    }
    let mut out = Vec::new();
    let mut tried = 0;
    for m in env.members().map_err(bad)? {
        if m.account == c.account {
            continue;
        }
        let Some(name) = &m.name else { continue };
        if !name.to_lowercase().contains(&q) {
            continue;
        }
        tried += 1;
        if tried > 40 || out.len() >= 15 {
            break;
        }
        if env
            .roles(&m.account)
            .map_err(bad)?
            .member_of
            .contains(&p.page)
        {
            out.push(json!({ "account": m.account, "name": name, "character_id": m.character_id }));
        }
    }
    ok(json!({ "members": out }))
}

fn send<E: Env>(env: &mut E, c: &Caller, p: &Program, b: TransferIn) -> Result<Answer, Answer> {
    let to = env
        .roles(&b.to)
        .map_err(|_| fail(400, "That pilot isn't a member of this program"))?;
    if !to.member_of.contains(&p.page) {
        return Err(fail(400, "That pilot isn't a member of this program"));
    }
    let to_name = env
        .members()
        .map_err(bad)?
        .into_iter()
        .find(|m| m.account == b.to)
        .and_then(|m| m.name);
    let t = transfers::request(
        env,
        Ask {
            program: p,
            from: c,
            to: &b.to,
            to_name,
            amount: b.amount,
            note: b.note,
        },
    )
    .map_err(bad)?;
    ok(json!({ "transfer": t }))
}

fn grant<E: Env>(env: &mut E, c: &Caller, p: &Program, b: GrantIn) -> Result<Answer, Answer> {
    if b.account == c.account {
        return Err(fail(403, "Nobody can grant or adjust their own balance"));
    }
    let kind = if b.kind == "adjust" {
        "adjust"
    } else {
        "grant"
    };
    if b.amount == 0 || b.amount.abs() > MAX_GRANT || (kind == "grant" && b.amount < 0) {
        return Err(fail(
            400,
            format!("A grant is 1 to {MAX_GRANT} coins; an adjustment can also take coins away"),
        ));
    }
    let reason = b.reason.trim();
    if reason.is_empty() || reason.chars().count() > 200 {
        return Err(fail(
            400,
            "Give a reason the pilot will see (up to 200 characters)",
        ));
    }
    let member = env
        .roles(&b.account)
        .map(|r| r.member_of.contains(&p.page))
        .unwrap_or(false);
    if !member
        && env
            .get(&bal_key(&p.page, &b.account))
            .map_err(bad)?
            .is_none()
    {
        return Err(fail(400, "That pilot isn't in this program"));
    }
    let now = env.now();
    let mut entry = Entry::new(kind, b.amount, now);
    entry.by = Some(c.account.clone());
    entry.by_name = c.name.clone();
    entry.note = Some(reason.to_string());
    let m = Move {
        page: p.page.clone(),
        account: b.account.clone(),
        coins: b.amount,
        held: 0,
        entry: Some(entry),
        need_coins: false,
    };
    let bal = store::apply(env, &m, |_| Ok(Some((vec![], vec![])))).map_err(bad)?;
    env.audit(
        kind,
        &b.account,
        json!({ "program": p.page, "amount": b.amount, "reason": reason }),
    );
    ok(json!({ "balance": bal.map(|b| b.coins) }))
}

fn stats<E: Env>(env: &E, p: &Program) -> Result<Answer, Answer> {
    let prefix = format!("bal/{}/", p.page);
    let (mut pilots, mut coins, mut held) = (0, 0i64, 0i64);
    for k in store::keys(env, &prefix).map_err(bad)? {
        if let Some(b) = store::read::<Balance, _>(env, &k).map_err(bad)? {
            pilots += 1;
            coins += b.coins;
            held += b.held;
        }
    }
    let items = shop::items(env, &p.page).map_err(bad)?;
    ok(json!({
        "pilots": pilots,
        "coins": coins,
        "held": held,
        "open_orders": shop::queue(env, &p.page).map_err(bad)?.len(),
        "pending_transfers": transfers::queue(env, &p.page).map_err(bad)?.len(),
        "items": items.len(),
        "visible_items": items.iter().filter(|i| i.visible).count(),
    }))
}

/// The ledger, 25 pilots at a time, for the CSV export.
fn export<E: Env>(env: &mut E, p: &Program, after: Option<String>) -> Result<Answer, Answer> {
    let prefix = format!("bal/{}/", p.page);
    let after_key = after.as_ref().map(|a| format!("{prefix}{a}"));
    let keys = env.list(&prefix, after_key.as_deref(), 25).map_err(bad)?;
    let mut rows = Vec::new();
    for k in &keys {
        let account = &k[prefix.len()..];
        let b: Balance = store::read(env, k).map_err(bad)?.unwrap_or_default();
        for seq in 0..b.seq {
            if let Some(e) =
                store::read::<Entry, _>(env, &ledger_key(&p.page, account, seq)).map_err(bad)?
            {
                rows.push(json!({ "account": account, "seq": seq, "entry": e }));
            }
        }
    }
    let next = (keys.len() == 25)
        .then(|| keys.last().map(|k| k[prefix.len()..].to_string()))
        .flatten();
    if after.is_none() {
        env.audit("export", &p.page, json!({}));
    }
    ok(json!({ "rows": rows, "next": next }))
}

/// May the caller manage any program (or start one)? Gate for the EVE lookups.
fn manages_any<E: Env>(env: &E, c: &Caller) -> Result<bool, Answer> {
    let roles = env.roles(&c.account).unwrap_or_default();
    let pages = env.pages().map_err(bad)?;
    Ok(pages
        .iter()
        .any(|p| rights::of(c, &roles, &p.id, &p.kind).manage))
}

const ESI: &str = "https://esi.evetech.net";

/// An EVE type by its exact name.
fn types<E: Env>(env: &E, c: &Caller, q: &str) -> Result<Answer, Answer> {
    if !manages_any(env, c)? {
        return Err(fail(403, "Only program managers look up items"));
    }
    let q = q.trim();
    if q.chars().count() < 3 || q.chars().count() > 100 {
        return ok(json!({ "types": [] }));
    }
    let body = serde_json::to_vec(&[q]).map_err(|e| bad(e.to_string()))?;
    let (status, out) = env
        .fetch("POST", &format!("{ESI}/universe/ids/"), Some(body))
        .map_err(|e| fail(502, format!("EVE didn't answer: {e}")))?;
    if status != 200 {
        return Err(fail(502, format!("EVE answered {status}")));
    }
    #[derive(Deserialize, Default)]
    struct Ids {
        #[serde(default)]
        inventory_types: Vec<Named>,
    }
    #[derive(Deserialize, serde::Serialize)]
    struct Named {
        id: i64,
        name: String,
    }
    let ids: Ids = serde_json::from_slice(&out).unwrap_or_default();
    ok(json!({ "types": ids.inventory_types }))
}

/// The best Jita 4-4 buy order for a type, as a price guide.
fn price<E: Env>(env: &E, c: &Caller, type_id: &str) -> Result<Answer, Answer> {
    if !manages_any(env, c)? {
        return Err(fail(403, "Only program managers look up prices"));
    }
    let t: i64 = type_id.parse().map_err(|_| fail(400, "Not a type id"))?;
    let url = format!("{ESI}/markets/10000002/orders/?order_type=buy&type_id={t}");
    let (status, out) = env
        .fetch("GET", &url, None)
        .map_err(|e| fail(502, format!("EVE didn't answer: {e}")))?;
    if status != 200 {
        return Err(fail(502, format!("EVE answered {status}")));
    }
    #[derive(Deserialize)]
    struct MarketOrder {
        location_id: i64,
        price: f64,
    }
    const JITA_4_4: i64 = 60_003_760;
    let orders: Vec<MarketOrder> = serde_json::from_slice(&out).unwrap_or_default();
    let best = orders
        .iter()
        .filter(|o| o.location_id == JITA_4_4)
        .map(|o| o.price)
        .fold(None, |m: Option<f64>, p| Some(m.map_or(p, |m| m.max(p))));
    ok(json!({ "type_id": t, "jita_buy": best }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_values_are_decoded() {
        assert_eq!(
            query("q=Caracal+Navy%20Issue&x=1", "q").as_deref(),
            Some("Caracal Navy Issue")
        );
        assert_eq!(query("a=1", "q"), None);
        assert_eq!(decode("100%"), "100%");
    }
}
