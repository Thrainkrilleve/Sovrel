// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The add-on against an in-memory Sovrel.

use crate::api;
use crate::env::{Caller, Env, Op, Page, Structure};
use crate::watch;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

const HOUR: i64 = 3600;

#[derive(Default)]
struct Fake {
    now: i64,
    kv: BTreeMap<String, Vec<u8>>,
    leads: HashMap<String, Vec<String>>,
    structures: Vec<Structure>,
    posts: Vec<String>,
    discord_down: bool,
    audits: Vec<String>,
    logs: RefCell<Vec<String>>,
}

impl Env for Fake {
    fn now(&self) -> i64 {
        self.now
    }
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.kv.get(key).cloned())
    }
    fn list(&self, prefix: &str) -> Result<Vec<String>, String> {
        Ok(self
            .kv
            .keys()
            .filter(|k| k.starts_with(prefix))
            .cloned()
            .collect())
    }
    fn batch(&mut self, ops: Vec<Op>) -> Result<(), String> {
        for o in ops {
            match o {
                Op::Set(k, v) => self.kv.insert(k, v),
                Op::Delete(k) => self.kv.remove(&k),
            };
        }
        Ok(())
    }
    fn corporations(&self) -> Result<Vec<Page>, String> {
        Ok(["one", "two"]
            .map(|id| Page {
                id: id.into(),
                name: format!("Corp {id}"),
            })
            .to_vec())
    }
    fn leads(&self, account: &str) -> Result<Vec<String>, String> {
        Ok(self.leads.get(account).cloned().unwrap_or_default())
    }
    fn structures(&self) -> Result<Vec<Structure>, String> {
        Ok(self.structures.clone())
    }
    fn post(&mut self, text: &str) -> Result<(), String> {
        if self.discord_down {
            return Err("Discord didn't take the post".into());
        }
        assert!(text.chars().count() <= 2000);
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
    fn new() -> Self {
        let mut f = Fake {
            now: 1_797_811_200,
            ..Default::default()
        };
        f.leads.insert("ceo".into(), vec!["one".into()]);
        f
    }

    fn add(&mut self, id: i64, page: &str, fuel_hours: Option<i64>) {
        self.structures.push(Structure {
            id,
            page: page.into(),
            name: Some(format!("Jita - Base_{id}")),
            type_name: Some("Fortizar".into()),
            system: Some("Jita".into()),
            state: "shield_vulnerable".into(),
            fuel_expires: fuel_hours.map(|h| self.now + h * HOUR),
            state_ends: None,
            unanchors_at: None,
            read_at: self.now,
        });
    }

    fn call(
        &mut self,
        who: &str,
        perms: &[&str],
        method: &str,
        path: &str,
        body: Value,
    ) -> (u16, Value) {
        let caller = Caller {
            account: who.into(),
            permissions: perms.iter().map(|p| p.to_string()).collect(),
        };
        let a = api::handle(self, &caller, method, path, body.to_string().as_bytes());
        (a.status, a.body)
    }

    fn set(&mut self, settings: Value) {
        let (status, body) = self.call("x", &["manage"], "PUT", "/settings", settings);
        assert_eq!(status, 200, "{body}");
    }

    /// Runs the job and takes what it posted.
    fn run(&mut self) -> Vec<String> {
        watch::run(self).unwrap();
        std::mem::take(&mut self.posts)
    }
}

#[test]
fn leaders_see_their_own_structures_and_view_opens_all() {
    let mut f = Fake::new();
    f.add(1, "one", Some(100));
    f.add(2, "two", None);
    let ids = |b: &Value| -> Vec<i64> {
        b["structures"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_i64().unwrap())
            .collect()
    };
    let (_, b) = f.call("ceo", &[], "GET", "/structures", Value::Null);
    assert_eq!(ids(&b), [1]);
    assert_eq!(b["structures"][0]["corporation"], "Corp one");
    let (_, b) = f.call("line", &[], "GET", "/structures", Value::Null);
    assert_eq!((ids(&b), b["allowed"].clone()), (vec![], json!(false)));
    // Changing the alerts doesn't show anyone's structures.
    let (_, b) = f.call("line", &["manage"], "GET", "/structures", Value::Null);
    assert!(ids(&b).is_empty());
    let (_, b) = f.call("line", &["view"], "GET", "/structures", Value::Null);
    assert_eq!(ids(&b), [1, 2]);
    for (method, path) in [
        ("GET", "/settings"),
        ("PUT", "/settings"),
        ("POST", "/test"),
    ] {
        assert_eq!(f.call("ceo", &["view"], method, path, json!({})).0, 403);
    }
}

