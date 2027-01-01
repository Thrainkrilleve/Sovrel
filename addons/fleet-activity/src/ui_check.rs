// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Checks the page's translations (ui/lang/*.js) against the texts the page and the API use:
//! every language has every text, with the same `{name}` parts.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const APP: &str = include_str!("../ui/app.js");
const HTML: &str = include_str!("../ui/board.html");
const LANGS: &[(&str, &str)] = &[
    ("de", include_str!("../ui/lang/de.js")),
    ("ru", include_str!("../ui/lang/ru.js")),
    ("zh-Hans", include_str!("../ui/lang/zh-Hans.js")),
];
const API: &[&str] = &[
    include_str!("api.rs"),
    include_str!("digest.rs"),
    include_str!("settings.rs"),
];

/// The text of every double-quoted string that follows `opener`.
fn after(src: &str, opener: &str) -> Vec<String> {
    src.match_indices(opener)
        .filter(|(at, _)| {
            let prev = src[..*at].chars().next_back();
            !prev.is_some_and(|c| c.is_alphanumeric() || c == '_')
        })
        .filter_map(|(at, _)| {
            let rest = src[at + opener.len()..].trim_start();
            let rest = rest.trim_start_matches(|c: char| c.is_ascii_digit() || c == ',');
            serde_json::Deserializer::from_str(rest.trim_start())
                .into_iter::<String>()
                .next()?
                .ok()
        })
        .collect()
}

fn parts(text: &str) -> BTreeSet<&str> {
    text.split('{')
        .skip(1)
        .filter_map(|p| p.split_once('}').map(|(n, _)| n))
        .collect()
}

#[test]
fn every_language_has_every_text() {
    let mut keys: BTreeSet<String> = after(APP, "tr(").into_iter().collect();
    for rest in HTML.split("data-tr").skip(1) {
        let text = &rest[rest.find('>').unwrap() + 1..rest.find('<').unwrap()];
        keys.insert(text.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    for src in API {
        keys.extend(after(src, "fail("));
        keys.extend(after(src, "Err("));
        keys.extend(after(src, "ok_or("));
    }
    assert!(keys.len() > 40, "found only {} texts", keys.len());
    for (code, src) in LANGS {
        let json = &src[src.find("] = ").unwrap() + 4..src.rfind(';').unwrap()];
        let cat: BTreeMap<String, Value> = serde_json::from_str(json).expect("plain JSON");
        let gaps: Vec<_> = keys.iter().filter(|k| !cat.contains_key(*k)).collect();
        assert!(gaps.is_empty(), "{code} is missing {gaps:?}");
        let extra: Vec<_> = cat.keys().filter(|k| !keys.contains(*k)).collect();
        assert!(extra.is_empty(), "{code} has texts nothing uses: {extra:?}");
        for (key, value) in &cat {
            let forms: Vec<&str> = match value {
                Value::Object(m) => m.values().filter_map(Value::as_str).collect(),
                v => vec![v.as_str().expect("text")],
            };
            for form in forms {
                assert_eq!(parts(form), parts(key), "{code}: {key:?}");
            }
        }
        assert!(HTML.contains(&format!("src=\"lang/{code}.js\"")));
    }
}
