// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The `tally` job: one record per day (`day/<number>`) with each fleet started that day and
//! the accounts in it, so a page view doesn't read every fleet from Sovrel again.

use crate::dates::{DAY, day_of};
use crate::env::{Env, Fleet};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Days kept: enough for "last 90 days" and all of last month.
pub const KEEP_DAYS: i64 = 100;
/// PAPs can still be added or removed for a while, so these days are read again every run.
const REFRESH_DAYS: i64 = 31;
/// A job may run 60 seconds; what is left waits for the next run.
const STOP_AFTER: f64 = 40.0;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DayFleet {
    pub id: String,
    pub page: String,
    pub kind: String,
    /// Each account once, however many of its characters were there.
    pub who: Vec<String>,
}

fn key(day: i64) -> String {
    format!("day/{day:06}")
}

fn read(env: &dyn Env, day: i64) -> Result<Option<Vec<DayFleet>>, String> {
    Ok(env
        .get(&key(day))?
        .and_then(|v| serde_json::from_slice(&v).ok()))
}

/// The fleets started from day `from` to day `to`, both included.
pub fn between(env: &dyn Env, from: i64, to: i64) -> Result<Vec<DayFleet>, String> {
    let mut out = Vec::new();
    for day in from..=to {
        out.extend(read(env, day)?.unwrap_or_default());
    }
    Ok(out)
}

pub fn run(env: &mut dyn Env) -> Result<(), String> {
    let today = day_of(env.now());
    let first = today - KEEP_DAYS + 1;
    let stored: BTreeSet<i64> = env
        .list("day/")?
        .iter()
        .filter_map(|k| k.strip_prefix("day/")?.parse().ok())
        .collect();
    for old in stored.iter().filter(|d| **d < first) {
        env.delete(&key(*old))?;
    }
    let mut days: BTreeMap<i64, Vec<Fleet>> = BTreeMap::new();
    for f in env.fleets(first * DAY)? {
        days.entry(day_of(f.started_at)).or_default().push(f);
    }
    // Days never read come first, then the recent ones again; newest first in both.
    let missing = days.keys().rev().filter(|d| !stored.contains(*d));
    let recent = (first.max(today - REFRESH_DAYS + 1)..=today)
        .rev()
        .filter(|d| stored.contains(d));
    let todo: Vec<i64> = missing.copied().chain(recent).collect();
    for (n, day) in todo.iter().enumerate() {
        if env.elapsed() > STOP_AFTER {
            env.log(&format!("{} days wait for the next run", todo.len() - n));
            return Ok(());
        }
        let fleets = days.remove(day).unwrap_or_default();
        store(env, *day, &fleets)?;
    }
    env.set("tally/at", env.now().to_string().into_bytes())
}

fn store(env: &mut dyn Env, day: i64, fleets: &[Fleet]) -> Result<(), String> {
    let mut out = Vec::new();
    for f in fleets {
        // A fleet deleted since the list was read is left out.
        let Ok(paps) = env.paps(&f.id) else { continue };
        let who: BTreeSet<String> = paps.into_iter().flatten().collect();
        out.push(DayFleet {
            id: f.id.clone(),
            page: f.page.clone(),
            kind: f.kind.clone(),
            who: who.into_iter().collect(),
        });
    }
    let before = read(env, day)?;
    if out.is_empty() {
        return match before {
            Some(_) => env.delete(&key(day)),
            None => Ok(()),
        };
    }
    if before.as_ref() == Some(&out) {
        return Ok(());
    }
    env.set(
        &key(day),
        serde_json::to_vec(&out).map_err(|e| e.to_string())?,
    )
}
