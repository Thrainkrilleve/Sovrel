// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Structure Fuel: every structure's fuel and timers on one page, and Discord alerts.
//!
//! - `watch`: the job that posts alerts
//! - `settings`: what a manager can change
//! - `api`: the routes the page calls
//!
//! The logic talks to Sovrel only through [`env::Env`]; this file is the real one.

pub mod api;
pub mod env;
pub mod settings;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod ui_check;
pub mod watch;

#[cfg(target_arch = "wasm32")]
mod host {
    // The generated bindings, not this code, trip this lint.
    #![allow(clippy::too_many_arguments)]

    wit_bindgen::generate!({
        path: "../../crates/addon-kit/wit",
        world: "addon-with-jobs",
    });

    use crate::env::{self, Env, Op};
    use serde_json::{Value, json};
    use sovrel::addon::host::{Level, audit, get_caller, log};
    use sovrel::addon::{kv, org, structures};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Host;

    impl Env for Host {
        fn now(&self) -> i64 {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0)
        }

        fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
            kv::get(key)
        }

        fn list(&self, prefix: &str) -> Result<Vec<String>, String> {
            let mut out: Vec<String> = Vec::new();
            loop {
                let page = kv::list_keys(prefix, out.last().map(String::as_str), 1000)?;
                let last = page.len() < 1000;
                out.extend(page);
                if last {
                    return Ok(out);
                }
            }
        }

        fn batch(&mut self, ops: Vec<Op>) -> Result<(), String> {
            let ops: Vec<kv::Op> = ops
                .into_iter()
                .map(|o| match o {
                    Op::Set(k, v) => kv::Op::Set((k, v)),
                    Op::Delete(k) => kv::Op::Delete(k),
                })
                .collect();
            kv::batch(&ops)
        }

        fn corporations(&self) -> Result<Vec<env::Page>, String> {
            Ok(org::pages()?
                .into_iter()
                .filter(|p| p.kind == "corporation")
                .map(|p| env::Page {
                    id: p.id,
                    name: p.name,
                })
                .collect())
        }

        fn leads(&self, account: &str) -> Result<Vec<String>, String> {
            Ok(org::page_roles(account)?.leads)
        }

        fn structures(&self) -> Result<Vec<env::Structure>, String> {
            Ok(structures::list_structures()?
                .into_iter()
                .map(|s| env::Structure {
                    id: s.id,
                    page: s.page_id,
                    name: s.name,
                    type_name: s.type_name,
                    system: s.system_name,
                    state: s.state,
                    fuel_expires: s.fuel_expires,
                    state_ends: s.state_ends,
                    unanchors_at: s.unanchors_at,
                    read_at: s.read_at,
                })
                .collect())
        }

        fn post(&mut self, text: &str) -> Result<(), String> {
            org::discord_send(text)
        }

        fn audit(&mut self, action: &str, target: &str, detail: Value) {
            if let Err(e) = audit(action, target, &detail.to_string()) {
                log(
                    Level::Warn,
                    &format!("Audit entry {action} not written: {e}"),
                );
            }
        }

        fn log(&self, line: &str) {
            log(Level::Warn, line);
        }
    }

    struct Fuel;

    impl Guest for Fuel {
        fn handle_request(req: Request) -> Response {
            let Some(c) = get_caller() else {
                return answer(401, json!({ "error": "Sign in first" }));
            };
            let caller = env::Caller {
                account: c.account_id,
                permissions: c.permissions,
            };
            let a = crate::api::handle(&mut Host, &caller, &req.method, &req.path, &req.body);
            answer(a.status, a.body)
        }

        fn run_job(name: String) -> Result<(), String> {
            match name.as_str() {
                "watch" => crate::watch::run(&mut Host),
                other => Err(format!("No job named {other}")),
            }
        }
    }

    fn answer(status: u16, body: Value) -> Response {
        Response {
            status,
            body: serde_json::to_vec(&body).unwrap_or_default(),
        }
    }

    export!(Fuel);
}
