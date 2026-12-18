// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Transfers and gifts between members of one program.
//!
//! The sender asks; the coins leave their balance at once and are held, so they can't be spent
//! twice. An approver (not the sender or the receiver) approves, and the receiver gets them,
//! or rejects with a reason, and the sender gets them back. The sender can cancel while it
//! waits, and a transfer nobody answers within 14 days goes back by itself.

use crate::env::{Caller, Check, Env, Op};
use crate::model::*;
use crate::store::{self, Move};
use serde::Serialize;

pub fn key(page: &str, id: &str) -> String {
    format!("transfer/{page}/{id}")
}

fn queue_key(page: &str, id: &str) -> String {
    format!("tqueue/{page}/{id}")
}

/// A short random id.
pub fn new_id<E: Env>(env: &mut E, len: usize) -> String {
    const ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
    let mut n = env.random();
    (0..len)
        .map(|i| {
            if i % 12 == 11 {
                n = env.random();
            }
            let c = ALPHABET[(n % ALPHABET.len() as u64) as usize] as char;
            n /= ALPHABET.len() as u64;
            c
        })
        .collect()
}

pub struct Ask<'a> {
    pub program: &'a Program,
    pub from: &'a Caller,
    pub to: &'a str,
    pub to_name: Option<String>,
    pub amount: i64,
    pub note: String,
}

pub fn request<E: Env>(env: &mut E, a: Ask) -> Result<Transfer, String> {
    let p = a.program;
    if a.amount < 1 {
        return Err("Send at least 1 coin".into());
    }
    if a.amount > p.transfer_cap {
        return Err(format!(
            "This program lets one transfer carry at most {} coins",
            p.transfer_cap
        ));
    }
    if a.to == a.from.account {
        return Err("You can't send coins to yourself".into());
    }
    if a.note.chars().count() > 200 {
        return Err("Keep the note under 200 characters".into());
    }
    let now = env.now();
    let id = new_id(env, 10);
    let t = Transfer {
        id: id.clone(),
        page: p.page.clone(),
        from: a.from.account.clone(),
        from_name: a.from.name.clone(),
        to: a.to.to_string(),
        to_name: a.to_name,
        amount: a.amount,
        note: a.note.trim().to_string(),
        state: "pending".into(),
        decided_by: None,
        decided_by_name: None,
        reason: None,
        at: now,
        updated_at: now,
        from_key: format!(
            "mytransfer/{}/{}/{}-{id}",
            a.from.account,
            p.page,
            time_key(now)
        ),
        to_key: format!("mytransfer/{}/{}/{}-{id}", a.to, p.page, time_key(now)),
    };
    let mut entry = Entry::new("transfer_out", -a.amount, now);
    entry.transfer = Some(id.clone());
    entry.note = Some(match &t.to_name {
        Some(n) => format!("To {n}: waiting for approval"),
        None => "Waiting for approval".into(),
    });
    let m = Move {
        page: p.page.clone(),
        account: a.from.account.clone(),
        coins: -a.amount,
        held: a.amount,
        entry: Some(entry),
        need_coins: true,
    };
    let k = key(&p.page, &id);
    store::apply(env, &m, |_| {
        Ok(Some((
            vec![Check::Absent(k.clone())],
            vec![
                store::set(&k, &t),
                store::set(&queue_key(&t.page, &t.id), &1),
                store::set(&t.from_key, &1),
                store::set(&t.to_key, &1),
            ],
        )))
    })?;
    env.audit(
        "transfer_request",
        &t.id,
        serde_json::json!({ "program": t.page, "to": t.to, "amount": t.amount }),
    );
    Ok(t)
}

