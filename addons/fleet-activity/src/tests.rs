// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The add-on against an in-memory Sovrel.

use crate::dates::{DAY, day_of};
use crate::env::{Caller, Env, Fleet, Member, Page, Roles};
use crate::{api, digest, tally};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};

/// 2026-12-21 (a Monday), 13:00 UTC.
const NOW: i64 = 1_797_811_200 + 13 * 3600;

#[derive(Default)]
struct Fake {
    now: i64,
    /// Seconds each look at the clock adds.
    tick: f64,
    clock: Cell<f64>,
    kv: BTreeMap<String, Vec<u8>>,
    pages: Vec<Page>,
    roles: HashMap<String, Roles>,
    fleets: Vec<Fleet>,
    paps: HashMap<String, Vec<Option<String>>>,
    members: Vec<Member>,
    posts: Vec<String>,
    discord_down: bool,
    audits: Vec<String>,
    pap_reads: Cell<usize>,
    logs: RefCell<Vec<String>>,
}

impl Env for Fake {
    fn now(&self) -> i64 {
        self.now
    }
    fn elapsed(&self) -> f64 {
        self.clock.set(self.clock.get() + self.tick);
        self.clock.get()
    }
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.kv.get(key).cloned())
    }
    fn set(&mut self, key: &str, value: Vec<u8>) -> Result<(), String> {
        self.kv.insert(key.into(), value);
        Ok(())
    }
    fn delete(&mut self, key: &str) -> Result<(), String> {
        self.kv.remove(key);
        Ok(())
    }
    fn list(&self, prefix: &str) -> Result<Vec<String>, String> {
        Ok(self
            .kv
            .keys()
            .filter(|k| k.starts_with(prefix))
            .cloned()
            .collect())
    }
    fn pages(&self) -> Result<Vec<Page>, String> {
        Ok(self.pages.clone())
    }
    fn roles(&self, account: &str) -> Result<Roles, String> {
        self.roles
            .get(account)
            .cloned()
            .ok_or_else(|| "No such member".into())
    }
    fn fleets(&self, since: i64) -> Result<Vec<Fleet>, String> {
        Ok(self
            .fleets
            .iter()
            .filter(|f| f.started_at >= since)
            .cloned()
            .collect())
    }
    fn paps(&self, fleet: &str) -> Result<Vec<Option<String>>, String> {
        self.pap_reads.set(self.pap_reads.get() + 1);
        self.paps
            .get(fleet)
            .cloned()
            .ok_or_else(|| "No such fleet".into())
    }
    fn members(&self) -> Result<Vec<Member>, String> {
        Ok(self.members.clone())
    }
    fn post(&mut self, text: &str) -> Result<(), String> {
        if self.discord_down {
            return Err("No Discord channel is set for this add-on".into());
        }
        self.posts.push(text.into());
        Ok(())
    }
    fn audit(&mut self, action: &str, _: &str, _: Value) {
        self.audits.push(action.into());
    }
    fn log(&self, line: &str) {
        self.logs.borrow_mut().push(line.into());
    }
}

impl Fake {
    /// A coalition `top` with alliance `ally` (corporations `one` and `two`) and, beside it,
    /// corporation `far`. ann and bob fly in `one`, cat in `two`, dan in `far`; `boss` leads
    /// `one`.
    fn new() -> Self {
        let page = |id: &str, kind: &str, eve: Option<i64>, parent: Option<&str>| Page {
            id: id.into(),
            kind: kind.into(),
            name: format!("Page {id}"),
            eve_id: eve,
            parent: parent.map(Into::into),
        };
        let mut f = Fake {
            now: NOW,
            pages: vec![
                page("top", "coalition", None, None),
                page("ally", "alliance", Some(90), Some("top")),
                page("one", "corporation", Some(1), Some("ally")),
                page("two", "corporation", Some(2), Some("ally")),
                page("far", "corporation", Some(3), Some("top")),
            ],
            ..Default::default()
        };
        for (who, corp, up) in [
            ("ann", 1, vec!["top", "ally", "one"]),
            ("bob", 1, vec!["top", "ally", "one"]),
            ("boss", 1, vec!["top", "ally", "one"]),
            ("cat", 2, vec!["top", "ally", "two"]),
            ("dan", 3, vec!["top", "far"]),
        ] {
            f.members.push(Member {
                account: who.into(),
                name: format!("Pilot {who}"),
                character_id: 1000 + f.members.len() as i64,
                corporation: Some((corp, Some(format!("Corp {corp}")))),
                alliance: (corp != 3).then_some(90),
            });
            f.roles.insert(
                who.into(),
                Roles {
                    member_of: up.into_iter().map(Into::into).collect(),
                    leads: if who == "boss" {
                        vec!["one".into()]
                    } else {
                        vec![]
                    },
                },
            );
        }
        f
    }

