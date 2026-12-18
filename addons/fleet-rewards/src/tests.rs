// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The add-on against the in-memory Sovrel in `fake.rs`, through its API and job, as the page
//! and Sovrel would drive it.

use crate::api;
use crate::earn;
use crate::env::Caller;
use crate::fake::Fake;
use crate::model::*;
use crate::store;
use serde_json::{Value, json};

const H: i64 = 3600;

/// A coalition, an alliance under it, two corporations under that.
fn world() -> Fake {
    let mut f = Fake::new();
    f.page("coal", "coalition", None);
    f.page("ally", "alliance", Some("coal"));
    f.page("corp", "corporation", Some("ally"));
    f.page("corp2", "corporation", Some("ally"));
    // The corp's in-game Director, three line members, a member of the other corp.
    f.account("dir", &["coal", "ally", "corp"], &[("corp", "director")]);
    f.account("a", &["coal", "ally", "corp"], &[]);
    f.account("b", &["coal", "ally", "corp"], &[]);
    f.account("off", &["coal", "ally", "corp"], &[]);
    f.account("other", &["coal", "ally", "corp2"], &[]);
    f
}

fn who(account: &str, perms: &[&str]) -> Caller {
    Caller {
        account: account.into(),
        name: Some(format!("Pilot {account}")),
        character_id: None,
        permissions: perms.iter().map(|p| p.to_string()).collect(),
    }
}

fn call(f: &mut Fake, c: &Caller, method: &str, path: &str, body: Value) -> (u16, Value) {
    let (path, q) = path.split_once('?').unwrap_or((path, ""));
    let a = api::handle(f, c, method, path, q, &serde_json::to_vec(&body).unwrap());
    (a.status, a.body)
}

fn ok(f: &mut Fake, c: &Caller, method: &str, path: &str, body: Value) -> Value {
    let (s, b) = call(f, c, method, path, body);
    assert_eq!(s, 200, "{method} {path}: {b}");
    b
}

fn bal(f: &Fake, account: &str) -> Balance {
    store::read(f, &bal_key("corp", account))
        .unwrap()
        .unwrap_or_default()
}

/// The balance always equals the sum of the pilot's ledger.
fn ledger_sum(f: &Fake, page: &str, account: &str) -> i64 {
    let b: Balance = store::read(f, &bal_key(page, account))
        .unwrap()
        .unwrap_or_default();
    (0..b.seq)
        .map(|s| {
            store::read::<Entry, _>(f, &ledger_key(page, account, s))
                .unwrap()
                .unwrap()
                .amount
        })
        .sum::<i64>()
}

fn start(f: &mut Fake) {
    ok(f, &who("dir", &[]), "PUT", "/p/corp", json!({}));
}

#[test]
fn a_fleet_pays_one_coin_per_account_once() {
    let mut f = world();
    start(&mut f);
    // Two characters of "a", one of "b", one of "other" (not in the corporation), and one of
    // an account Sovrel no longer counts as a member.
    f.fleet(
        "f1",
        "corp",
        "roam",
        30 * H,
        &["a", "a", "b", "other", "gone"],
    );
    earn::run(&mut f).unwrap();
    assert_eq!(bal(&f, "a").coins, 1);
    assert_eq!(bal(&f, "b").coins, 1);
    assert_eq!(
        store::read::<Balance, _>(&f, &bal_key("corp", "other")).unwrap(),
        None
    );
    earn::run(&mut f).unwrap();
    assert_eq!(bal(&f, "a").coins, 1, "a second run pays nothing twice");
    assert_eq!(ledger_sum(&f, "corp", "a"), 1);
}

