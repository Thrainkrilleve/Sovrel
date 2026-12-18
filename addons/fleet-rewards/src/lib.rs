// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! R3V-Coin: pilots earn coins for the fleets they fly and spend them in a store.
//!
//! Each corporation, alliance and the coalition can run its own program (`program/<page>`),
//! turned on by its leadership; coins in one program are separate from another. The `earn`
//! job pays one coin per account per fleet (managers set the coins per fleet type), the store
//! front page sells ships and items, and members can send coins to each other once an
//! approver says yes. The modules:
//!
//! - `earn`: the job that pays and takes back fleet coins
//! - `shop`: items, stock and orders
//! - `transfers`: transfers and gifts
//! - `rights`: who may do what
//! - `api`: the routes the page calls
//! - `store`: storage and the coin-moving batch
//!
//! The logic talks to Sovrel only through [`env::Env`]; this file is the real one.

pub mod api;
pub mod earn;
pub mod env;
#[cfg(test)]
mod fake;
pub mod model;
pub mod rights;
pub mod shop;
pub mod store;
#[cfg(test)]
mod tests;
pub mod transfers;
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

    use crate::env::{self, Caller, Check, Env, Op};
    use serde_json::{Value, json};
    use sovrel::addon::host::{Level, audit, get_caller, log};
    use sovrel::addon::net::{HttpRequest, fetch};
    use sovrel::addon::{fleets, kv, org};
    use std::hash::{BuildHasher, RandomState};
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    struct Host {
        started: Instant,
        counter: u64,
    }

    impl Host {
        fn new() -> Self {
            Host {
                started: Instant::now(),
                counter: 0,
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

        fn random(&mut self) -> u64 {
            // RandomState draws its keys from WASI's random source.
            self.counter += 1;
            RandomState::new().hash_one(self.counter)
        }

        fn elapsed(&self) -> f64 {
            self.started.elapsed().as_secs_f64()
        }

        fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
            kv::get(key)
        }

        fn list(
            &self,
            prefix: &str,
            after: Option<&str>,
            limit: u32,
        ) -> Result<Vec<String>, String> {
            kv::list_keys(prefix, after, limit)
        }

        fn batch_if(&mut self, checks: Vec<Check>, ops: Vec<Op>) -> Result<bool, String> {
            let checks: Vec<kv::Check> = checks
                .into_iter()
                .map(|c| match c {
                    Check::Equals(k, v) => kv::Check::Equals((k, v)),
                    Check::Absent(k) => kv::Check::Absent(k),
                })
                .collect();
            let ops: Vec<kv::Op> = ops
                .into_iter()
                .map(|o| match o {
                    Op::Set(k, v) => kv::Op::Set((k, v)),
                    Op::Delete(k) => kv::Op::Delete(k),
                })
                .collect();
            kv::batch_if(&checks, &ops)
        }

        fn pages(&self) -> Result<Vec<env::Page>, String> {
            Ok(org::pages()?
                .into_iter()
                .map(|p| env::Page {
                    id: p.id,
                    kind: p.kind,
                    name: p.name,
                    parent: p.parent_id,
                })
                .collect())
        }

        fn roles(&self, account: &str) -> Result<env::Roles, String> {
            let r = org::page_roles(account)?;
            Ok(env::Roles {
                member_of: r.member_of,
                leads: r.leads,
                direct: r
                    .direct
                    .into_iter()
                    .map(|l| (l.page_id, l.reason))
                    .collect(),
            })
        }

        fn fleets(
            &self,
            since: i64,
            cursor: Option<String>,
        ) -> Result<(Vec<env::Fleet>, Option<String>), String> {
            let l = fleets::list_fleets(since, cursor.as_deref())?;
            Ok((
                l.fleets
                    .into_iter()
                    .map(|f| env::Fleet {
                        id: f.id,
                        page: f.page_id,
                        name: f.name,
                        kind: f.kind,
                        started_at: f.started_at,
                        ended_at: f.ended_at,
                    })
                    .collect(),
                l.next,
            ))
        }

        fn paps(&self, fleet: &str) -> Result<Vec<env::Pap>, String> {
            Ok(fleets::paps(fleet)?
                .into_iter()
                .map(|p| env::Pap {
                    character_id: p.character_id,
                    account: p.account_id,
                })
                .collect())
        }

        fn members(&self) -> Result<Vec<env::Member>, String> {
            Ok(org::members()?
                .into_iter()
                .map(|m| env::Member {
                    account: m.account_id,
                    name: m.main.as_ref().map(|c| c.name.clone()),
                    character_id: m.main.as_ref().map(|c| c.character_id),
                })
                .collect())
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
            log(Level::Info, line);
        }

        fn fetch(
            &self,
            method: &str,
            url: &str,
            body: Option<Vec<u8>>,
        ) -> Result<(u16, Vec<u8>), String> {
            let mut headers = vec![
                ("accept".to_string(), "application/json".to_string()),
                ("x-compatibility-date".to_string(), "2025-08-26".to_string()),
            ];
            if body.is_some() {
                headers.push(("content-type".into(), "application/json".into()));
            }
            let r = fetch(&HttpRequest {
                method: method.into(),
                url: url.into(),
                headers,
                body: body.unwrap_or_default(),
            })?;
            Ok((r.status, r.body))
        }
    }

    struct Coins;

    impl Guest for Coins {
        fn handle_request(req: Request) -> Response {
            let Some(c) = get_caller() else {
                return answer(401, json!({ "error": "Sign in first" }));
            };
            let caller = Caller {
                account: c.account_id,
                name: c.main_character_name,
                character_id: c.main_character_id,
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
                "earn" => crate::earn::run(&mut Host::new()),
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

    export!(Coins);
}
