// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! What a manager can change.

use crate::env::{Env, Op, Page};
use serde::{Deserialize, Serialize};

const KEY: &str = "settings";
const MAX_STEPS: usize = 6;
/// 30 days, about as much fuel as a structure is given.
const MAX_HOURS: u32 = 720;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, default)]
pub struct Settings {
    /// Post alerts to Discord. Off until a manager turns it on.
    pub alerts: bool,
    /// Alert when the fuel left falls to each of these, in hours, most first.
    pub hours: Vec<u32>,
    /// Alert when a structure is reinforced or can be shot again.
    pub timers: bool,
    /// Only these corporation pages; empty for every one.
    pub pages: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            alerts: false,
            hours: vec![168, 72, 24],
            timers: true,
            pages: vec![],
        }
    }
}

pub fn load(env: &dyn Env) -> Result<Settings, String> {
    Ok(env
        .get(KEY)?
        .and_then(|v| serde_json::from_slice(&v).ok())
        .unwrap_or_default())
}

pub fn save(env: &mut dyn Env, mut new: Settings, pages: &[Page]) -> Result<Settings, String> {
    new.hours.sort_unstable_by(|a, b| b.cmp(a));
    new.hours.dedup();
    if new.hours.is_empty()
        || new.hours.len() > MAX_STEPS
        || new.hours.iter().any(|h| !(1..=MAX_HOURS).contains(h))
    {
        return Err("Give 1 to 6 numbers of hours, each from 1 to 720".into());
    }
    if new.pages.iter().any(|p| !pages.iter().any(|x| x.id == *p)) {
        return Err("One of those corporations is gone; pick again".into());
    }
    let value = serde_json::to_vec(&new).map_err(|e| e.to_string())?;
    env.batch(vec![Op::Set(KEY.into(), value)])?;
    Ok(new)
}