#[test]
fn each_fuel_step_is_alerted_once() {
    let mut f = Fake::new();
    f.add(1, "one", Some(200));
    assert!(f.run().is_empty(), "off by default");
    f.set(json!({ "alerts": true }));
    assert!(f.run().is_empty(), "200 hours is over every step");

    f.now += 40 * HOUR; // 160 left
    let posts = f.run();
    assert_eq!(posts.len(), 1);
    assert!(
        posts[0].contains("**Jita - Base\\_1** (Fortizar, Corp one) fuel runs out <t:"),
        "{}",
        posts[0]
    );
    assert!(f.run().is_empty());
    f.now += 100 * HOUR; // 60 left
    assert_eq!(f.run().len(), 1);
    f.now += 50 * HOUR; // 10 left: straight to the last step
    assert_eq!(f.run().len(), 1);
    assert!(f.run().is_empty());

    // Refuelled, then low again.
    f.structures[0].fuel_expires = Some(f.now + 300 * HOUR);
    assert!(f.run().is_empty());
    f.now += 290 * HOUR;
    assert_eq!(f.run().len(), 1);

    // Dry: said once.
    f.structures[0].fuel_expires = None;
    assert!(f.run()[0].contains("**out of fuel**"));
    assert!(f.run().is_empty());
}

#[test]
fn reinforcements_and_open_structures_are_alerted_once() {
    let mut f = Fake::new();
    f.add(1, "one", None);
    f.set(json!({ "alerts": true }));
    assert!(f.run().is_empty(), "never having had fuel isn't news");
    f.structures[0].state = "armor_reinforce".into();
    f.structures[0].state_ends = Some(f.now + 24 * HOUR);
    assert!(f.run()[0].contains("**reinforced**, armor timer ends"));
    assert!(f.run().is_empty());
    f.structures[0].state = "armor_vulnerable".into();
    f.structures[0].state_ends = Some(f.now + HOUR);
    assert!(f.run()[0].contains("**open to attack**"));
    assert!(f.run().is_empty());
    f.structures[0].state = "hull_reinforce".into();
    f.structures[0].state_ends = Some(f.now + 48 * HOUR);
    assert!(f.run()[0].contains("hull timer"));

    f.set(json!({ "alerts": true, "timers": false }));
    f.structures[0].state_ends = Some(f.now + 50 * HOUR);
    assert!(f.run().is_empty());
}

#[test]
fn a_failed_post_is_tried_again_and_shown() {
    let mut f = Fake::new();
    f.add(1, "one", Some(10));
    f.set(json!({ "alerts": true }));
    f.discord_down = true;
    assert!(f.run().is_empty());
    let (_, s) = f.call("x", &["manage"], "GET", "/settings", Value::Null);
    assert!(s["error"].as_str().unwrap().contains("Discord"));
    f.discord_down = false;
    assert_eq!(f.run().len(), 1);
    assert!(f.run().is_empty());
    let (_, s) = f.call("x", &["manage"], "GET", "/settings", Value::Null);
    assert!(s["error"].is_null());
}

#[test]
fn many_alerts_are_split_and_limited() {
    let mut f = Fake::new();
    for i in 0..400 {
        f.add(i, "one", Some(10));
    }
    f.set(json!({ "alerts": true }));
    let mut lines = 0;
    let mut runs = 0;
    loop {
        let posts = f.run();
        if posts.is_empty() {
            break;
        }
        assert!(posts.len() <= 10);
        lines += posts.iter().map(|p| p.lines().count()).sum::<usize>();
        runs += 1;
    }
    assert_eq!(lines, 400);
    assert!(runs > 1);
}

#[test]
fn chosen_corporations_and_structures_that_are_gone() {
    let mut f = Fake::new();
    f.add(1, "one", Some(10));
    f.add(2, "two", Some(10));
    f.set(json!({ "alerts": true, "pages": ["two"] }));
    let posts = f.run();
    assert!(posts[0].contains("Corp two") && !posts[0].contains("Corp one"));
    f.structures.clear();
    f.run();
    assert!(f.list("seen/").unwrap().is_empty());
}

#[test]
fn settings_are_checked() {
    let mut f = Fake::new();
    f.set(json!({ "alerts": true, "hours": [24, 200, 24, 6] }));
    let (_, s) = f.call("x", &["manage"], "GET", "/settings", Value::Null);
    assert_eq!(s["settings"]["hours"], json!([200, 24, 6]));
    assert_eq!(f.audits, ["settings.changed"]);
    for bad in [
        json!({ "hours": [] }),
        json!({ "hours": [0] }),
        json!({ "hours": [721] }),
        json!({ "hours": [1, 2, 3, 4, 5, 6, 7] }),
        json!({ "pages": ["gone"] }),
        json!({ "surprise": 1 }),
    ] {
        let (status, _) = f.call("x", &["manage"], "PUT", "/settings", bad.clone());
        assert_eq!(status, 400, "{bad}");
    }
}
