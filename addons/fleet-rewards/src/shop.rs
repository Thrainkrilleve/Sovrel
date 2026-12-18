// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The store: items, stock and orders.
//!
//! Placing an order is one conditional batch: the balance and the stock are checked to be what
//! was read, the coins move to `held`, a `redeem` entry is appended, the stock drops and the
//! order is written with its code (`R3V-` and 8 letters and digits). An officer claims it,
//! hands the item over in game with the code in the contract's description, and marks it
//! delivered. A cancel (by the pilot, before it's claimed) or a reject (by an officer, with a
//! reason) gives the coins and the unit back. Nobody fulfils their own order.

use crate::env::{Caller, Check, Env, Op};
use crate::model::*;
use crate::store::{self, Move};
use crate::transfers::new_id;
use serde::Deserialize;

pub fn items_key(page: &str) -> String {
    format!("items/{page}")
}

pub fn stock_key(page: &str, item: &str) -> String {
    format!("stock/{page}/{item}")
}

fn bought_key(page: &str, item: &str, account: &str) -> String {
    format!("bought/{page}/{item}/{account}")
}

pub fn order_key(page: &str, code: &str) -> String {
    format!("order/{page}/{code}")
}

fn queue_key(page: &str, code: &str) -> String {
    format!("queue/{page}/{code}")
}

pub fn items<E: Env>(env: &E, page: &str) -> Result<Vec<Item>, String> {
    Ok(store::read::<Items, _>(env, &items_key(page))?
        .unwrap_or_default()
        .items)
}

/// Units left of an item; none for unlimited.
pub fn stock<E: Env>(env: &E, page: &str, item: &Item) -> Result<Option<i64>, String> {
    if item.stock.is_none() {
        return Ok(None);
    }
    Ok(Some(
        store::read::<i64, _>(env, &stock_key(page, &item.id))?.unwrap_or(0),
    ))
}

/// What an officer sends to add or change an item.
#[derive(Deserialize, Debug, Clone)]
pub struct ItemInput {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub type_id: Option<i64>,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub fit: String,
    pub price: i64,
    /// Units left now; none for unlimited.
    #[serde(default)]
    pub stock: Option<i64>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub collect_at: String,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default)]
    pub featured: bool,
}

fn yes() -> bool {
    true
}

fn too_long(s: &str, max: usize) -> bool {
    s.chars().count() > max
}

pub fn save_item<E: Env>(env: &mut E, p: &Program, input: ItemInput) -> Result<Item, String> {
    let name = input.name.trim().to_string();
    if name.is_empty() || too_long(&name, 100) {
        return Err("The name must be 1 to 100 characters".into());
    }
    if !(1..=1_000_000).contains(&input.price) {
        return Err("The price must be 1 to 1,000,000 coins".into());
    }
    if input.stock.is_some_and(|s| !(0..=100_000).contains(&s)) {
        return Err("Stock must be 0 to 100,000".into());
    }
    if input.limit.is_some_and(|l| !(1..=1000).contains(&l)) {
        return Err("The limit per pilot must be 1 to 1,000".into());
    }
    if !input.category.is_empty() && !p.categories.contains(&input.category) {
        return Err(format!(
            "'{}' isn't one of the program's categories",
            input.category
        ));
    }
    if too_long(&input.description, 2000)
        || too_long(&input.fit, 10_000)
        || too_long(&input.collect_at, 200)
    {
        return Err("The description, fit or collection place is too long".into());
    }
    let key = items_key(&p.page);
    let now = env.now();
    let new_id = new_id(env, 8);
    for _ in 0..20 {
        let (mut list, check): (Items, Check) = store::read_raw(env, &key)?;
        let id = input.id.clone().unwrap_or_else(|| new_id.clone());
        let existing = list.items.iter().position(|i| i.id == id);
        if input.id.is_some() && existing.is_none() {
            return Err("No such item".into());
        }
        if existing.is_none() && list.items.len() >= 500 {
            return Err("A store holds at most 500 items".into());
        }
        let item = Item {
            id: id.clone(),
            name: name.clone(),
            type_id: input.type_id.filter(|t| *t > 0),
            category: input.category.clone(),
            description: input.description.trim().to_string(),
            fit: input.fit.trim().to_string(),
            price: input.price,
            stock: input.stock,
            limit: input.limit,
            collect_at: input.collect_at.trim().to_string(),
            visible: input.visible,
            featured: input.featured,
            created_at: existing.map_or(now, |i| list.items[i].created_at),
        };
        match existing {
            Some(i) => list.items[i] = item.clone(),
            None => list.items.push(item.clone()),
        }
        let stock = match input.stock {
            Some(n) => store::set(&stock_key(&p.page, &id), &n),
            None => Op::Delete(stock_key(&p.page, &id)),
        };
        if env.batch_if(vec![check], vec![store::set(&key, &list), stock])? {
            return Ok(item);
        }
    }
    Err("Too many changes at once; try again".into())
}

