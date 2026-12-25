// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Fleet Activity: who flies, by pilot and corporation.
//!
//! - `tally`: the job that keeps one record per day
//! - `board`: counting and ranking
//! - `digest`: the weekly Discord summary
//! - `settings`: what a manager can change
//! - `api`: the routes the page calls
//!
//! The logic talks to Sovrel only through [`env::Env`]; this file is the real one.

pub mod api;
pub mod board;
pub mod dates;
pub mod digest;
pub mod env;
pub mod settings;
pub mod tally;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod ui_check;

#[cfg(target_arch = "wasm32")]
mod host {
    // The generated bindings, not this code, trip this lint.
    #![allow(clippy::too_many_arguments)]

    wit_bindgen::generate!({
        path: "../../crates/addon-kit/wit",
        world: "addon-with-jobs",
    });

    use crate::env::{self, Env};
    use serde_json::{Value, json};
    use sovrel::addon::host::{Level, audit, get_caller, log};
    use sovrel::addon::{fleets, kv, org};
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    struct Host {
        started: Instant,
    }

    impl Host {
        fn new() -> Self {
            Host {
                started: Instant::now(),
            }
        }
    }

    impl Env for Host {
        fn now(&self) -> i64 {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0)
        }

        fn elapsed(&self) -> f64 {
            self.started.elapsed().as_secs_f64()
        }

        fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
            kv::get(key)
        }

        fn set(&mut self, key: &str, value: Vec<u8>) -> Result<(), String> {
            kv::set(key, &value)
        }

        fn delete(&mut self, key: &str) -> Result<(), String> {
            kv::delete(key)
        }

        fn list(&self, prefix: &str) -> Result<Vec<String>, String> {
            kv::list_keys(prefix, None, 1000)
        }

        fn pages(&self) -> Result<Vec<env::Page>, String> {
            Ok(org::pages()?
                .into_iter()
                .map(|p| env::Page {
                    id: p.id,
                    kind: p.kind,
                    name: p.name,
                    eve_id: p.eve_id,
                    parent: p.parent_id,
                })
                .collect())
        }

        fn roles(&self, account: &str) -> Result<env::Roles, String> {
            let r = org::page_roles(account)?;
            Ok(env::Roles {
                member_of: r.member_of,
                leads: r.leads,
            })
        }

        fn fleets(&self, since: i64) -> Result<Vec<env::Fleet>, String> {
            let mut out = Vec::new();
            let mut cursor: Option<String> = None;
            loop {
                let l = fleets::list_fleets(since, cursor.as_deref())?;
                out.extend(l.fleets.into_iter().map(|f| env::Fleet {
                    id: f.id,
                    page: f.page_id,
                    kind: f.kind,
                    started_at: f.started_at,
                }));
                match l.next {
                    Some(next) => cursor = Some(next),
                    None => return Ok(out),
                }
            }
        }

        fn paps(&self, fleet: &str) -> Result<Vec<Option<String>>, String> {
            Ok(fleets::paps(fleet)?
                .into_iter()
                .map(|p| p.account_id)
                .collect())
        }

        fn members(&self) -> Result<Vec<env::Member>, String> {
            Ok(org::members()?
                .into_iter()
                .filter_map(|m| {
                    let main = m.main?;
                    Some(env::Member {
                        account: m.account_id,
                        name: main.name,
                        character_id: main.character_id,
                        corporation: main.corporation.map(|c| (c.id, c.name)),
                        alliance: main.alliance.map(|a| a.id),
                    })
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

    struct Activity;

    impl Guest for Activity {
        fn handle_request(req: Request) -> Response {
            let Some(c) = get_caller() else {
                return answer(401, json!({ "error": "Sign in first" }));
            };
            let caller = env::Caller {
                account: c.account_id,
                permissions: c.permissions,
            };
            let a = crate::api::handle(
                &mut Host::new(),
                &caller,
                &req.method,
                &req.path,
                &req.query,
                &req.body,
            );
            answer(a.status, a.body)
        }

        fn run_job(name: String) -> Result<(), String> {
            match name.as_str() {
                "tally" => crate::tally::run(&mut Host::new()),
                "digest" => crate::digest::run(&mut Host::new()),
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

    export!(Activity);
}
