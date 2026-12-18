// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Who may do what in a program.
//!
//! - Members of the program's page, or a page under it, see their balance, shop and send
//!   coins. Someone who left keeps a frozen balance they can see but not spend.
//! - **Directors and above** get every officer right for their own program without being
//!   assigned anything: for a corporation, its in-game CEO and Directors; for an alliance, the
//!   CEO and Directors of its executor corporation; for the coalition, its leadership group in
//!   Sovrel and superadmins. Sovrel reads the in-game roles hourly, so losing the role ends it.
//! - Anyone else needs the add-on permission (`manage`, `fulfil` or `transfers`) **and** to be
//!   a member or leader of the program's page. Add-on permissions apply everywhere in Sovrel,
//!   so the page check keeps a corporation's officer out of another corporation's program.

use crate::env::{Caller, Roles};
use serde::Serialize;

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Rights {
    pub member: bool,
    pub director: bool,
    pub manage: bool,
    pub fulfil: bool,
    pub transfers: bool,
}

impl Rights {
    pub fn officer(&self) -> bool {
        self.manage || self.fulfil || self.transfers
    }
}

/// The reasons that make someone a Director of a page of this kind.
fn director_reasons(kind: &str) -> &'static [&'static str] {
    match kind {
        "corporation" => &["ceo", "director", "superadmin"],
        "alliance" => &["executor-ceo", "executor-director", "superadmin"],
        _ => &["group", "superadmin"],
    }
}

pub fn of(caller: &Caller, roles: &Roles, page: &str, kind: &str) -> Rights {
    let member = roles.member_of.iter().any(|p| p == page);
    let in_page = member || roles.leads.iter().any(|p| p == page);
    let director = roles
        .direct
        .iter()
        .any(|(p, why)| p == page && director_reasons(kind).contains(&why.as_str()));
    let has = |perm: &str| director || (in_page && caller.permissions.iter().any(|p| p == perm));
    Rights {
        member,
        director,
        manage: has("manage"),
        fulfil: has("fulfil"),
        transfers: has("transfers"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caller(perms: &[&str]) -> Caller {
        Caller {
            account: "a".into(),
            name: None,
            character_id: None,
            permissions: perms.iter().map(|p| p.to_string()).collect(),
        }
    }

    fn roles(member_of: &[&str], direct: &[(&str, &str)]) -> Roles {
        Roles {
            member_of: member_of.iter().map(|p| p.to_string()).collect(),
            leads: direct.iter().map(|(p, _)| p.to_string()).collect(),
            direct: direct
                .iter()
                .map(|(p, w)| (p.to_string(), w.to_string()))
                .collect(),
        }
    }

    #[test]
    fn in_game_directors_get_everything_for_their_own_program() {
        let r = of(
            &caller(&[]),
            &roles(&["corp"], &[("corp", "director")]),
            "corp",
            "corporation",
        );
        assert!(r.director && r.manage && r.fulfil && r.transfers);
        // An executor Director runs the alliance's program, not a corporation's by that title.
        let r = of(
            &caller(&[]),
            &roles(&["ally", "corp"], &[("ally", "executor-director")]),
            "ally",
            "alliance",
        );
        assert!(r.director);
        let r = of(
            &caller(&[]),
            &roles(&["corp"], &[("corp", "director")]),
            "ally",
            "alliance",
        );
        assert!(!r.director && !r.officer());
    }

    #[test]
    fn a_leadership_group_counts_only_for_the_coalition() {
        let corp = of(
            &caller(&[]),
            &roles(&["corp"], &[("corp", "group")]),
            "corp",
            "corporation",
        );
        assert!(!corp.director && !corp.officer());
        let coal = of(
            &caller(&[]),
            &roles(&["coal"], &[("coal", "group")]),
            "coal",
            "coalition",
        );
        assert!(coal.director && coal.manage);
        let sa = of(
            &caller(&[]),
            &roles(&[], &[("coal", "superadmin")]),
            "coal",
            "coalition",
        );
        assert!(sa.director);
    }

    #[test]
    fn permissions_need_the_page_too() {
        let r = of(
            &caller(&["fulfil"]),
            &roles(&["corp"], &[]),
            "corp",
            "corporation",
        );
        assert!(r.member && r.fulfil && !r.manage && !r.transfers);
        let other = of(
            &caller(&["manage", "fulfil", "transfers"]),
            &roles(&["corp"], &[]),
            "other",
            "corporation",
        );
        assert_eq!(other, Rights::default());
    }
}