#[test]
fn the_hold_alliance_fleets_and_backfill() {
    let mut f = world();
    start(&mut f);
    f.fleet("held", "corp", "roam", 2 * H, &["a"]);
    f.fleet("ally", "ally", "cta", 30 * H, &["a"]);
    f.fleet("old", "corp", "roam", 80 * DAY, &["a"]);
    f.fleet("too-old", "corp", "roam", 100 * DAY, &["a"]);
    earn::run(&mut f).unwrap();
    // Only the 80-day-old fleet: the first is in its 24 hour hold, the alliance's fleet isn't
    // the corporation's, and the last is before the 90-day backfill.
    assert_eq!(bal(&f, "a").coins, 1);
    f.now += 23 * H;
    earn::run(&mut f).unwrap();
    assert_eq!(bal(&f, "a").coins, 2, "paid once the hold is over");
    // After the first pass a fleet older than 30 days is final: a pilot registered late on it
    // isn't paid.
    f.paps.get_mut("old").unwrap().push(crate::env::Pap {
        character_id: 7,
        account: Some("b".into()),
    });
    earn::run(&mut f).unwrap();
    assert_eq!(bal(&f, "b").coins, 0);
}

#[test]
fn managers_set_the_coins_per_fleet_type_from_now_on() {
    let mut f = world();
    start(&mut f);
    f.fleet("before", "corp", "cta", 30 * H, &["a"]);
    ok(
        &mut f,
        &who("dir", &[]),
        "PUT",
        "/p/corp",
        json!({ "rates": { "cta": 5, "mining": 0 } }),
    );
    f.now += 2 * H;
    f.fleet("after", "corp", "cta", 0, &["a"]);
    f.fleet("mine", "corp", "mining", 0, &["a"]);
    f.now += 25 * H;
    earn::run(&mut f).unwrap();
    // 1 for the fleet that ended before the change, 5 for the one after, 0 for mining.
    assert_eq!(bal(&f, "a").coins, 6);
    let (s, _) = call(
        &mut f,
        &who("dir", &[]),
        "PUT",
        "/p/corp",
        json!({ "rates": { "cta": 101 } }),
    );
    assert_eq!(s, 400);
}

#[test]
fn removed_paps_are_taken_back_within_30_days() {
    let mut f = world();
    start(&mut f);
    f.fleet("f1", "corp", "roam", 30 * H, &["a", "b"]);
    earn::run(&mut f).unwrap();
    f.paps
        .get_mut("f1")
        .unwrap()
        .retain(|p| p.account.as_deref() != Some("b"));
    earn::run(&mut f).unwrap();
    earn::run(&mut f).unwrap();
    assert_eq!(bal(&f, "b").coins, 0);
    assert_eq!(bal(&f, "b").seq, 2, "one earn, one reverse");
    assert_eq!(bal(&f, "a").coins, 1);
    // A fleet that falls below a minimum number of pilots set later is taken back, like
    // removed PAPs, while it's under 30 days old.
    ok(
        &mut f,
        &who("dir", &[]),
        "PUT",
        "/p/corp",
        json!({ "min_pilots": 3 }),
    );
    earn::run(&mut f).unwrap();
    assert_eq!(bal(&f, "a").coins, 0);
}

#[test]
fn deleted_or_vanished_fleets_keep_their_coins() {
    let mut f = world();
    start(&mut f);
    f.fleet("gone", "corp", "roam", 30 * H, &["a"]);
    f.fleet("moved", "corp", "cta", 30 * H, &["b"]);
    earn::run(&mut f).unwrap();
    assert_eq!(bal(&f, "a").coins, 1);
    assert_eq!(bal(&f, "b").coins, 1);
    // One fleet is deleted with its PAPs; the other is moved to a page outside the program.
    f.fleets.retain(|x| x.id != "gone");
    f.paps.remove("gone");
    f.fleets.iter_mut().find(|x| x.id == "moved").unwrap().page = "corp2".into();
    earn::run(&mut f).unwrap();
    earn::run(&mut f).unwrap();
    // No clawback: both keep the coin, and nothing was written to their ledgers.
    assert_eq!(bal(&f, "a").coins, 1);
    assert_eq!(bal(&f, "a").seq, 1);
    assert_eq!(bal(&f, "b").coins, 1);
    assert_eq!(bal(&f, "b").seq, 1);
}

