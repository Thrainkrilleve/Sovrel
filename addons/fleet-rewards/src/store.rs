// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Reading and writing JSON values, and moving coins.
//!
//! Every coin movement is one conditional batch that checks the balance is still what was
//! read, writes the new balance and appends a ledger entry, along with whatever else the
//! movement needs (an order, a payout marker, stock). If another request got there first the
//! batch fails and the movement is tried again from a fresh read.

use crate::env::{Check, Env, Op};
use crate::model::{Balance, Entry, bal_key, ledger_key};
use serde::{Serialize, de::DeserializeOwned};

/// Tries before a busy key gives up.
const TRIES: usize = 20;

pub fn read<T: DeserializeOwned, E: Env>(env: &E, key: &str) -> Result<Option<T>, String> {
    match env.get(key)? {
        Some(v) => serde_json::from_slice(&v)
            .map(Some)
            .map_err(|e| format!("{key} is unreadable: {e}")),
        None => Ok(None),
    }
}

/// A value and its bytes as stored, for a check that it hasn't changed.
pub fn read_raw<T: DeserializeOwned + Default, E: Env>(
    env: &E,
    key: &str,
) -> Result<(T, Check), String> {
    match env.get(key)? {
        Some(v) => {
            let t = serde_json::from_slice(&v).map_err(|e| format!("{key} is unreadable: {e}"))?;
            Ok((t, Check::Equals(key.into(), v)))
        }
        None => Ok((T::default(), Check::Absent(key.into()))),
    }
}

pub fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    serde_json::to_vec(value).expect("model types serialize")
}

pub fn set<T: Serialize>(key: &str, value: &T) -> Op {
    Op::Set(key.into(), bytes(value))
}

/// Writes one value with no conditions.
pub fn write<T: Serialize, E: Env>(env: &mut E, key: &str, value: &T) -> Result<(), String> {
    if env.batch_if(vec![], vec![set(key, value)])? {
        Ok(())
    } else {
        Err("Storage refused the write".into())
    }
}

/// Every key under a prefix, in order.
pub fn keys<E: Env>(env: &E, prefix: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let page = env.list(prefix, after.as_deref(), 1000)?;
        let full = page.len() == 1000;
        after = page.last().cloned();
        out.extend(page);
        if !full {
            return Ok(out);
        }
    }
}

/// One change to a pilot's balance.
pub struct Move {
    pub page: String,
    pub account: String,
    /// Change to spendable coins.
    pub coins: i64,
    /// Change to coins held by pending orders and transfers.
    pub held: i64,
    /// The ledger entry, when coins change hands; none when only `held` moves.
    pub entry: Option<Entry>,
    /// Refuse when spendable coins would go below zero.
    pub need_coins: bool,
}

/// What a movement adds to its batch, built afresh on each try. `Ok(None)` means the
/// movement no longer applies (a payout already made, an order no longer open): nothing is
/// written.
pub type Extra = (Vec<Check>, Vec<Op>);

/// Moves coins. Returns the new balance, or none when `extra` said the move no longer applies.
pub fn apply<E: Env>(
    env: &mut E,
    m: &Move,
    mut extra: impl FnMut(&E) -> Result<Option<Extra>, String>,
) -> Result<Option<Balance>, String> {
    let key = bal_key(&m.page, &m.account);
    for _ in 0..TRIES {
        let Some((mut checks, mut ops)) = extra(env)? else {
            return Ok(None);
        };
        let (mut bal, check): (Balance, Check) = read_raw(env, &key)?;
        bal.coins += m.coins;
        bal.held = (bal.held + m.held).max(0);
        if m.need_coins && bal.coins < 0 {
            return Err(format!("Not enough R3V-Coin: you need {} more", -bal.coins));
        }
        if let Some(entry) = &m.entry {
            ops.push(set(&ledger_key(&m.page, &m.account, bal.seq), entry));
            bal.seq += 1;
        }
        ops.push(set(&key, &bal));
        checks.push(check);
        if env.batch_if(checks, ops)? {
            return Ok(Some(bal));
        }
    }
    Err("Too many changes at once; try again".into())
}
