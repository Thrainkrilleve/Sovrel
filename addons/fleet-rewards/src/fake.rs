// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! An in-memory Sovrel for the tests: storage with Sovrel's conditional batches and
//! append-only rule, pages, roles, fleets and PAPs.

use crate::env::*;
use serde_json::Value;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};

pub const APPEND_ONLY: &[&str] = &["ledger/", "earn/", "rev/"];

#[derive(Default)]
pub struct Fake {
    pub now: i64,
    pub seed: u64,
    pub kv: BTreeMap<String, Vec<u8>>,
    pub pages: Vec<Page>,
    pub roles: HashMap<String, Roles>,
    pub fleets: Vec<Fleet>,
    pub paps: HashMap<String, Vec<Pap>>,
    pub members: Vec<Member>,
    pub audits: Vec<(String, String)>,
    /// Seconds each call to `elapsed` adds, to test the job's time budget.
    pub tick: f64,
    pub clock: Cell<f64>,
    /// Fleets per `fleets` call.
    pub page_size: usize,
}

impl Fake {
    pub fn new() -> Self {
        Fake {
            now: 1_800_000_000,
            page_size: 500,
            ..Default::default()
        }
    }

    pub fn page(&mut self, id: &str, kind: &str, parent: Option<&str>) {
        self.pages.push(Page {
            id: id.into(),
            kind: kind.into(),
            name: format!("Page {id}"),
            parent: parent.map(String::from),
        });
    }

    /// An account that is a member of `member_of` (top page first) and leads `direct`.
    pub fn account(&mut self, id: &str, member_of: &[&str], direct: &[(&str, &str)]) {
        self.roles.insert(
            id.into(),
            Roles {
                member_of: member_of.iter().map(|s| s.to_string()).collect(),
                leads: direct.iter().map(|(p, _)| p.to_string()).collect(),
                direct: direct
                    .iter()
                    .map(|(p, w)| (p.to_string(), w.to_string()))
                    .collect(),
            },
        );
        self.members.push(Member {
            account: id.into(),
            name: Some(format!("Pilot {id}")),
            character_id: Some(90_000_000 + self.members.len() as i64),
        });
    }

    pub fn fleet(&mut self, id: &str, page: &str, kind: &str, ended_ago: i64, accounts: &[&str]) {
        let ended = self.now - ended_ago;
        self.fleets.push(Fleet {
            id: id.into(),
            page: page.into(),
            name: format!("Fleet {id}"),
            kind: kind.into(),
            started_at: ended - 3600,
            ended_at: Some(ended),
        });
        self.fleets.sort_by_key(|f| f.started_at);
        self.paps.insert(
            id.into(),
            accounts
                .iter()
                .enumerate()
                .map(|(i, a)| Pap {
                    character_id: 2_000_000 + i as i64,
                    account: Some(a.to_string()),
                })
                .collect(),
        );
    }
}

impl Env for Fake {
    fn now(&self) -> i64 {
        self.now
    }

    fn random(&mut self) -> u64 {
        self.seed = self
            .seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.seed >> 11
    }

    fn elapsed(&self) -> f64 {
        self.clock.set(self.clock.get() + self.tick);
        self.clock.get()
    }

    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.kv.get(key).cloned())
    }

    fn list(&self, prefix: &str, after: Option<&str>, limit: u32) -> Result<Vec<String>, String> {
        Ok(self
            .kv
            .keys()
            .filter(|k| k.starts_with(prefix) && after.is_none_or(|a| k.as_str() > a))
            .take(limit as usize)
            .cloned()
            .collect())
    }

    fn batch_if(&mut self, checks: Vec<Check>, ops: Vec<Op>) -> Result<bool, String> {
        for c in &checks {
            let holds = match c {
                Check::Equals(k, v) => self.kv.get(k) == Some(v),
                Check::Absent(k) => !self.kv.contains_key(k),
            };
            if !holds {
                return Ok(false);
            }
        }
        // Sovrel's append-only rule: set once, the same value again is a no-op.
        for o in &ops {
            match o {
                Op::Set(k, v) if APPEND_ONLY.iter().any(|p| k.starts_with(p)) => {
                    if self.kv.get(k).is_some_and(|old| old != v) {
                        return Err(format!("{k} can't be changed"));
                    }
                }
                Op::Delete(k) if APPEND_ONLY.iter().any(|p| k.starts_with(p)) => {
                    return Err(format!("{k} can't be deleted"));
                }
                _ => {}
            }
        }
        for o in ops {
            match o {
                Op::Set(k, v) => {
                    self.kv.insert(k, v);
                }
                Op::Delete(k) => {
                    self.kv.remove(&k);
                }
            }
        }
        Ok(true)
    }

    fn pages(&self) -> Result<Vec<Page>, String> {
        Ok(self.pages.clone())
    }

    fn roles(&self, account: &str) -> Result<Roles, String> {
        // Like Sovrel: someone who isn't a member can't be looked up.
        self.roles
            .get(account)
            .cloned()
            .ok_or_else(|| "No such member".into())
    }

    fn fleets(
        &self,
        since: i64,
        cursor: Option<String>,
    ) -> Result<(Vec<Fleet>, Option<String>), String> {
        let skip: usize = cursor.map_or(0, |c| c.parse().unwrap());
        let all: Vec<Fleet> = self
            .fleets
            .iter()
            .filter(|f| f.started_at >= since)
            .cloned()
            .collect();
        let page: Vec<Fleet> = all
            .iter()
            .skip(skip)
            .take(self.page_size)
            .cloned()
            .collect();
        let next = (skip + page.len() < all.len()).then(|| (skip + page.len()).to_string());
        Ok((page, next))
    }

    fn paps(&self, fleet: &str) -> Result<Vec<Pap>, String> {
        self.paps
            .get(fleet)
            .cloned()
            .ok_or_else(|| "No such fleet".into())
    }

    fn members(&self) -> Result<Vec<Member>, String> {
        Ok(self.members.clone())
    }

    fn audit(&mut self, action: &str, target: &str, _detail: Value) {
        self.audits.push((action.into(), target.into()));
    }

    fn log(&self, _line: &str) {}

    fn fetch(&self, _m: &str, _u: &str, _b: Option<Vec<u8>>) -> Result<(u16, Vec<u8>), String> {
        Err("no network in tests".into())
    }
}