#[test]
fn a_long_pass_carries_on_next_run() {
    let mut f = world();
    start(&mut f);
    for i in 0..30 {
        f.fleet(&format!("f{i:02}"), "corp", "roam", 30 * H + i * 60, &["a"]);
    }
    f.page_size = 5;
    f.tick = 15.0;
    earn::run(&mut f).unwrap();
    let after_one = bal(&f, "a").coins;
    assert!(
        after_one > 0 && after_one < 30,
        "stopped part way: {after_one}"
    );
    // Each run starts its own clock.
    f.tick = 0.0;
    f.clock.set(0.0);
    earn::run(&mut f).unwrap();
    assert_eq!(bal(&f, "a").coins, 30);
}

fn stocked(f: &mut Fake) -> String {
    let item = ok(
        f,
        &who("dir", &[]),
        "POST",
        "/p/corp/items",
        json!({ "name": "Caracal", "type_id": 621, "category": "Ships", "price": 3, "stock": 1, "limit": 1 }),
    );
    item["item"]["id"].as_str().unwrap().to_string()
}

fn grant(f: &mut Fake, to: &str, amount: i64) {
    ok(
        f,
        &who("dir", &[]),
        "POST",
        "/p/corp/grants",
        json!({ "account": to, "amount": amount, "reason": "Test" }),
    );
}

#[test]
fn orders_take_coins_and_stock_and_give_them_back() {
    let mut f = world();
    start(&mut f);
    let item = stocked(&mut f);
    let a = who("a", &[]);
    let (s, b) = call(
        &mut f,
        &a,
        "POST",
        "/p/corp/orders",
        json!({ "item": item }),
    );
    assert_eq!(s, 400, "no coins yet: {b}");
    grant(&mut f, "a", 10);
    let order = ok(
        &mut f,
        &a,
        "POST",
        "/p/corp/orders",
        json!({ "item": item }),
    );
    let code = order["order"]["code"].as_str().unwrap().to_string();
    assert!(code.starts_with("R3V-") && code.len() == 12, "{code}");
    assert_eq!((bal(&f, "a").coins, bal(&f, "a").held), (7, 3));
    // Out of stock for b, and a has reached the limit anyway.
    grant(&mut f, "b", 10);
    let (s, b) = call(
        &mut f,
        &who("b", &[]),
        "POST",
        "/p/corp/orders",
        json!({ "item": item }),
    );
    assert_eq!(s, 400);
    assert_eq!(b["error"], "Out of stock");
    // The pilot cancels: coins and the unit come back.
    ok(
        &mut f,
        &a,
        "POST",
        &format!("/p/corp/orders/{code}/cancel"),
        json!({}),
    );
    assert_eq!((bal(&f, "a").coins, bal(&f, "a").held), (10, 0));
    assert_eq!(ledger_sum(&f, "corp", "a"), 10);
    ok(
        &mut f,
        &who("b", &[]),
        "POST",
        "/p/corp/orders",
        json!({ "item": item }),
    );
}