/// Who closes a transfer and how.
pub enum Outcome<'a> {
    Approve(&'a Caller),
    Reject(&'a Caller, String),
    Cancel(&'a Caller),
    Expire,
}

pub fn finish<E: Env>(env: &mut E, page: &str, id: &str, how: Outcome) -> Result<Transfer, String> {
    let k = key(page, id);
    let now = env.now();
    let (state, who, reason) = match &how {
        Outcome::Approve(c) => ("approved", Some(*c), None),
        Outcome::Reject(c, r) => {
            if r.trim().is_empty() {
                return Err("Give a reason".into());
            }
            ("rejected", Some(*c), Some(r.trim().to_string()))
        }
        Outcome::Cancel(c) => ("cancelled", Some(*c), None),
        Outcome::Expire => ("expired", None, None),
    };
    let t: Transfer = store::read(env, &k)?.ok_or("No such transfer")?;
    if t.state != "pending" {
        return Err(format!("This transfer is already {}", t.state));
    }
    match &how {
        Outcome::Approve(c) | Outcome::Reject(c, _) if c.account == t.from || c.account == t.to => {
            return Err("You can't decide a transfer you send or receive".into());
        }
        Outcome::Cancel(c) if c.account != t.from => {
            return Err("Only the sender can cancel a transfer".into());
        }
        _ => {}
    }
    let mut done = t.clone();
    done.state = state.into();
    done.updated_at = now;
    done.decided_by = who.map(|c| c.account.clone());
    done.decided_by_name = who.and_then(|c| c.name.clone());
    done.reason = reason.clone();
    // Credit the receiver, or give the sender back, in the same step as closing the transfer.
    let (account, kind, note) = if state == "approved" {
        let from = t.from_name.clone().unwrap_or_else(|| "a pilot".into());
        let note = if t.note.is_empty() {
            format!("From {from}")
        } else {
            format!("From {from}: {}", t.note)
        };
        (t.to.clone(), "transfer_in", note)
    } else {
        let note = match (state, &reason) {
            ("rejected", Some(r)) => format!("Transfer rejected: {r}"),
            ("expired", _) => "Transfer not answered in 14 days".into(),
            _ => "Transfer cancelled".into(),
        };
        (t.from.clone(), "transfer_refund", note)
    };
    let mut entry = Entry::new(kind, t.amount, now);
    entry.transfer = Some(t.id.clone());
    entry.by = who.map(|c| c.account.clone());
    entry.by_name = who.and_then(|c| c.name.clone());
    entry.note = Some(note);
    let refund = state != "approved";
    let m = Move {
        page: page.into(),
        account,
        coins: t.amount,
        held: if refund { -t.amount } else { 0 },
        entry: Some(entry),
        need_coins: false,
    };
    let applied = store::apply(env, &m, |env| {
        let Some(raw) = env.get(&k)? else {
            return Ok(None);
        };
        let now: Transfer = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
        if now.state != "pending" {
            return Ok(None);
        }
        Ok(Some((
            vec![Check::Equals(k.clone(), raw)],
            vec![store::set(&k, &done), Op::Delete(queue_key(page, id))],
        )))
    })?;
    if applied.is_none() {
        return Err("This transfer was just decided by someone else".into());
    }
    if !refund {
        // The sender's coins were held; they're gone now.
        let m = Move {
            page: page.into(),
            account: t.from.clone(),
            coins: 0,
            held: -t.amount,
            entry: None,
            need_coins: false,
        };
        store::apply(env, &m, |_| Ok(Some((vec![], vec![]))))?;
    }
    env.audit(
        &format!("transfer_{state}"),
        &t.id,
        serde_json::json!({ "program": page, "from": t.from, "to": t.to, "amount": t.amount, "reason": reason }),
    );
    Ok(done)
}

/// Returns transfers that waited too long.
pub fn expire<E: Env>(env: &mut E, page: &str) -> Result<u32, String> {
    let now = env.now();
    let prefix = format!("tqueue/{page}/");
    let mut n = 0;
    for k in store::keys(env, &prefix)? {
        let id = &k[prefix.len()..];
        if let Some(t) = store::read::<Transfer, _>(env, &key(page, id))?
            && t.state == "pending"
            && t.at + TRANSFER_DAYS * DAY < now
            && finish(env, page, id, Outcome::Expire).is_ok()
        {
            n += 1;
        }
    }
    Ok(n)
}

#[derive(Serialize)]
pub struct Listed {
    pub transfers: Vec<Transfer>,
}

/// Pending transfers of a program, oldest first.
pub fn queue<E: Env>(env: &E, page: &str) -> Result<Vec<Transfer>, String> {
    let prefix = format!("tqueue/{page}/");
    let mut out = Vec::new();
    for k in store::keys(env, &prefix)? {
        if let Some(t) = store::read::<Transfer, _>(env, &key(page, &k[prefix.len()..]))? {
            out.push(t);
        }
    }
    out.sort_by_key(|t| t.at);
    Ok(out)
}

/// A pilot's latest transfers in a program, newest first.
pub fn mine<E: Env>(
    env: &E,
    account: &str,
    page: &str,
    limit: usize,
) -> Result<Vec<Transfer>, String> {
    let prefix = format!("mytransfer/{account}/{page}/");
    let keys = store::keys(env, &prefix)?;
    let mut out = Vec::new();
    for k in keys.iter().rev().take(limit) {
        let id = k[prefix.len()..].split_once('-').map_or("", |(_, id)| id);
        if let Some(t) = store::read::<Transfer, _>(env, &key(page, id))? {
            out.push(t);
        }
    }
    Ok(out)
}
