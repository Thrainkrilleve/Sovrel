// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! A generic starter pack. It is not inserted by the migration and it is not enabled until an
//! admin asks. Nothing in it names a real corporation, alliance or pilot.

use super::schema::{self, PackFile};
use serde_json::json;

pub fn pack() -> PackFile {
    schema::parse_pack(&json!({
        "schema": 1,
        "pack": {
            "key": "starter",
            "name": "Starter checks",
            "description": "Generic checks a new install can turn on. They are off until you enable them.",
            "version": 1
        },
        "rules": [
            rule("hostile-transfer", "Large transfer with a hostile", "A player donation or trade with a hostile party at or above the medium amount.", "medium", "both", json!({
                "op": "and",
                "conditions": [{
                    "type": "isk_transfer",
                    "direction": "either",
                    "party": "hostile",
                    "min_isk": {"threshold": "isk_medium_amount"},
                    "within_days": {"threshold": "member_report_days"}
                }]
            })),
            rule("hostile-mail", "Mail with a hostile", "Mail headers exchanged with a hostile party. Subjects are not read.", "medium", "both", json!({
                "op": "and",
                "conditions": [{
                    "type": "mail_with",
                    "direction": "either",
                    "party": "hostile",
                    "within_days": {"threshold": "hostile_mail_days"}
                }]
            })),
            rule("corp-hops", "Short corporation stays", "Several corporation stays shorter than the hop setting.", "low", "applicant", json!({
                "op": "and",
                "conditions": [{
                    "type": "corp_hop",
                    "max_days": {"threshold": "corp_hop_days"},
                    "min_hops": 3
                }]
            })),
            rule("blacklist-tenure", "Time in a blacklisted corporation", "At least a week in a corporation that is on a blacklist.", "high", "both", json!({
                "op": "and",
                "conditions": [{
                    "type": "listed_tenure",
                    "party": "blacklist",
                    "kind": "corporation",
                    "min_days": {"value": 7}
                }]
            })),
            rule("low-standing", "Low standing toward a hostile", "A contact standing at or below the hostile line, on a hostile party.", "medium", "both", json!({
                "op": "and",
                "conditions": [{
                    "type": "standing",
                    "compare": "at_or_below",
                    "value": {"threshold": "hostile_standing_max"},
                    "contact_type": "any",
                    "party": "hostile"
                }]
            })),
            rule("outside-cluster", "Characters in one outside corporation", "Several of the account's characters share a corporation that is not a home corporation.", "low", "both", json!({
                "op": "and",
                "conditions": [{
                    "type": "corp_cluster",
                    "min_characters": {"threshold": "corp_cluster_min_characters"},
                    "outside_only": true
                }]
            })),
            rule("blacklist-member", "Member of a blacklisted group", "The character's current corporation or alliance is on a blacklist.", "high", "both", json!({
                "op": "and",
                "conditions": [{
                    "type": "membership",
                    "list": "blacklist",
                    "kind": "either"
                }]
            })),
            rule("hostile-contract", "Contract with a hostile", "A contract with a hostile party at or above the medium amount. Skipped when there are no contract rows.", "medium", "both", json!({
                "op": "and",
                "conditions": [{
                    "type": "contract",
                    "direction": "either",
                    "party": "hostile",
                    "min_isk": {"threshold": "isk_medium_amount"},
                    "within_days": {"threshold": "member_report_days"}
                }]
            })),
            rule("young-character", "Young character", "A character younger than 90 days, when a birthday is stored.", "low", "applicant", json!({
                "op": "and",
                "conditions": [{
                    "type": "character_age",
                    "compare": "younger_than",
                    "days": {"value": 90}
                }]
            })),
            rule("low-skill-points", "Few skill points", "Fewer than 5 million skill points, when skills are stored.", "low", "applicant", json!({
                "op": "and",
                "conditions": [{
                    "type": "skill_points",
                    "compare": "below",
                    "points": {"value": 5000000}
                }]
            }))
        ]
    }))
    .expect("starter pack is valid")
}

fn rule(
    key: &str,
    name: &str,
    description: &str,
    severity: &str,
    scope: &str,
    logic: serde_json::Value,
) -> serde_json::Value {
    json!({
        "key": key,
        "name": name,
        "description": description,
        "severity": severity,
        "scope": scope,
        "enabled": false,
        "logic": logic,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_pack_is_generic_and_off() {
        let pack = pack();
        assert_eq!(pack.key, "starter");
        assert_eq!(pack.version, 1);
        assert_eq!(pack.rules.len(), 10);
        assert!(pack.rules.iter().all(|r| !r.body.enabled));
        let text = pack.to_json().to_string().to_lowercase();
        for needle in [
            "discord.com",
            "@",
            "example.com",
            "goons",
            "pandemic",
            "test alliance",
        ] {
            assert!(
                !text.contains(needle),
                "{needle} slipped into the starter pack"
            );
        }
        let again = schema::parse_pack(&pack.to_json()).unwrap();
        assert_eq!(pack, again);
    }
}
