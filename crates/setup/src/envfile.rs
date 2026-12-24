// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `.env` files as text: `KEY=value` lines, comments kept. Compose and the shell installer
//! (`docker/installer/sovrel-install.sh`, `upgrade`) read them the same way.

/// The value of an uncommented `KEY=` line. The last one wins, as in Compose.
pub fn get(text: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}=");
    text.lines()
        .rev()
        .find_map(|l| l.strip_prefix(&prefix))
        .map(str::to_string)
}

/// Replaces `KEY=`'s line (the first; later ones are dropped), or appends one.
pub fn set(text: &str, key: &str, value: &str) -> String {
    let prefix = format!("{key}=");
    let mut out = String::with_capacity(text.len() + key.len() + value.len() + 2);
    let mut done = false;
    for line in text.lines() {
        if line.starts_with(&prefix) {
            if !done {
                out.push_str(&prefix);
                out.push_str(value);
                out.push('\n');
                done = true;
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    if !done {
        out.push_str(&prefix);
        out.push_str(value);
        out.push('\n');
    }
    out
}

/// Drops `KEY=`'s lines.
pub fn remove(text: &str, key: &str) -> String {
    let prefix = format!("{key}=");
    text.lines()
        .filter(|l| !l.starts_with(&prefix))
        .flat_map(|l| [l, "\n"])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_and_set() {
        let text = "# A=commented\nA=1\nB=\nA=2\n";
        assert_eq!(get(text, "A").as_deref(), Some("2"));
        assert_eq!(get(text, "B").as_deref(), Some(""));
        assert_eq!(get(text, "C"), None);
        let out = set(text, "A", "x y");
        assert_eq!(out, "# A=commented\nA=x y\nB=\n");
        assert_eq!(set("B=1\n", "C", "2"), "B=1\nC=2\n");
        assert_eq!(remove(text, "A"), "# A=commented\nB=\n");
    }
}
