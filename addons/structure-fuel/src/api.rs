// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The routes the page calls.
//!
//! - `GET /structures`: the structures of the corporations the caller leads, as on Sovrel's own
//!   Structures page, or every one with the add-on's `view` permission.
//! - `GET /settings`, `PUT /settings`, `POST /test`: need `manage`.

use crate::env::{Caller, Env, Structure};
use crate::settings::{self, Settings};
use crate::watch::{self, title};
use serde_json::{Value, json};
use std::collections::HashMap;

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

pub fn handle(env: &mut dyn Env, caller: &Caller, method: &str, path: &str, body: &[u8]) -> Answer {
    let r = match (method, path) {
        ("GET", "/structures") => structures(env, caller),
        ("GET", "/settings") => manager(caller).and_then(|()| get_settings(env)),
        ("PUT", "/settings") => manager(caller).and_then(|()| put_settings(env, body)),
        ("POST", "/test") => manager(caller).and_then(|()| test(env)),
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

fn may(caller: &Caller, permission: &str) -> bool {
    caller.permissions.iter().any(|p| p == permission)
}

fn manager(caller: &Caller) -> Result<(), Refusal> {
    if may(caller, "manage") {
        Ok(())
    } else {
        Err(fail(403, "You can't change these settings"))
    }
}

fn structures(env: &dyn Env, caller: &Caller) -> Result<Value, Refusal> {
    let leads = env.leads(&caller.account).map_err(|e| broken(env, e))?;
    let everything = may(caller, "view");
    let names: HashMap<String, String> = env
        .corporations()
        .map_err(|e| broken(env, e))?
        .into_iter()
        .map(|p| (p.id, p.name))
        .collect();
    let list: Vec<Value> = env
        .structures()
        .map_err(|e| broken(env, e))?
        .iter()
        .filter(|s| everything || leads.contains(&s.page))
        .map(|s| row(s, names.get(&s.page)))
        .collect();
    Ok(json!({
        // Leads no corporation and has no permission: the page says so.
        "allowed": everything || !leads.is_empty(),
        "manage": may(caller, "manage"),
        "structures": list,
    }))
}

fn row(s: &Structure, corporation: Option<&String>) -> Value {
    json!({
        "id": s.id,
        "name": title(s),
        "type": s.type_name,
        "corporation": corporation,
        "state": s.state,
        "fuel_expires": s.fuel_expires,
        "state_ends": s.state_ends,
        "unanchors_at": s.unanchors_at,
        "read_at": s.read_at,
    })
}

fn get_settings(env: &dyn Env) -> Result<Value, Refusal> {
    let s = settings::load(env).map_err(|e| broken(env, e))?;
    let pages = env.corporations().map_err(|e| broken(env, e))?;
    let error = env
        .get(watch::ERROR)
        .map_err(|e| broken(env, e))?
        .and_then(|v| String::from_utf8(v).ok());
    Ok(json!({
        "settings": s,
        "pages": pages.iter()
            .map(|p| json!({ "id": p.id, "name": p.name }))
            .collect::<Vec<_>>(),
        "error": error,
    }))
}

fn put_settings(env: &mut dyn Env, body: &[u8]) -> Result<Value, Refusal> {
    let new: Settings =
        serde_json::from_slice(body).map_err(|_| fail(400, "Couldn't read the settings"))?;
    let pages = env.corporations().map_err(|e| broken(env, e))?;
    let old = settings::load(env).map_err(|e| broken(env, e))?;
    let new = settings::save(env, new, &pages).map_err(|e| (400, e))?;
    if old != new {
        let detail = json!({
            "alerts": new.alerts,
            "hours": new.hours,
            "timers": new.timers,
            "corporations": new.pages.len(),
        });
        env.audit("settings.changed", "settings", detail);
    }
    get_settings(env)
}

fn test(env: &mut dyn Env) -> Result<Value, Refusal> {
    // Sovrel's reason ("No Discord channel is set…") is what the manager needs to see.
    env.post("Structure Fuel: this is a test. Alerts will be posted here.")
        .map_err(|e| (502, e))?;
    Ok(json!({ "sent": true }))
}
