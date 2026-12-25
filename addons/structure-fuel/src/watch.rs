// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The `watch` job: compares every structure with what it was last alerted for (`seen/<id>`)
//! and posts what is new. What was posted is only written down after Discord took it, so a
//! failed post is tried again at the next run, and nothing is posted twice.

use crate::env::{Env, Op, Structure};
use crate::settings::{self, Settings};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const ERROR: &str = "error";
/// Discord takes 2000 characters.
const MAX_POST: usize = 1900;
/// Posts a run, under Sovrel's 30 a minute. The rest go out at the next run.
const MAX_POSTS: usize = 10;

/// What a structure was last alerted for.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Seen {
    /// The lowest step (hours) alerted for the fuel that runs out at `fuel`.
    pub step: Option<u32>,
    pub fuel: Option<i64>,
    /// The end of the reinforcement alerted for.
    pub timer: Option<i64>,
    /// It was alerted as open to attack, and still is.
    pub open: bool,
}

/// Reinforced, with a timer until it can be shot again.
fn reinforced(state: &str) -> bool {
    matches!(state, "armor_reinforce" | "hull_reinforce")
}

/// Can be shot now, after a reinforcement.
fn open(state: &str) -> bool {
    matches!(state, "armor_vulnerable" | "hull_vulnerable")
}

/// The alerts a structure needs, and what to remember once they're out.
pub fn check(s: &Structure, before: &Seen, set: &Settings, now: i64) -> (Seen, Vec<String>) {
    let mut seen = before.clone();
    let mut out = Vec::new();
    match s.fuel_expires.filter(|t| *t > now) {
        Some(end) => {
            // More fuel went in: the steps start again.
            if before.fuel.is_none_or(|f| end > f + 3600) {
                seen.step = None;
            }
            seen.fuel = Some(end);
            let step = set
                .hours
                .iter()
                .copied()
                .filter(|h| end - now <= i64::from(*h) * 3600)
                .min();
            if let Some(step) = step
                && seen.step.is_none_or(|had| step < had)
            {
                seen.step = Some(step);
                out.push(format!("fuel runs out <t:{end}:R> (<t:{end}:f>)"));
            }
        }
        None => {
            // It had fuel the last time. One that never had any isn't news.
            if before.fuel.is_some() {
                out.push("is **out of fuel**".into());
            }
            seen.fuel = None;
            seen.step = None;
        }
    }
    if set.timers {
        if let Some(end) = s.state_ends.filter(|t| *t > now && reinforced(&s.state))
            && before.timer != Some(end)
        {
            seen.timer = Some(end);
            let layer = if s.state == "hull_reinforce" {
                "hull"
            } else {
                "armor"
            };
            out.push(format!(
                "is **reinforced**, {layer} timer ends <t:{end}:R> (<t:{end}:f>)"
            ));
        }
        if open(&s.state) && !before.open {
            out.push("is **open to attack**".into());
        }
        seen.open = open(&s.state);
    }
    (seen, out)
}

/// Names are shown as typed: Discord's own marks are escaped.
fn plain(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if "\\*_~`|>#[]()<@".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub fn title(s: &Structure) -> String {
    let name = s
        .name
        .clone()
        .unwrap_or_else(|| format!("Structure {}", s.id));
    match &s.system {
        // EVE puts the system in front of the name already.
        Some(sys) if !name.starts_with(sys.as_str()) => format!("{sys} - {name}"),
        _ => name,
    }
}

fn line(s: &Structure, corporation: &str, what: &str) -> String {
    let kind = s
        .type_name
        .as_ref()
        .map(|t| format!(" ({}, {})", plain(t), plain(corporation)))
        .unwrap_or_else(|| format!(" ({})", plain(corporation)));
    format!("**{}**{kind} {what}\n", plain(&title(s)))
}

fn key(id: i64) -> String {
    format!("seen/{id}")
}

fn write(id: i64, seen: &Seen) -> Result<Op, String> {
    Ok(Op::Set(
        key(id),
        serde_json::to_vec(seen).map_err(|e| e.to_string())?,
    ))
}

pub fn run(env: &mut dyn Env) -> Result<(), String> {
    let set = settings::load(env)?;
    if !set.alerts {
        return Ok(());
    }
    let now = env.now();
    let names: HashMap<String, String> = env
        .corporations()?
        .into_iter()
        .map(|p| (p.id, p.name))
        .collect();
    let all = env.structures()?;

    let mut quiet = Vec::new();
    // One post at a time: its text, and what to remember when it's out.
    let mut posts: Vec<(String, Vec<Op>)> = Vec::new();
    for s in &all {
        if !set.pages.is_empty() && !set.pages.contains(&s.page) {
            continue;
        }
        let before: Seen = env
            .get(&key(s.id))?
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        let (seen, alerts) = check(s, &before, &set, now);
        if alerts.is_empty() {
            if seen != before {
                quiet.push(write(s.id, &seen)?);
            }
            continue;
        }
        let corp = names
            .get(&s.page)
            .map_or("unknown corporation", String::as_str);
        let text: String = alerts.iter().map(|a| line(s, corp, a)).collect();
        let op = write(s.id, &seen)?;
        match posts.last_mut() {
            Some((t, ops)) if t.chars().count() + text.chars().count() <= MAX_POST => {
                t.push_str(&text);
                ops.push(op);
            }
            _ => posts.push((text, vec![op])),
        }
    }
    // Structures that are gone (sold, destroyed, unanchored).
    let here: HashSet<String> = all.iter().map(|s| key(s.id)).collect();
    quiet.extend(
        env.list("seen/")?
            .into_iter()
            .filter(|k| !here.contains(k))
            .map(Op::Delete),
    );
    for ops in quiet.chunks(500) {
        env.batch(ops.to_vec())?;
    }

    let sent = !posts.is_empty();
    for (text, ops) in posts.into_iter().take(MAX_POSTS) {
        if let Err(e) = env.post(&text) {
            // Not an error of the job: five of those would pause it, and with it the alerts.
            env.log(&format!("An alert wasn't posted: {e}"));
            return env.batch(vec![Op::Set(ERROR.into(), e.into_bytes())]);
        }
        env.batch(ops)?;
    }
    if sent && env.get(ERROR)?.is_some() {
        env.batch(vec![Op::Delete(ERROR.into())])?;
    }
    Ok(())
}