    fn fleet(&mut self, id: &str, page: &str, days_ago: i64, who: &[&str]) {
        self.fleets.push(Fleet {
            id: id.into(),
            page: page.into(),
            kind: "roam".into(),
            started_at: self.now - days_ago * DAY,
        });
        self.paps
            .insert(id.into(), who.iter().map(|a| Some(a.to_string())).collect());
    }

    fn call(
        &mut self,
        who: &str,
        manage: bool,
        method: &str,
        path: &str,
        body: Value,
    ) -> (u16, Value) {
        let caller = Caller {
            account: who.into(),
            permissions: if manage {
                vec!["manage".into()]
            } else {
                vec![]
            },
        };
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let a = api::handle(
            self,
            &caller,
            method,
            path,
            query,
            body.to_string().as_bytes(),
        );
        (a.status, a.body)
    }

    fn board(&mut self, who: &str, page: &str, period: &str) -> (u16, Value) {
        self.call(
            who,
            false,
            "GET",
            &format!("/board?page={page}&period={period}"),
            Value::Null,
        )
    }
}

#[test]
fn a_board_counts_its_page_and_the_pages_under_it() {
    let mut f = Fake::new();
    f.fleet("a", "ally", 1, &["ann", "ann", "bob", "cat"]);
    f.fleet("b", "one", 2, &["ann", "dan"]);
    f.fleet("c", "top", 3, &["dan"]);
    tally::run(&mut f).unwrap();

    let (status, b) = f.board("boss", "one", "30");
    assert_eq!(status, 200);
    // Only fleet b was posted for `one`; dan flew in it but isn't one of its members.
    assert_eq!(b["fleets"], 1);
    assert_eq!(b["pilots"].as_array().unwrap().len(), 1);
    assert_eq!(b["pilots"][0]["name"], "Pilot ann");
    assert!(b["pilots"][0].get("account").is_none());

    f.roles.get_mut("boss").unwrap().leads.push("ally".into());
    let (_, b) = f.board("boss", "ally", "30");
    assert_eq!(b["fleets"], 2);
    let row = |n: usize| {
        let p = &b["pilots"][n];
        (p["name"].clone(), p["fleets"].clone(), p["place"].clone())
    };
    // Two characters in one fleet count once; equal counts share a place.
    assert_eq!(row(0), (json!("Pilot ann"), json!(2), json!(1)));
    assert_eq!(row(1), (json!("Pilot bob"), json!(1), json!(2)));
    assert_eq!(row(2), (json!("Pilot cat"), json!(1), json!(2)));
    assert_eq!(b["corporations"][0]["id"], 1);
    assert_eq!(b["corporations"][0]["seats"], 3);
    assert_eq!(b["corporations"][0]["active"], 2);
    assert_eq!(b["corporations"][0]["members"], 3);
}

#[test]
fn members_see_their_own_place_and_names_only_when_allowed() {
    let mut f = Fake::new();
    f.fleet("a", "one", 1, &["ann", "bob"]);
    f.fleet("b", "one", 1, &["ann"]);
    tally::run(&mut f).unwrap();

    let (_, b) = f.board("bob", "one", "30");
    assert_eq!(b["me"], json!({ "fleets": 1, "place": 2 }));
    assert_eq!(b["names"], false);
    assert!(b["pilots"].is_null());
    assert!(!b.to_string().contains("Pilot ann"));

    // A page they don't belong to looks the same as one that isn't there.
    assert_eq!(f.board("bob", "far", "30"), f.board("bob", "nope", "30"));
    assert_eq!(f.board("bob", "far", "30").0, 404);

    let all = json!({ "names_for_members": true });
    assert_eq!(f.call("bob", false, "PUT", "/settings", all.clone()).0, 403);
    assert_eq!(f.call("bob", false, "GET", "/settings", Value::Null).0, 403);
    assert_eq!(f.call("bob", false, "POST", "/digest", Value::Null).0, 403);
    assert_eq!(f.call("bob", true, "PUT", "/settings", all).0, 200);
    assert_eq!(f.audits, ["settings.changed"]);
    let (_, b) = f.board("bob", "one", "30");
    assert_eq!(b["pilots"][0]["name"], "Pilot ann");
}

#[test]
fn months_and_rolling_periods() {
    let mut f = Fake::new();
    f.fleet("dec", "one", 20, &["ann"]); // 1 December
    f.fleet("nov", "one", 21, &["ann"]); // 30 November
    f.fleet("nov1", "one", 50, &["ann"]); // 1 November
    f.fleet("oct", "one", 51, &["ann"]); // 31 October
    tally::run(&mut f).unwrap();
    let mut n = |period: &str| f.board("boss", "one", period).1["fleets"].clone();
    assert_eq!(n("month"), 1);
    assert_eq!(n("last-month"), 2);
    assert_eq!(n("30"), 2);
    assert_eq!(n("90"), 4);
    assert_eq!(f.board("boss", "one", "year").0, 400);
}