/// Places an order for one unit.
pub fn order<E: Env>(
    env: &mut E,
    p: &Program,
    caller: &Caller,
    item_id: &str,
) -> Result<Order, String> {
    let item = items(env, &p.page)?
        .into_iter()
        .find(|i| i.id == item_id && i.visible)
        .ok_or("That item isn't in the store")?;
    let now = env.now();
    let code = format!("R3V-{}", new_id(env, 8));
    let order = Order {
        code: code.clone(),
        page: p.page.clone(),
        item: item.id.clone(),
        item_name: item.name.clone(),
        type_id: item.type_id,
        price: item.price,
        account: caller.account.clone(),
        name: caller.name.clone(),
        collect_at: item.collect_at.clone(),
        state: "placed".into(),
        claimed_by: None,
        claimed_by_name: None,
        reason: None,
        at: now,
        updated_at: now,
        mine_key: format!(
            "myorder/{}/{}/{}-{code}",
            caller.account,
            p.page,
            time_key(now)
        ),
    };
    let mut entry = Entry::new("redeem", -item.price, now);
    entry.order = Some(code.clone());
    entry.note = Some(item.name.clone());
    let m = Move {
        page: p.page.clone(),
        account: caller.account.clone(),
        coins: -item.price,
        held: item.price,
        entry: Some(entry),
        need_coins: true,
    };
    let okey = order_key(&p.page, &code);
    store::apply(env, &m, |env| {
        let mut checks = vec![Check::Absent(okey.clone())];
        let mut ops = vec![
            store::set(&okey, &order),
            store::set(&queue_key(&p.page, &code), &1),
            store::set(&order.mine_key, &1),
        ];
        if item.stock.is_some() {
            let skey = stock_key(&p.page, &item.id);
            let (left, check): (i64, Check) = store::read_raw(env, &skey)?;
            if left < 1 {
                return Err("Out of stock".into());
            }
            checks.push(check);
            ops.push(store::set(&skey, &(left - 1)));
        }
        let bkey = bought_key(&p.page, &item.id, &caller.account);
        let (count, check): (i64, Check) = store::read_raw(env, &bkey)?;
        if item.limit.is_some_and(|l| count >= l) {
            return Err(format!(
                "You can order at most {} of these",
                item.limit.unwrap_or(0)
            ));
        }
        checks.push(check);
        ops.push(store::set(&bkey, &(count + 1)));
        Ok(Some((checks, ops)))
    })?;
    env.audit(
        "order_place",
        &code,
        serde_json::json!({ "program": p.page, "item": item.name, "price": item.price }),
    );
    Ok(order)
}

