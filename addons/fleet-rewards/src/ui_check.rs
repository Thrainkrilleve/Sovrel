// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Checks the page's translations (ui/lang/*.js) against the texts the page and the API use:
//! every language has every text, with the same `{name}` parts, and every error or note the
//! API writes with a number or a name in it is one of the page's `SERVER_TEMPLATES`.

use serde_json::{Map, Value};
use std::collections::BTreeSet;

const APP: &str = include_str!("../ui/app.js");
const HTML: &str = include_str!("../ui/store.html");
const LANGS: &[(&str, &str)] = &[
    ("de", include_str!("../ui/lang/de.js")),
    ("ru", include_str!("../ui/lang/ru.js")),
    ("zh-Hans", include_str!("../ui/lang/zh-Hans.js")),
    ("en", include_str!("../ui/lang/en.js")),
];
const API: &[&str] = &[
    include_str!("api.rs"),
    include_str!("shop.rs"),
    include_str!("transfers.rs"),
    include_str!("store.rs"),
];
/// Notes on ledger entries that the page translates (earn.rs, shop.rs, transfers.rs).
const NOTES: &[&str] = &[
    "PAP removed",
    "Waiting for approval",
    "Transfer not answered in 14 days",
    "Transfer cancelled",
];

fn catalogue(src: &str) -> Map<String, Value> {
    let start = src.find("] = ").expect("a catalogue") + 4;
    let end = src.rfind(';').expect("ends with ;");
    match serde_json::from_str(&src[start..end]).expect("plain JSON") {
        Value::Object(m) => m,
        _ => panic!("not an object"),
    }
}

/// The double-quoted string starting at `s[0]`, unescaped, and the bytes it took.
fn literal(s: &str) -> Option<(String, usize)> {
    let b = s.as_bytes();
    if b.first() != Some(&b'"') {
        return None;
    }
    let mut i = 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => {
                let text = serde_json::from_str(&s[..=i]).ok()?;
                return Some((text, i + 1));
            }
            _ => i += 1,
        }
    }
    None
}

/// Every string literal right after one of `openers` (skipping spaces and `format!(`).
fn after(src: &str, openers: &[&str]) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    for opener in openers {
        let mut from = 0;
        while let Some(at) = src[from..].find(opener) {
            let start = from + at;
            from = start + opener.len();
            // A whole word: not the end of a longer name.
            let prev = src[..start].chars().next_back();
            if prev.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let mut rest = src[from..].trim_start();
            // fail(400, ...): skip the status.
            if rest.starts_with(|c: char| c.is_ascii_digit()) {
                rest = rest
                    .trim_start_matches(|c: char| c.is_ascii_digit())
                    .trim_start_matches(',')
                    .trim_start();
            }
            let formatted = rest.starts_with("format!(");
            if formatted {
                rest = rest["format!(".len()..].trim_start();
            }
            if let Some((text, _)) = literal(rest) {
                out.push((text, formatted));
            }
        }
    }
    out
}

/// The literals inside a `const NAME = { ... };` or `[ ... ];` block of the page.
fn block(name: &str) -> Vec<String> {
    let start = APP.find(name).unwrap_or_else(|| panic!("{name} in app.js"));
    let end = start
        + APP[start..]
            .find("];")
            .into_iter()
            .chain(APP[start..].find("};"))
            .min()
            .unwrap();
    let mut out = Vec::new();
    let mut i = start + name.len();
    while i < end {
        if let Some((text, used)) = literal(&APP[i..end]) {
            out.push(text);
            i += used;
        } else {
            i += APP[i..].chars().next().unwrap().len_utf8();
        }
    }
    out
}

/// `{name}` and Rust's `{}`/`{name}` both become `{}`.
fn shape(text: &str) -> String {
    let mut out = String::new();
    let mut skip = false;
    for c in text.chars() {
        match (c, skip) {
            ('{', _) => {
                out.push_str("{}");
                skip = true;
            }
            ('}', true) => skip = false,
            (_, true) => {}
            _ => out.push(c),
        }
    }
    out
}

fn parts(text: &str) -> BTreeSet<String> {
    text.split('{')
        .skip(1)
        .filter_map(|p| p.split_once('}').map(|(n, _)| n.to_string()))
        .collect()
}

fn page_texts() -> BTreeSet<String> {
    let code: String = APP
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut keys: BTreeSet<String> = after(&code, &["tr(", "trn("])
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    for name in [
        "const KIND = {",
        "const KINDS = {",
        "const STATE = {",
        "const SERVER_TEMPLATES = [",
    ] {
        for text in block(name) {
            // Object keys such as "price-desc" are lower case with no spaces; labels aren't.
            if text
                .chars()
                .any(|c| c.is_uppercase() || c == ' ' || c == '{')
            {
                keys.insert(text);
            }
        }
    }
    keys.extend(
        [
            "Placed",
            "Claimed",
            "Delivered",
            "corporation",
            "alliance",
            "coalition",
        ]
        .map(String::from),
    );
    let mut rest = HTML;
    while let Some(at) = rest.find("data-tr") {
        rest = &rest[at..];
        let open = rest.find('>').unwrap() + 1;
        let close = rest[open..].find('<').unwrap() + open;
        keys.insert(
            rest[open..close]
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
        );
        rest = &rest[close..];
    }
    keys
}

#[test]
fn every_language_has_every_text() {
    let mut keys = page_texts();
    let templates: BTreeSet<String> = block("const SERVER_TEMPLATES = [")
        .iter()
        .map(|t| shape(t))
        .collect();
    for src in API {
        let src = src.split("#[cfg(test)]").next().unwrap();
        for (text, formatted) in after(src, &["Err(", "fail("]) {
            if formatted && text.contains('{') {
                assert!(
                    templates.contains(&shape(&text)),
                    "add {text:?} to SERVER_TEMPLATES in ui/app.js"
                );
            } else {
                keys.insert(text);
            }
        }
    }
    keys.extend(NOTES.iter().map(|s| s.to_string()));
    assert!(keys.len() > 200, "found only {} texts", keys.len());
    for (code, src) in LANGS {
        let cat = catalogue(src);
        for (key, value) in &cat {
            let forms: Vec<&str> = match value {
                Value::String(s) => vec![s],
                Value::Object(m) => m.values().map(|v| v.as_str().unwrap()).collect(),
                _ => panic!("{code}: {key:?} isn't text"),
            };
            for form in forms {
                // A plural form may leave the number out ("The row is below").
                let missing: Vec<_> = parts(form).difference(&parts(key)).cloned().collect();
                assert!(
                    missing.is_empty(),
                    "{code}: {key:?} has unknown parts {missing:?}"
                );
            }
        }
        if *code == "en" {
            continue;
        }
        let gaps: Vec<_> = keys.iter().filter(|k| !cat.contains_key(*k)).collect();
        assert!(gaps.is_empty(), "{code} is missing {gaps:?}");
    }
}

#[test]
fn the_page_loads_every_language() {
    for (code, _) in LANGS {
        assert!(
            HTML.contains(&format!("src=\"lang/{code}.js\"")),
            "store.html doesn't load {code}"
        );
    }
}