#[test]
fn officers_fulfil_orders_but_never_their_own() {
    let mut f = world();
    start(&mut f);
    let item = stocked(&mut f);
    grant(&mut f, "off", 10);
    let off = who("off", &["fulfil"]);
    let mine = ok(
        &mut f,
        &off,
        "POST",
        "/p/corp/orders",
        json!({ "item": item }),
    );
    let code = mine["order"]["code"].as_str().unwrap().to_string();
    let (s, _) = call(
        &mut f,
        &off,
        "POST",
        &format!("/p/corp/orders/{code}/claim"),
        json!({}),
    );
    assert_eq!(s, 400, "not your own order");
    // A line member can't see the queue; the Director can, and delivers it.
    let (s, _) = call(&mut f, &who("a", &[]), "GET", "/p/corp/queue", json!(null));
    assert_eq!(s, 403);
    let dir = who("dir", &[]);
    assert_eq!(
        ok(&mut f, &dir, "GET", "/p/corp/queue", json!(null))["orders"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let (s, _) = call(
        &mut f,
        &dir,
        "POST",
        &format!("/p/corp/orders/{code}/deliver"),
        json!({}),
    );
    assert_eq!(s, 400, "claim first");
    ok(
        &mut f,
        &dir,
        "POST",
        &format!("/p/corp/orders/{code}/claim"),
        json!({}),
    );
    let (s, _) = call(
        &mut f,
        &off,
        "POST",
        &format!("/p/corp/orders/{code}/cancel"),
        json!({}),
    );
    assert_eq!(s, 400, "claimed orders can't be cancelled");
    ok(
        &mut f,
        &dir,
        "POST",
        &format!("/p/corp/orders/{code}/deliver"),
        json!({}),
    );
    assert_eq!((bal(&f, "off").coins, bal(&f, "off").held), (7, 0));
    assert!(
        ok(&mut f, &dir, "GET", "/p/corp/queue", json!(null))["orders"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        f.audits
            .iter()
            .any(|(a, t)| a == "order_deliver" && *t == code)
    );
}

#[test]
fn transfers_wait_for_an_approver() {
    let mut f = world();
    start(&mut f);
    grant(&mut f, "a", 150);
    let a = who("a", &[]);
    let (s, _) = call(
        &mut f,
        &a,
        "POST",
        "/p/corp/transfers",
        json!({ "to": "b", "amount": 101 }),
    );
    assert_eq!(s, 400, "over the default cap of 100");
    let (s, _) = call(
        &mut f,
        &a,
        "POST",
        "/p/corp/transfers",
        json!({ "to": "other", "amount": 5 }),
    );
    assert_eq!(s, 400, "not a member of this program");
    let t = ok(
        &mut f,
        &a,
        "POST",
        "/p/corp/transfers",
        json!({ "to": "b", "amount": 40, "note": "Welcome gift" }),
    );
    let id = t["transfer"]["id"].as_str().unwrap().to_string();
    assert_eq!((bal(&f, "a").coins, bal(&f, "a").held), (110, 40));
    // The receiver can't approve it, nor can a member without the permission.
    let (s, _) = call(
        &mut f,
        &who("b", &["transfers"]),
        "POST",
        &format!("/p/corp/transfers/{id}/approve"),
        json!({}),
    );
    assert_eq!(s, 400);
    let (s, _) = call(
        &mut f,
        &who("off", &[]),
        "POST",
        &format!("/p/corp/transfers/{id}/approve"),
        json!({}),
    );
    assert_eq!(s, 403);
    ok(
        &mut f,
        &who("off", &["transfers"]),
        "POST",
        &format!("/p/corp/transfers/{id}/approve"),
        json!({}),
    );
    assert_eq!(bal(&f, "b").coins, 40);
    assert_eq!((bal(&f, "a").coins, bal(&f, "a").held), (110, 0));
    let (s, _) = call(
        &mut f,
        &who("dir", &[]),
        "POST",
        &format!("/p/corp/transfers/{id}/reject"),
        json!({ "reason": "x" }),
    );
    assert_eq!(s, 400, "already approved");

    // A rejected one comes back, and so does one nobody answers in 14 days.
    let t = ok(
        &mut f,
        &a,
        "POST",
        "/p/corp/transfers",
        json!({ "to": "b", "amount": 10 }),
    );
    let id = t["transfer"]["id"].as_str().unwrap().to_string();
    let (s, _) = call(
        &mut f,
        &who("dir", &[]),
        "POST",
        &format!("/p/corp/transfers/{id}/reject"),
        json!({}),
    );
    assert_eq!(s, 400, "a reason is needed");
    ok(
        &mut f,
        &who("dir", &[]),
        "POST",
        &format!("/p/corp/transfers/{id}/reject"),
        json!({ "reason": "Ask in person" }),
    );
    assert_eq!((bal(&f, "a").coins, bal(&f, "a").held), (110, 0));
    ok(
        &mut f,
        &a,
        "POST",
        "/p/corp/transfers",
        json!({ "to": "b", "amount": 10 }),
    );
    f.now += 13 * DAY;
    earn::run(&mut f).unwrap();
    assert_eq!(bal(&f, "a").held, 10);
    f.now += 2 * DAY;
    earn::run(&mut f).unwrap();
    assert_eq!((bal(&f, "a").coins, bal(&f, "a").held), (110, 0));
    assert_eq!(ledger_sum(&f, "corp", "a"), 110);
    assert_eq!(ledger_sum(&f, "corp", "b"), 40);
}

#[test]
fn programs_are_separate_and_need_their_own_leaders() {
    let mut f = world();
    // A line member can't start their corporation's program.
    let (s, _) = call(&mut f, &who("a", &[]), "PUT", "/p/corp", json!({}));
    assert_eq!(s, 403);
    let (s, _) = call(&mut f, &who("dir", &[]), "PUT", "/p/ally", json!({}));
    assert_eq!(
        s, 403,
        "a corporation's Director doesn't run the alliance's program"
    );
    start(&mut f);
    // Someone in the other corporation doesn't even see this program.
    let (s, _) = call(
        &mut f,
        &who("other", &["manage"]),
        "GET",
        "/p/corp/store",
        json!(null),
    );
    assert_eq!(s, 404);
    let me = ok(&mut f, &who("a", &[]), "GET", "/me", json!(null));
    assert_eq!(me["programs"][0]["page"], "corp");
    assert!(me["can_start"].as_array().unwrap().is_empty());
    let me = ok(&mut f, &who("dir", &[]), "GET", "/me", json!(null));
    assert!(me["programs"][0]["rights"]["manage"].as_bool().unwrap());
    // Nobody grants themselves coins.
    let (s, _) = call(
        &mut f,
        &who("dir", &[]),
        "POST",
        "/p/corp/grants",
        json!({ "account": "dir", "amount": 5, "reason": "x" }),
    );
    assert_eq!(s, 403);
}

#[test]
fn leaving_freezes_the_balance() {
    let mut f = world();
    start(&mut f);
    let item = stocked(&mut f);
    grant(&mut f, "a", 10);
    // "a" leaves the corporation.
    f.roles.get_mut("a").unwrap().member_of = vec!["coal".into(), "ally".into(), "corp2".into()];
    let a = who("a", &[]);
    let store = ok(&mut f, &a, "GET", "/p/corp/store", json!(null));
    assert_eq!(store["frozen"], true);
    assert_eq!(store["balance"], 10);
    let (s, _) = call(
        &mut f,
        &a,
        "POST",
        "/p/corp/orders",
        json!({ "item": item }),
    );
    assert_eq!(s, 403);
    let (s, _) = call(
        &mut f,
        &a,
        "POST",
        "/p/corp/transfers",
        json!({ "to": "b", "amount": 1 }),
    );
    assert_eq!(s, 403);
    // No new coins while away; back in, it's all still there.
    f.fleet("f1", "corp", "roam", 30 * H, &["a"]);
    earn::run(&mut f).unwrap();
    assert_eq!(bal(&f, "a").coins, 10);
    f.roles.get_mut("a").unwrap().member_of = vec!["coal".into(), "ally".into(), "corp".into()];
    ok(
        &mut f,
        &a,
        "POST",
        "/p/corp/orders",
        json!({ "item": item }),
    );
}

#[test]
fn the_coalition_program_belongs_to_its_leadership_group() {
    let mut f = world();
    f.account("lead", &["coal", "ally", "corp2"], &[("coal", "group")]);
    ok(&mut f, &who("lead", &[]), "PUT", "/p/coal", json!({}));
    // Its fleets and every page's under it count; it pays every member.
    f.fleet("c1", "corp2", "cta", 30 * H, &["other", "a"]);
    earn::run(&mut f).unwrap();
    let coins = |f: &Fake, acc: &str| {
        store::read::<Balance, _>(f, &bal_key("coal", acc))
            .unwrap()
            .unwrap_or_default()
            .coins
    };
    assert_eq!((coins(&f, "other"), coins(&f, "a")), (1, 1));
    // The corporation's program, if it had one, holds separate coins.
    assert_eq!(bal(&f, "a").coins, 0);
}

#[test]
fn the_wallet_lists_newest_first() {
    let mut f = world();
    start(&mut f);
    for i in 1..=3 {
        grant(&mut f, "a", i);
    }
    let w = ok(&mut f, &who("a", &[]), "GET", "/p/corp/wallet", json!(null));
    assert_eq!(w["balance"], 6);
    let amounts: Vec<i64> = w["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["amount"].as_i64().unwrap())
        .collect();
    assert_eq!(amounts, [3, 2, 1]);
}
