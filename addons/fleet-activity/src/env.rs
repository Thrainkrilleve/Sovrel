// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Everything the add-on asks of Sovrel, behind one trait, so the logic runs the same against
//! the real host (`lib.rs`) and the in-memory fake the tests use (`tests.rs`).

use serde_json::Value;

/// A corporation, alliance or coalition page.
#[derive(Debug, Clone)]
pub struct Page {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub eve_id: Option<i64>,
    pub parent: Option<String>,
}

/// The pages an account is a member of, and the ones it leads.
#[derive(Debug, Clone, Default)]
pub struct Roles {
    pub member_of: Vec<String>,
    pub leads: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Fleet {
    pub id: String,
    pub page: String,
    pub kind: String,
    pub started_at: i64,
}

/// A member account and its main.
#[derive(Debug, Clone)]
pub struct Member {
    pub account: String,
    pub name: String,
    pub character_id: i64,
    pub corporation: Option<(i64, Option<String>)>,
    pub alliance: Option<i64>,
}

/// The signed-in pilot making a request.
#[derive(Debug, Clone)]
pub struct Caller {
    pub account: String,
    /// The add-on's own permissions, without the `addon.fleet-activity.` prefix.
    pub permissions: Vec<String>,
}

pub trait Env {
    /// Unix seconds.
    fn now(&self) -> i64;
    /// Seconds spent in this call so far, so a job can stop before its time limit.
    fn elapsed(&self) -> f64;

    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String>;
    fn set(&mut self, key: &str, value: Vec<u8>) -> Result<(), String>;
    fn delete(&mut self, key: &str) -> Result<(), String>;
    fn list(&self, prefix: &str) -> Result<Vec<String>, String>;

    fn pages(&self) -> Result<Vec<Page>, String>;
    /// Where the caller belongs.
    fn roles(&self, account: &str) -> Result<Roles, String>;
    /// Every fleet started at or after `since`.
    fn fleets(&self, since: i64) -> Result<Vec<Fleet>, String>;
    /// The accounts in a fleet, once per PAP; none for a character Sovrel doesn't know.
    fn paps(&self, fleet: &str) -> Result<Vec<Option<String>>, String>;
    fn members(&self) -> Result<Vec<Member>, String>;

    fn post(&mut self, text: &str) -> Result<(), String>;
    /// An entry in Sovrel's audit log as `addon.fleet-activity.<action>`.
    fn audit(&mut self, action: &str, target: &str, detail: Value);
    fn log(&self, line: &str);
}
