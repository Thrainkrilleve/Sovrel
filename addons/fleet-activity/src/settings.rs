// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! What a manager can change.

use crate::env::{Env, Page};
use serde::{Deserialize, Serialize};

const KEY: &str = "settings";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, default)]
pub struct Settings {
    /// Members see each pilot's fleets. Off: only a page's leaders do, as in Sovrel itself.
    pub names_for_members: bool,
    /// Post the weekly summary.
    pub digest: bool,
    /// 0 for Monday to 6 for Sunday, and the hour, in EVE time.
    pub weekday: i64,
    pub hour: i64,
    /// The page the summary is about; none for the top page.
    pub page: Option<String>,
    /// Name the pilots in the summary, not only the corporations.
    pub digest_names: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            names_for_members: false,
            digest: false,
            weekday: 0,
            hour: 12,
            page: None,
            digest_names: false,
        }
    }
}

pub fn load(env: &dyn Env) -> Result<Settings, String> {
    Ok(env
        .get(KEY)?
        .and_then(|v| serde_json::from_slice(&v).ok())
        .unwrap_or_default())
}

pub fn save(env: &mut dyn Env, new: &Settings, pages: &[Page]) -> Result<(), String> {
    if !(0..7).contains(&new.weekday) || !(0..24).contains(&new.hour) {
        return Err("Pick a day of the week and an hour from 0 to 23".into());
    }
    if let Some(p) = &new.page
        && !pages.iter().any(|x| x.id == *p)
    {
        return Err("That page is gone; pick another".into());
    }
    env.set(KEY, serde_json::to_vec(new).map_err(|e| e.to_string())?)
}
