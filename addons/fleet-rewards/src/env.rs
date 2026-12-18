// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Everything the add-on asks of Sovrel, behind one trait, so the logic runs the same against
//! the real host (`lib.rs`) and the in-memory fake the tests use (`fake.rs`).

use serde_json::Value;

/// A condition for a conditional batch.
#[derive(Debug, Clone)]
pub enum Check {
    Equals(String, Vec<u8>),
    Absent(String),
}

#[derive(Debug, Clone)]
pub enum Op {
    Set(String, Vec<u8>),
    Delete(String),
}

/// A corporation, alliance or coalition page.
#[derive(Debug, Clone)]
pub struct Page {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub parent: Option<String>,
}

/// Where an account belongs, and the pages it leads directly with the reason.
#[derive(Debug, Clone, Default)]
pub struct Roles {
    pub member_of: Vec<String>,
    pub leads: Vec<String>,
    /// `(page, reason)`: `ceo`, `director`, `executor-ceo`, `executor-director`, `group` or
    /// `superadmin`.
    pub direct: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct Fleet {
    pub id: String,
    pub page: String,
    pub name: String,
    pub kind: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct Pap {
    pub character_id: i64,
    pub account: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Member {
    pub account: String,
    pub name: Option<String>,
    pub character_id: Option<i64>,
}

/// The signed-in pilot making a request.
#[derive(Debug, Clone)]
pub struct Caller {
    pub account: String,
    pub name: Option<String>,
    pub character_id: Option<i64>,
    /// The add-on's own permissions, without the `addon.fleet-rewards.` prefix.
    pub permissions: Vec<String>,
}

pub trait Env {
    /// Unix seconds.
    fn now(&self) -> i64;
    /// A fresh random number, for order codes and ids.
    fn random(&mut self) -> u64;
    /// Seconds spent in this call so far, so a job can stop before its time limit.
    fn elapsed(&self) -> f64;

    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String>;
    fn list(&self, prefix: &str, after: Option<&str>, limit: u32) -> Result<Vec<String>, String>;
    /// Applies `ops` only if every check holds; false when one didn't.
    fn batch_if(&mut self, checks: Vec<Check>, ops: Vec<Op>) -> Result<bool, String>;

    fn pages(&self) -> Result<Vec<Page>, String>;
    fn roles(&self, account: &str) -> Result<Roles, String>;
    /// Fleets started at or after `since`, oldest first, and the cursor for the next lot.
    fn fleets(
        &self,
        since: i64,
        cursor: Option<String>,
    ) -> Result<(Vec<Fleet>, Option<String>), String>;
    fn paps(&self, fleet: &str) -> Result<Vec<Pap>, String>;
    fn members(&self) -> Result<Vec<Member>, String>;

    /// An entry in Sovrel's audit log as `addon.fleet-rewards.<action>`. A failure is logged,
    /// not returned: the change it records has already been made.
    fn audit(&mut self, action: &str, target: &str, detail: Value);
    fn log(&self, line: &str);
    /// An https call to a host in the manifest: the status and the body.
    fn fetch(
        &self,
        method: &str,
        url: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(u16, Vec<u8>), String>;
}
