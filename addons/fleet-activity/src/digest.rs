// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The `digest` job: once a week, the last seven days on Discord. Off until a manager turns it
//! on. A failed post is tried again at the next run that day.

use crate::board::{self, Board};
use crate::dates::{DAY, day_of, weekday};
use crate::env::{Env, Page};
use crate::settings::{self, Settings};

const SENT: &str = "digest/sent";
pub const ERROR: &str = "digest/error";
const PILOTS: usize = 10;
const CORPS: usize = 5;

pub fn run(env: &mut dyn Env) -> Result<(), String> {
    let s = settings::load(env)?;
    let now = env.now();
    let today = day_of(now);
    if !s.digest || weekday(today) != s.weekday || now.rem_euclid(DAY) / 3600 < s.hour {
        return Ok(());
    }
    if env.get(SENT)? == Some(today.to_string().into_bytes()) {
        return Ok(());
    }
    match send(env, &s) {
        Ok(()) => env.set(SENT, today.to_string().into_bytes()),
        // Not an error of the job: five of those would pause it.
        Err(e) => {
            env.log(&format!("The weekly summary wasn't posted: {e}"));
            env.set(ERROR, e.into_bytes())
        }
    }
}

/// Posts the summary now, whatever the day.
pub fn send(env: &mut dyn Env, s: &Settings) -> Result<(), String> {
    let today = day_of(env.now());
    let pages = env.pages()?;
    if pages.is_empty() {
        return Err("There's no corporation, alliance or coalition page to sum up yet. An admin sets them up under Admin → Organisation.".into());
    }
    let page = pages
        .iter()
        .find(|p| match &s.page {
            Some(id) => p.id == *id,
            None => p.parent.is_none(),
        })
        .ok_or("The summary's page is gone; pick another in the settings")?;
    let board = board::make(env, &pages, &page.id, today - 7, today - 1)?;
    env.post(&text(page, &board, s.digest_names))?;
    env.delete(ERROR)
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

fn fleets(n: u32) -> String {
    match n {
        1 => "1 fleet".into(),
        n => format!("{n} fleets"),
    }
}

fn text(page: &Page, b: &Board, names: bool) -> String {
    let mut out = format!(
        "**Fleet activity, last 7 days: {}**\n{}, {} {} flew.\n",
        plain(&page.name),
        fleets(b.fleets),
        b.pilots.len(),
        if b.pilots.len() == 1 {
            "pilot"
        } else {
            "pilots"
        },
    );
    if names && !b.pilots.is_empty() {
        out.push_str("\n**Pilots**\n");
        for p in b.pilots.iter().take(PILOTS) {
            out.push_str(&format!(
                "{}\\. {}: {}\n",
                p.place,
                plain(&p.name),
                fleets(p.fleets)
            ));
        }
    }
    let flew: Vec<_> = b.corps.iter().filter(|c| c.seats > 0).collect();
    // One corporation's own board has nothing to compare.
    if flew.len() > 1 {
        out.push_str("\n**Corporations**\n");
        for (i, c) in flew.iter().take(CORPS).enumerate() {
            out.push_str(&format!(
                "{}\\. {}: {} of {} members flew\n",
                i + 1,
                plain(c.name.as_deref().unwrap_or("Unknown corporation")),
                c.active,
                c.members
            ));
        }
    }
    out
}
