// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Everything the add-on asks of Sovrel, behind one trait, so the logic runs the same against
//! the real host (`lib.rs`) and the in-memory fake the tests use (`tests.rs`).

use serde_json::Value;

#[derive(Debug, Clone)]
pub struct Page {
    pub id: String,
    pub name: String,
}

/// A structure as Sovrel last read it from EVE. Times are unix seconds.
#[derive(Debug, Clone)]
pub struct Structure {
    pub id: i64,
    pub page: String,
    pub name: Option<String>,
    pub type_name: Option<String>,
    pub system: Option<String>,
    pub state: String,
    pub fuel_expires: Option<i64>,
    pub state_ends: Option<i64>,
    pub unanchors_at: Option<i64>,
    pub read_at: i64,
}

/// The signed-in pilot making a request.
#[derive(Debug, Clone)]
pub struct Caller {
    pub account: String,
    /// The add-on's own permissions, without the `addon.structure-fuel.` prefix.
    pub permissions: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum Op {
    Set(String, Vec<u8>),
    Delete(String),
}

pub trait Env {
    /// Unix seconds.
    fn now(&self) -> i64;
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String>;
    fn list(&self, prefix: &str) -> Result<Vec<String>, String>;
    /// Applies every operation, or none.
    fn batch(&mut self, ops: Vec<Op>) -> Result<(), String>;

    /// Every corporation page.
    fn corporations(&self) -> Result<Vec<Page>, String>;
    /// The pages the caller leads.
    fn leads(&self, account: &str) -> Result<Vec<String>, String>;
    fn structures(&self) -> Result<Vec<Structure>, String>;

    fn post(&mut self, text: &str) -> Result<(), String>;
    /// An entry in Sovrel's audit log as `addon.structure-fuel.<action>`.
    fn audit(&mut self, action: &str, target: &str, detail: Value);
    fn log(&self, line: &str);
}