#[test]
fn the_tally_follows_corrections_and_forgets_old_days() {
    let mut f = Fake::new();
    f.fleet("a", "one", 5, &["ann", "bob"]);
    f.fleet("old", "one", 60, &["ann"]);
    tally::run(&mut f).unwrap();
    let first = f.pap_reads.get();
    // Only the last month is read again.
    tally::run(&mut f).unwrap();
    assert_eq!(f.pap_reads.get() - first, 1);

    f.paps.insert("a".into(), vec![Some("ann".into()), None]);
    tally::run(&mut f).unwrap();
    assert_eq!(f.board("boss", "one", "30").1["active"], 1);

    f.fleets.retain(|x| x.id != "a");
    tally::run(&mut f).unwrap();
    assert_eq!(f.board("boss", "one", "30").1["fleets"], 0);
    assert_eq!(f.board("boss", "one", "90").1["fleets"], 1);

    f.now += 60 * DAY;
    tally::run(&mut f).unwrap();
    assert!(f.list("day/").unwrap().is_empty());
}

#[test]
fn a_long_first_run_goes_on_later() {
    let mut f = Fake::new();
    for d in 0..10 {
        f.fleet(&format!("f{d}"), "one", d, &["ann"]);
    }
    f.tick = 10.0;
    tally::run(&mut f).unwrap();
    assert_eq!(f.list("day/").unwrap().len(), 4);
    assert!(!f.kv.contains_key("tally/at"));
    f.clock.set(0.0);
    f.tick = 0.0;
    tally::run(&mut f).unwrap();
    assert_eq!(f.list("day/").unwrap().len(), 10);
}

#[test]
fn the_summary_goes_out_once_on_its_day() {
    let mut f = Fake::new();
    f.fleet("a", "ally", 1, &["ann", "cat"]);
    f.fleet("today", "ally", 0, &["bob"]); // not one of the last 7 full days
    f.fleet("b", "one", 7, &["ann"]);
    f.fleet("c", "one", 8, &["ann"]);
    tally::run(&mut f).unwrap();
    digest::run(&mut f).unwrap();
    assert!(f.posts.is_empty(), "off by default");

    let on = |weekday: i64, names: bool| json!({ "digest": true, "weekday": weekday, "hour": 13, "digest_names": names });
    f.call("boss", true, "PUT", "/settings", on(1, false));
    digest::run(&mut f).unwrap();
    assert!(f.posts.is_empty(), "Tuesday's summary on a Monday");

    f.call("boss", true, "PUT", "/settings", on(0, false));
    f.discord_down = true;
    digest::run(&mut f).unwrap();
    let (_, s) = f.call("boss", true, "GET", "/settings", Value::Null);
    assert!(s["digest_error"].as_str().unwrap().contains("channel"));

    f.discord_down = false;
    digest::run(&mut f).unwrap();
    digest::run(&mut f).unwrap();
    assert_eq!(f.posts.len(), 1);
    assert!(
        f.posts[0].contains("2 fleets, 2 pilots flew"),
        "{}",
        f.posts[0]
    );
    assert!(f.posts[0].contains("Corp 1: 1 of 3 members flew"));
    assert!(!f.posts[0].contains("Pilot"), "names need the setting");
    let (_, s) = f.call("boss", true, "GET", "/settings", Value::Null);
    assert!(s["digest_error"].is_null());

    f.call("boss", true, "PUT", "/settings", on(0, true));
    f.members[0].name = "Ann *the* Bold".into();
    assert_eq!(f.call("boss", true, "POST", "/digest", Value::Null).0, 200);
    assert!(
        f.posts[1].contains("1\\. Ann \\*the\\* Bold: 2 fleets"),
        "{}",
        f.posts[1]
    );
}

#[test]
fn a_new_install_without_pages_says_what_to_do() {
    let mut f = Fake::new();
    f.pages.clear();
    f.roles.insert("root".into(), Roles::default());
    // An admin on no page still gets to the settings.
    let (code, p) = f.call("root", true, "GET", "/pages", Value::Null);
    assert_eq!((code, &p["manage"]), (200, &json!(true)));
    assert_eq!(p["pages"], json!([]));
    let (code, e) = f.call("root", true, "POST", "/digest", Value::Null);
    assert_eq!(code, 502);
    assert!(
        e["error"]
            .as_str()
            .unwrap()
            .contains("Admin → Organisation"),
        "{e}"
    );
}

#[test]
fn settings_are_checked() {
    let mut f = Fake::new();
    for bad in [
        json!({ "weekday": 7 }),
        json!({ "hour": 24 }),
        json!({ "page": "gone" }),
        json!({ "surprise": true }),
    ] {
        assert_eq!(
            f.call("boss", true, "PUT", "/settings", bad.clone()).0,
            400,
            "{bad}"
        );
    }
    assert_eq!(day_of(NOW) * DAY + 13 * 3600, NOW);
}
