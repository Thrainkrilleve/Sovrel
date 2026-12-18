// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The `earn` job, every 5 minutes.
//!
//! For each program that's on, it reads the fleets posted for the program's page and the pages
//! under it, and for each fleet that ended more than the hold time ago:
//!
//! - pays the fleet's coins once to every account with a PAP that is a member of the program's
//!   page, however many of its characters were there (`earn/<page>/<fleet>/<account>`);
//! - takes the coins back from an account whose PAPs on that fleet were all removed, while the
//!   fleet is less than 30 days old (`rev/<page>/<fleet>/<account>`). After 30 days a fleet's
//!   coins are final, so Sovrel deleting fleets after a year never takes coins back.
//!
//! The first pass of a program reaches back to its backfill date (90 days before it was turned
//! on, by default); later passes read the last 32 days. A pass that runs out of time saves
//! where it was and carries on next time; payouts are idempotent, so reading a fleet twice
//! pays nothing twice.
//!
//! A fleet that is deleted or vanishes keeps its coins: there is no clawback. That covers a
//! fleet deleted in Sovrel, one moved to a page outside the program, and one the admin moved
//! out of the add-on's chosen pages (which looks the same as a deleted one). Only removed PAPs,
//! on a fleet that is still there, take coins back. Officers can adjust by hand.
//!
//! The job also returns transfers nobody answered within 14 days.

use crate::env::{Check, Env, Fleet, Roles};
use crate::model::*;
use crate::store::{self, Move};
use crate::transfers;
use std::collections::{BTreeSet, HashMap, HashSet};

/// Seconds of work per run, leaving room inside the 60 second job limit.
pub const BUDGET_SECS: f64 = 40.0;

pub fn programs<E: Env>(env: &E) -> Result<Vec<Program>, String> {
    let mut out = Vec::new();
    for key in store::keys(env, "program/")? {
        if let Some(p) = store::read::<Program, _>(env, &key)? {
            out.push(p);
        }
    }
    Ok(out)
}

/// A page and every page under it.
pub fn under(pages: &[crate::env::Page], top: &str) -> HashSet<String> {
    let mut out: HashSet<String> = HashSet::from([top.to_string()]);
    loop {
        let before = out.len();
        for p in pages {
            if p.parent.as_ref().is_some_and(|parent| out.contains(parent)) {
                out.insert(p.id.clone());
            }
        }
        if out.len() == before {
            return out;
        }
    }
}

pub struct Run<'a, E: Env> {
    pub env: &'a mut E,
    roles: HashMap<String, Roles>,
    pub paid: u64,
    pub reversed: u64,
}

impl<'a, E: Env> Run<'a, E> {
    pub fn new(env: &'a mut E) -> Self {
        Run {
            env,
            roles: HashMap::new(),
            paid: 0,
            reversed: 0,
        }
    }

    fn is_member(&mut self, account: &str, page: &str) -> bool {
        if !self.roles.contains_key(account) {
            // Sovrel refuses the roles of someone who is no longer a member (a Guest, or a
            // disabled account): they don't earn, and the job carries on.
            let r = self.env.roles(account).unwrap_or_default();
            self.roles.insert(account.to_string(), r);
        }
        self.roles[account].member_of.iter().any(|p| p == page)
    }
}

pub fn run<E: Env>(env: &mut E) -> Result<(), String> {
    let list: Vec<Program> = programs(env)?.into_iter().filter(|p| p.enabled).collect();
    let mut run = Run::new(env);
    if !list.is_empty() {
        let pages = run.env.pages()?;
        for p in &list {
            if run.env.elapsed() > BUDGET_SECS {
                break;
            }
            let scope = under(&pages, &p.page);
            pass(&mut run, p, &scope)?;
        }
    }
    let (paid, reversed) = (run.paid, run.reversed);
    if paid + reversed > 0 {
        env.log(&format!("Paid {paid} fleet payouts, took back {reversed}"));
    }
    for p in &list {
        transfers::expire(env, &p.page)?;
    }
    Ok(())
}

