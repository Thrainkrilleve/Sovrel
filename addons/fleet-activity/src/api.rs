// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The routes the page calls.
//!
//! - `GET /pages`: the boards the caller may open, and what they may do.
//! - `GET /board?page=<id>&period=<month|last-month|30|90>`: one board.
//! - `GET /settings`, `PUT /settings`, `POST /digest`: need `manage`.
//!
//! A pilot opens the boards of pages they are a member of or lead. They see the corporations and
//! their own place. Everyone's names need leading the page, or the manager's setting.

use crate::dates::{DAY, day_of, month_start};
use crate::env::{Caller, Env, Roles};
use crate::settings::{self, Settings};
use crate::{board, digest};
use serde_json::{Value, json};

const MAX_PILOTS: usize = 500;

pub struct Answer {
    pub status: u16,
    pub body: Value,
}

type Refusal = (u16, String);

fn fail(status: u16, message: &str) -> Refusal {
    (status, message.to_string())
}

/// Something Sovrel refused or couldn't do: logged, not shown.
fn broken(env: &dyn Env, e: String) -> Refusal {
    env.log(&e);
    fail(500, "Something went wrong. Try again in a minute.")
}

pub fn handle(
    env: &mut dyn Env,
    caller: &Caller,
    method: &str,
    path: &str,
    query: &str,
    body: &[u8],
) -> Answer {
    let r = match (method, path) {
        ("GET", "/pages") => pages(env, caller),
        ("GET", "/board") => show(env, caller, query),
        ("GET", "/settings") => manager(caller).and_then(|()| get_settings(env)),
        ("PUT", "/settings") => manager(caller).and_then(|()| put_settings(env, body)),
        ("POST", "/digest") => manager(caller).and_then(|()| send_now(env)),
        _ => Err(fail(404, "Not found")),
    };
    match r {
        Ok(body) => Answer { status: 200, body },
        Err((status, e)) => Answer {
            status,
            body: json!({ "error": e }),
        },
    }
}

fn manager(caller: &Caller) -> Result<(), Refusal> {
    if caller.permissions.iter().any(|p| p == "manage") {
        Ok(())
    } else {
        Err(fail(403, "You can't change these settings"))
    }
}

fn may_open(r: &Roles, page: &str) -> bool {
    r.member_of.iter().chain(&r.leads).any(|p| p == page)
}

fn pages(env: &dyn Env, caller: &Caller) -> Result<Value, Refusal> {
    let roles = env.roles(&caller.account).map_err(|e| broken(env, e))?;
    let all = env.pages().map_err(|e| broken(env, e))?;
    let list: Vec<Value> = all
        .iter()
        .filter(|p| may_open(&roles, &p.id))
        .map(|p| json!({ "id": p.id, "kind": p.kind, "name": p.name }))
        .collect();
    // Their own corporation, the last of the pages from the top down.
    let own = roles.member_of.last().or(roles.leads.first());
    Ok(json!({
        "pages": list,
        "own": own,
        "manage": manager(caller).is_ok(),
    }))
}

fn param<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query
        .split('&')
        .find_map(|kv| kv.strip_prefix(name)?.strip_prefix('='))
}

/// The first and last day of a period.
fn range(period: &str, today: i64) -> Option<(i64, i64)> {
    let month = month_start(today);
    match period {
        "month" => Some((month, today)),
        "last-month" => Some((month_start(month - 1), month - 1)),
        "30" => Some((today - 29, today)),
        "90" => Some((today - 89, today)),
        _ => None,
    }
}

fn show(env: &dyn Env, caller: &Caller, query: &str) -> Result<Value, Refusal> {
    let page = param(query, "page").unwrap_or_default();
    let (from, to) = range(param(query, "period").unwrap_or("month"), day_of(env.now()))
        .ok_or_else(|| fail(400, "Pick a period from the list"))?;
    let roles = env.roles(&caller.account).map_err(|e| broken(env, e))?;
    if !may_open(&roles, page) {
        // The same answer for a page that isn't there.
        return Err(fail(404, "No such page"));
    }
    let s = settings::load(env).map_err(|e| broken(env, e))?;
    let names = s.names_for_members || roles.leads.iter().any(|p| p == page);
    let all = env.pages().map_err(|e| broken(env, e))?;
    let b = board::make(env, &all, page, from, to).map_err(|e| broken(env, e))?;
    let me = b.pilots.iter().find(|p| p.account == caller.account);
    let updated: Option<i64> = env
        .get("tally/at")
        .map_err(|e| broken(env, e))?
        .and_then(|v| String::from_utf8(v).ok()?.parse().ok());
    Ok(json!({
        "from": from * DAY,
        "to": to * DAY,
        "updated": updated,
        "fleets": b.fleets,
        "kinds": b.kinds,
        "active": b.pilots.len(),
        "corporations": b.corps,
        "me": me.map(|p| json!({ "fleets": p.fleets, "place": p.place })),
        "names": names,
        "pilots": names.then(|| &b.pilots[..b.pilots.len().min(MAX_PILOTS)]),
    }))
}

fn get_settings(env: &dyn Env) -> Result<Value, Refusal> {
    let s = settings::load(env).map_err(|e| broken(env, e))?;
    let pages = env.pages().map_err(|e| broken(env, e))?;
    let error = env
        .get(digest::ERROR)
        .map_err(|e| broken(env, e))?
        .and_then(|v| String::from_utf8(v).ok());
    Ok(json!({
        "settings": s,
        "pages": pages.iter()
            .map(|p| json!({ "id": p.id, "name": p.name }))
            .collect::<Vec<_>>(),
        "digest_error": error,
    }))
}

fn put_settings(env: &mut dyn Env, body: &[u8]) -> Result<Value, Refusal> {
    let new: Settings =
        serde_json::from_slice(body).map_err(|_| fail(400, "Couldn't read the settings"))?;
    let pages = env.pages().map_err(|e| broken(env, e))?;
    let old = settings::load(env).map_err(|e| broken(env, e))?;
    settings::save(env, &new, &pages).map_err(|e| (400, e))?;
    if old != new {
        let detail = serde_json::to_value(&new).unwrap_or_default();
        env.audit("settings.changed", "settings", detail);
    }
    get_settings(env)
}

fn send_now(env: &mut dyn Env) -> Result<Value, Refusal> {
    let s = settings::load(env).map_err(|e| broken(env, e))?;
    // Sovrel's reason ("No Discord channel is set…") is what the manager needs to see.
    digest::send(env, &s).map_err(|e| (502, e))?;
    env.audit("digest.sent", "digest", json!({}));
    Ok(json!({ "sent": true }))
}
