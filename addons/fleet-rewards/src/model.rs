// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! What the add-on keeps in its storage, and the keys it keeps it under.
//!
//! | Key | Holds | Written |
//! |---|---|---|
//! | `program/<page>` | a program's settings | plain |
//! | `scan/<page>` | how far the earning job has read | plain |
//! | `bal/<page>/<account>` | balance, coins held and the next ledger number | conditional |
//! | `ledger/<page>/<account>/<seq>` | one coin movement | append-only |
//! | `earn/<page>/<fleet>/<account>` | a fleet paid to an account | append-only |
//! | `rev/<page>/<fleet>/<account>` | that payout taken back | append-only |
//! | `items/<page>` | the store's items | conditional |
//! | `stock/<page>/<item>` | units left of an item with limited stock | conditional |
//! | `bought/<page>/<item>/<account>` | how many a pilot ordered, for per-pilot limits | conditional |
//! | `order/<page>/<code>` | an order and its state | conditional |
//! | `queue/<page>/<code>` | an open order, for the order queue | with the order |
//! | `myorder/<account>/<page>/<time>-<code>` | a pilot's orders, oldest first | with the order |
//! | `transfer/<page>/<id>` | a transfer and its state | conditional |
//! | `tqueue/<page>/<id>` | a pending transfer, for the transfer queue | with the transfer |
//! | `mytransfer/<account>/<page>/<time>-<id>` | a pilot's transfers, sent and received | with the transfer |

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Fleet types Sovrel knows.
pub const KINDS: &[&str] = &[
    "cta",
    "stratop",
    "roam",
    "home_defense",
    "mining",
    "training",
    "other",
];
/// Days a program pays back when it's turned on.
pub const BACKFILL_DAYS: i64 = 90;
/// After this a fleet's coins are final.
pub const FINAL_DAYS: i64 = 30;
/// A transfer nobody answers goes back to the sender after this.
pub const TRANSFER_DAYS: i64 = 14;
/// Most coins in one grant or adjustment.
pub const MAX_GRANT: i64 = 10_000;
/// Most coins one fleet type can pay.
pub const MAX_RATE: u32 = 100;
pub const DEFAULT_TRANSFER_CAP: i64 = 100;
pub const MAX_TRANSFER_CAP: i64 = 10_000;
pub const DAY: i64 = 86_400;

/// Coins per fleet type, from a time on. Rule changes apply to fleets that end after them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Rates {
    pub from: i64,
    pub per_kind: BTreeMap<String, u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Program {
    pub page: String,
    pub page_name: String,
    /// `corporation`, `alliance` or `coalition`.
    pub page_kind: String,
    pub enabled: bool,
    pub created_at: i64,
    pub created_by: String,
    /// Oldest first; the last one whose `from` is before a fleet's end applies.
    pub rates: Vec<Rates>,
    pub hold_hours: u32,
    pub min_pilots: u32,
    /// Fleets that ended before this aren't paid.
    pub backfill_from: i64,
    pub transfer_cap: i64,
    pub categories: Vec<String>,
}

impl Program {
    pub fn rate(&self, kind: &str, ended_at: i64) -> u32 {
        self.rates
            .iter()
            .rev()
            .find(|r| r.from <= ended_at)
            .or(self.rates.first())
            .and_then(|r| r.per_kind.get(kind).copied())
            .unwrap_or(1)
    }

    pub fn current_rates(&self) -> BTreeMap<String, u32> {
        let mut out: BTreeMap<String, u32> = KINDS.iter().map(|k| (k.to_string(), 1)).collect();
        if let Some(r) = self.rates.last() {
            out.extend(r.per_kind.clone());
        }
        out
    }
}

/// How far the earning job has read a program's fleets.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Scan {
    /// The first pass, back to `backfill_from`, is finished.
    pub backfill_done: bool,
    /// Where an unfinished pass stopped.
    pub cursor: Option<String>,
    pub since: Option<i64>,
    pub last_run: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Balance {
    pub coins: i64,
    /// Coins in pending orders and transfers, already taken from `coins`.
    pub held: i64,
    /// The next ledger entry's number.
    pub seq: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    /// `earn`, `reverse`, `grant`, `adjust`, `redeem`, `refund`, `transfer_out`, `transfer_in`
    /// or `transfer_refund`.
    pub kind: String,
    pub amount: i64,
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fleet: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fleet_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl Entry {
    pub fn new(kind: &str, amount: i64, at: i64) -> Self {
        Entry {
            kind: kind.into(),
            amount,
            at,
            fleet: None,
            fleet_name: None,
            order: None,
            transfer: None,
            by: None,
            by_name: None,
            note: None,
        }
    }
}

/// A payout marker: what a fleet paid an account.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Paid {
    pub amount: i64,
    pub at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub name: String,
    /// The EVE type, for its picture and price guide; none for free text.
    #[serde(default)]
    pub type_id: Option<i64>,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub description: String,
    /// A fit in EVE's text format, for doctrine ships.
    #[serde(default)]
    pub fit: String,
    pub price: i64,
    /// Units for sale; none for unlimited.
    #[serde(default)]
    pub stock: Option<i64>,
    /// Most units one pilot may order; none for no limit.
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub collect_at: String,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default)]
    pub featured: bool,
    #[serde(default)]
    pub created_at: i64,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Items {
    pub items: Vec<Item>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Order {
    pub code: String,
    pub page: String,
    pub item: String,
    pub item_name: String,
    #[serde(default)]
    pub type_id: Option<i64>,
    pub price: i64,
    pub account: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub collect_at: String,
    /// `placed`, `claimed`, `delivered`, `rejected` or `cancelled`.
    pub state: String,
    #[serde(default)]
    pub claimed_by: Option<String>,
    #[serde(default)]
    pub claimed_by_name: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    pub at: i64,
    pub updated_at: i64,
    /// Key of this order in the pilot's list.
    pub mine_key: String,
}

impl Order {
    pub fn is_open(&self) -> bool {
        self.state == "placed" || self.state == "claimed"
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Transfer {
    pub id: String,
    pub page: String,
    pub from: String,
    #[serde(default)]
    pub from_name: Option<String>,
    pub to: String,
    #[serde(default)]
    pub to_name: Option<String>,
    pub amount: i64,
    #[serde(default)]
    pub note: String,
    /// `pending`, `approved`, `rejected`, `cancelled` or `expired`.
    pub state: String,
    #[serde(default)]
    pub decided_by: Option<String>,
    #[serde(default)]
    pub decided_by_name: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    pub at: i64,
    pub updated_at: i64,
    pub from_key: String,
    pub to_key: String,
}

pub fn bal_key(page: &str, account: &str) -> String {
    format!("bal/{page}/{account}")
}

pub fn ledger_key(page: &str, account: &str, seq: u64) -> String {
    format!("ledger/{page}/{account}/{seq:010}")
}

/// Time as a fixed-width key part, so keys sort by time.
pub fn time_key(t: i64) -> String {
    format!("{:012}", t.max(0))
}