/// One pass over a program's fleets, or as much of it as fits in the time left.
pub fn pass<E: Env>(run: &mut Run<E>, p: &Program, scope: &HashSet<String>) -> Result<(), String> {
    let now = run.env.now();
    let scan_key = format!("scan/{}", p.page);
    let mut scan: Scan = store::read(run.env, &scan_key)?.unwrap_or_default();
    // A fleet can start well before it ends, so read a little further back.
    let window = if scan.backfill_done {
        now - (FINAL_DAYS + 2) * DAY
    } else {
        p.backfill_from - 2 * DAY
    };
    let since = match (&scan.cursor, scan.since) {
        (Some(_), Some(s)) => s,
        _ => window,
    };
    let mut cursor = scan.cursor.clone();
    loop {
        let (fleets, next) = run.env.fleets(since, cursor.clone())?;
        for f in fleets.iter().filter(|f| scope.contains(&f.page)) {
            fleet(run, p, f, &scan)?;
        }
        if run.env.elapsed() > BUDGET_SECS && next.is_some() {
            // Carry on from the next lot next time.
            scan.cursor = next;
            scan.since = Some(since);
            scan.last_run = Some(now);
            return store::write(run.env, &scan_key, &scan);
        }
        match next {
            Some(n) => cursor = Some(n),
            None => break,
        }
    }
    scan.backfill_done = true;
    scan.cursor = None;
    scan.since = None;
    scan.last_run = Some(now);
    store::write(run.env, &scan_key, &scan)
}

/// Pays or takes back one fleet's coins.
fn fleet<E: Env>(run: &mut Run<E>, p: &Program, f: &Fleet, scan: &Scan) -> Result<(), String> {
    let now = run.env.now();
    let Some(ended) = f.ended_at else {
        return Ok(());
    };
    if ended < p.backfill_from || ended + i64::from(p.hold_hours) * 3600 > now {
        return Ok(());
    }
    // Final after 30 days, except on the program's first pass, which pays its backfill.
    let open = ended >= now - FINAL_DAYS * DAY;
    if !open && scan.backfill_done {
        return Ok(());
    }
    let paps = run.env.paps(&f.id)?;
    let pilots: BTreeSet<i64> = paps.iter().map(|p| p.character_id).collect();
    let accounts: BTreeSet<String> = if pilots.len() >= p.min_pilots as usize {
        paps.iter().filter_map(|p| p.account.clone()).collect()
    } else {
        BTreeSet::new()
    };
    let rate = i64::from(p.rate(&f.kind, ended));
    if rate > 0 {
        for account in &accounts {
            let earn = format!("earn/{}/{}/{account}", p.page, f.id);
            let rev = format!("rev/{}/{}/{account}", p.page, f.id);
            if run.env.get(&earn)?.is_some() || !run.is_member(account, &p.page) {
                continue;
            }
            let mut entry = Entry::new("earn", rate, now);
            entry.fleet = Some(f.id.clone());
            entry.fleet_name = Some(f.name.clone());
            let marker = Paid {
                amount: rate,
                at: now,
            };
            let m = Move {
                page: p.page.clone(),
                account: account.clone(),
                coins: rate,
                held: 0,
                entry: Some(entry),
                need_coins: false,
            };
            let done = store::apply(run.env, &m, |env| {
                // Another run may have paid it since.
                if env.get(&earn)?.is_some() || env.get(&rev)?.is_some() {
                    return Ok(None);
                }
                Ok(Some((
                    vec![Check::Absent(earn.clone()), Check::Absent(rev.clone())],
                    vec![store::set(&earn, &marker)],
                )))
            })?;
            if done.is_some() {
                run.paid += 1;
            }
        }
    }
    if !open {
        return Ok(());
    }
    // Payouts whose PAPs are gone, or whose fleet fell below the minimum.
    let prefix = format!("earn/{}/{}/", p.page, f.id);
    for key in store::keys(run.env, &prefix)? {
        let account = key[prefix.len()..].to_string();
        if accounts.contains(&account) {
            continue;
        }
        let rev = format!("rev/{}/{}/{account}", p.page, f.id);
        if run.env.get(&rev)?.is_some() {
            continue;
        }
        let Some(paid) = store::read::<Paid, _>(run.env, &key)? else {
            continue;
        };
        let mut entry = Entry::new("reverse", -paid.amount, now);
        entry.fleet = Some(f.id.clone());
        entry.fleet_name = Some(f.name.clone());
        entry.note = Some("PAP removed".into());
        let m = Move {
            page: p.page.clone(),
            account,
            coins: -paid.amount,
            held: 0,
            entry: Some(entry),
            need_coins: false,
        };
        let marker = Paid {
            amount: paid.amount,
            at: now,
        };
        let done = store::apply(run.env, &m, |env| {
            if env.get(&rev)?.is_some() {
                return Ok(None);
            }
            Ok(Some((
                vec![Check::Absent(rev.clone())],
                vec![store::set(&rev, &marker)],
            )))
        })?;
        if done.is_some() {
            run.reversed += 1;
        }
    }
    Ok(())
}
