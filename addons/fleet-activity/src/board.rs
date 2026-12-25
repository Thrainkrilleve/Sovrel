// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The leaderboard: for one page and a range of days, how many fleets each member and each
//! corporation flew. A page's board counts the fleets posted for it and for every page under
//! it, and ranks the members whose corporation is there.

use crate::env::{Env, Member, Page};
use crate::tally::{self, DayFleet};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Pilot {
    #[serde(skip)]
    pub account: String,
    pub name: String,
    pub character_id: i64,
    pub corporation: Option<String>,
    pub fleets: u32,
    /// Pilots with as many fleets share a place.
    pub place: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Corp {
    pub id: i64,
    pub name: Option<String>,
    pub members: u32,
    /// Members who flew at least once.
    pub active: u32,
    /// Seats filled: every member's fleets added up.
    pub seats: u32,
}

#[derive(Debug, Default)]
pub struct Board {
    pub fleets: u32,
    pub kinds: BTreeMap<String, u32>,
    /// Only pilots who flew, most fleets first.
    pub pilots: Vec<Pilot>,
    pub corps: Vec<Corp>,
}

/// `root` and every page under it.
pub fn subtree(pages: &[Page], root: &str) -> HashSet<String> {
    let mut out = HashSet::from([root.to_string()]);
    loop {
        let before = out.len();
        for p in pages {
            if p.parent.as_ref().is_some_and(|up| out.contains(up)) {
                out.insert(p.id.clone());
            }
        }
        if out.len() == before {
            return out;
        }
    }
}

/// The page a member belongs to: their corporation's, else their alliance's.
fn home<'a>(by_eve: &HashMap<(&str, i64), &'a str>, m: &Member) -> Option<&'a str> {
    let corp = m.corporation.as_ref().map(|c| ("corporation", c.0));
    let ally = m.alliance.map(|a| ("alliance", a));
    [corp, ally]
        .into_iter()
        .flatten()
        .find_map(|k| by_eve.get(&k).copied())
}

pub fn make(
    env: &dyn Env,
    pages: &[Page],
    root: &str,
    from: i64,
    to: i64,
) -> Result<Board, String> {
    Ok(count(
        pages,
        &env.members()?,
        &tally::between(env, from, to)?,
        root,
    ))
}

fn count(pages: &[Page], members: &[Member], fleets: &[DayFleet], root: &str) -> Board {
    let inside = subtree(pages, root);
    let by_eve: HashMap<(&str, i64), &str> = pages
        .iter()
        .filter_map(|p| Some(((p.kind.as_str(), p.eve_id?), p.id.as_str())))
        .collect();
    let mut board = Board::default();
    let mut flown: HashMap<&str, u32> = HashMap::new();
    for f in fleets.iter().filter(|f| inside.contains(&f.page)) {
        board.fleets += 1;
        *board.kinds.entry(f.kind.clone()).or_default() += 1;
        for a in &f.who {
            *flown.entry(a).or_default() += 1;
        }
    }
    let mut corps: HashMap<i64, Corp> = HashMap::new();
    for m in members {
        // The coalition's own page has everyone, also members with no page of their own.
        let top = pages.iter().any(|p| p.id == root && p.parent.is_none());
        if !top && !home(&by_eve, m).is_some_and(|h| inside.contains(h)) {
            continue;
        }
        let n = flown.get(m.account.as_str()).copied().unwrap_or(0);
        if let Some((id, name)) = &m.corporation {
            let c = corps.entry(*id).or_insert_with(|| Corp {
                id: *id,
                name: name.clone(),
                members: 0,
                active: 0,
                seats: 0,
            });
            c.members += 1;
            c.active += u32::from(n > 0);
            c.seats += n;
        }
        if n > 0 {
            board.pilots.push(Pilot {
                account: m.account.clone(),
                name: m.name.clone(),
                character_id: m.character_id,
                corporation: m.corporation.as_ref().and_then(|c| c.1.clone()),
                fleets: n,
                place: 0,
            });
        }
    }
    board
        .pilots
        .sort_by(|a, b| b.fleets.cmp(&a.fleets).then_with(|| a.name.cmp(&b.name)));
    let mut place = 0;
    for i in 0..board.pilots.len() {
        if i == 0 || board.pilots[i].fleets != board.pilots[i - 1].fleets {
            place = i as u32 + 1;
        }
        board.pilots[i].place = place;
    }
    board.corps = corps.into_values().collect();
    board
        .corps
        .sort_by(|a, b| b.seats.cmp(&a.seats).then_with(|| a.id.cmp(&b.id)));
    board
}