/// What happens to an order.
pub enum Step<'a> {
    Cancel(&'a Caller),
    Claim(&'a Caller),
    Unclaim(&'a Caller),
    Deliver(&'a Caller),
    Reject(&'a Caller, String),
}

pub fn step<E: Env>(env: &mut E, page: &str, code: &str, step: Step) -> Result<Order, String> {
    let okey = order_key(page, code);
    let o: Order = store::read(env, &okey)?.ok_or("No such order")?;
    let now = env.now();
    let mut next = o.clone();
    next.updated_at = now;
    let (who, action) = match &step {
        Step::Cancel(c) => {
            if c.account != o.account {
                return Err("Only the pilot who placed an order can cancel it".into());
            }
            if o.state != "placed" {
                return Err("An officer has claimed this order; ask them to reject it".into());
            }
            next.state = "cancelled".into();
            (*c, "order_cancel")
        }
        Step::Claim(c) | Step::Unclaim(c) | Step::Deliver(c) | Step::Reject(c, _)
            if c.account == o.account =>
        {
            return Err("You can't fulfil your own order".into());
        }
        Step::Claim(c) => {
            if o.state != "placed" {
                return Err(format!("This order is already {}", o.state));
            }
            next.state = "claimed".into();
            next.claimed_by = Some(c.account.clone());
            next.claimed_by_name = c.name.clone();
            (*c, "order_claim")
        }
        Step::Unclaim(c) => {
            if o.state != "claimed" {
                return Err("Only a claimed order goes back to the queue".into());
            }
            next.state = "placed".into();
            next.claimed_by = None;
            next.claimed_by_name = None;
            (*c, "order_unclaim")
        }
        Step::Deliver(c) => {
            if o.state != "claimed" {
                return Err("Claim the order before marking it delivered".into());
            }
            next.state = "delivered".into();
            (*c, "order_deliver")
        }
        Step::Reject(c, reason) => {
            if !o.is_open() {
                return Err(format!("This order is already {}", o.state));
            }
            let reason = reason.trim();
            if reason.is_empty() {
                return Err("Give a reason".into());
            }
            next.state = "rejected".into();
            next.reason = Some(reason.to_string());
            (*c, "order_reject")
        }
    };
    let closes = !next.is_open();
    let refund = next.state == "cancelled" || next.state == "rejected";
    let build = |env: &E| -> Result<Option<crate::store::Extra>, String> {
        let Some(raw) = env.get(&okey)? else {
            return Ok(None);
        };
        let current: Order = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
        if current.state != o.state {
            return Ok(None);
        }
        let mut checks = vec![Check::Equals(okey.clone(), raw)];
        let mut ops = vec![store::set(&okey, &next)];
        if closes {
            ops.push(Op::Delete(queue_key(page, code)));
        }
        if refund {
            let items = items(env, page)?;
            if items.iter().any(|i| i.id == o.item && i.stock.is_some()) {
                let skey = stock_key(page, &o.item);
                let (left, check): (i64, Check) = store::read_raw(env, &skey)?;
                checks.push(check);
                ops.push(store::set(&skey, &(left + 1)));
            }
            let bkey = bought_key(page, &o.item, &o.account);
            let (count, check): (i64, Check) = store::read_raw(env, &bkey)?;
            checks.push(check);
            ops.push(store::set(&bkey, &(count - 1).max(0)));
        }
        Ok(Some((checks, ops)))
    };
    let applied = if closes {
        let entry = refund.then(|| {
            let mut e = Entry::new("refund", o.price, now);
            e.order = Some(o.code.clone());
            e.by = Some(who.account.clone());
            e.by_name = who.name.clone();
            e.note = Some(match &next.reason {
                Some(r) => format!("{} rejected: {r}", o.item_name),
                None => format!("{} cancelled", o.item_name),
            });
            e
        });
        let m = Move {
            page: page.into(),
            account: o.account.clone(),
            coins: if refund { o.price } else { 0 },
            held: -o.price,
            entry,
            need_coins: false,
        };
        store::apply(env, &m, build)?.is_some()
    } else {
        // Claiming moves no coins: only the order changes.
        let mut done = false;
        for _ in 0..20 {
            match build(env)? {
                None => break,
                Some((checks, ops)) => {
                    if env.batch_if(checks, ops)? {
                        done = true;
                        break;
                    }
                }
            }
        }
        done
    };
    if !applied {
        return Err("Someone else just changed this order".into());
    }
    env.audit(
        action,
        code,
        serde_json::json!({ "program": page, "item": o.item_name, "price": o.price, "pilot": o.account, "reason": next.reason }),
    );
    Ok(next)
}

/// Open orders of a program, oldest first.
pub fn queue<E: Env>(env: &E, page: &str) -> Result<Vec<Order>, String> {
    let prefix = format!("queue/{page}/");
    let mut out = Vec::new();
    for k in store::keys(env, &prefix)? {
        if let Some(o) = store::read::<Order, _>(env, &order_key(page, &k[prefix.len()..]))? {
            out.push(o);
        }
    }
    out.sort_by_key(|o| o.at);
    Ok(out)
}

/// A pilot's latest orders in a program, newest first.
pub fn mine<E: Env>(
    env: &E,
    account: &str,
    page: &str,
    limit: usize,
) -> Result<Vec<Order>, String> {
    let prefix = format!("myorder/{account}/{page}/");
    let keys = store::keys(env, &prefix)?;
    let mut out = Vec::new();
    for k in keys.iter().rev().take(limit) {
        // `<time>-<code>`; the code itself has a dash.
        let code = k[prefix.len()..].split_once('-').map_or("", |(_, c)| c);
        if let Some(o) = store::read::<Order, _>(env, &order_key(page, code))? {
            out.push(o);
        }
    }
    Ok(out)
}
