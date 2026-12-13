// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! The rule document: a closed set of condition types, combined with AND or OR and one
//! level of grouping. Parsing rejects unknown fields, unknown types and out-of-range
//! numbers, so a bad import never becomes a stored rule.

use serde::Serialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::reporter::{self, HIGH, LOW, MEDIUM};

pub const SCHEMA_VERSION: u64 = 1;
pub const MAX_CONDITIONS: usize = 32;
/// The root group is not nested. A group inside it is the one allowed level.
pub const MAX_NESTED_GROUPS: u8 = 1;
pub const MAX_IDS: usize = 50;
pub const MAX_PACK_RULES: usize = 100;
pub const MAX_RULES_PER_RUN: i64 = 200;
pub const MAX_ROWS: i64 = 500;
const MAX_NAME: usize = 80;
const MAX_DESCRIPTION: usize = 500;
const MAX_KEY: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Low,
    Medium,
    High,
}

impl Severity {
    pub fn code(self) -> i16 {
        match self {
            Severity::Low => LOW,
            Severity::Medium => MEDIUM,
            Severity::High => HIGH,
        }
    }

    /// Report score. High and medium clear the bands the report shows. Low stays in raw findings.
    pub fn score(self) -> i16 {
        match self {
            Severity::Low => 10,
            Severity::Medium => 40,
            Severity::High => 80,
        }
    }

    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "low" => Ok(Severity::Low),
            "medium" => Ok(Severity::Medium),
            "high" => Ok(Severity::High),
            _ => Err("Severity must be low, medium or high".into()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Applicant,
    Member,
    Both,
}

impl Scope {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "applicant" => Ok(Scope::Applicant),
            "member" => Ok(Scope::Member),
            "both" => Ok(Scope::Both),
            _ => Err("Scope must be applicant, member or both".into()),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Applicant => "applicant",
            Scope::Member => "member",
            Scope::Both => "both",
        }
    }

    pub fn applies(self, applicant: bool) -> bool {
        match self {
            Scope::Both => true,
            Scope::Applicant => applicant,
            Scope::Member => !applicant,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Op {
    And,
    Or,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Logic {
    pub op: Op,
    pub conditions: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Node {
    Group(Logic),
    Leaf(Condition),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum NumberSpec {
    Value { value: f64 },
    Threshold { threshold: String },
}

impl NumberSpec {
    pub fn resolve(&self, config: &reporter::Config) -> f64 {
        match self {
            NumberSpec::Value { value } => *value,
            NumberSpec::Threshold { threshold } => config.threshold(threshold),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PartyName {
    Hostile,
    Friendly,
    Blacklist,
    AnyPlayer,
    SameCorporation,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Party {
    Name(PartyName),
    Ids { ids: Vec<i64> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    To,
    From,
    Either,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MailDirection {
    From,
    To,
    Either,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContractDirection {
    Issued,
    Received,
    Either,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KillRole {
    Victim,
    Attacker,
    Either,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StandingCompare {
    AtOrBelow,
    AtOrAbove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgeCompare {
    YoungerThan,
    OlderThan,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillCompare {
    Below,
    AtOrAbove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactKind {
    Any,
    Character,
    Corporation,
    Alliance,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MembershipList {
    Hostile,
    Blacklist,
    Either,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Corporation,
    Alliance,
    Either,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Condition {
    IskTransfer {
        direction: TransferDirection,
        party: Party,
        min_isk: NumberSpec,
        within_days: NumberSpec,
    },
    MailWith {
        direction: MailDirection,
        party: Party,
        within_days: NumberSpec,
    },
    CorpHop {
        max_days: NumberSpec,
        min_hops: u16,
    },
    ListedTenure {
        party: Party,
        kind: EntityKind,
        min_days: NumberSpec,
    },
    Standing {
        compare: StandingCompare,
        value: NumberSpec,
        contact_type: ContactKind,
        #[serde(skip_serializing_if = "Option::is_none")]
        party: Option<Party>,
    },
    CorpCluster {
        min_characters: NumberSpec,
        outside_only: bool,
    },
    Membership {
        list: MembershipList,
        kind: EntityKind,
    },
    Contract {
        direction: ContractDirection,
        party: Party,
        min_isk: NumberSpec,
        within_days: NumberSpec,
    },
    AssetValue {
        min_isk: NumberSpec,
    },
    CharacterAge {
        compare: AgeCompare,
        days: NumberSpec,
    },
    SkillPoints {
        compare: SkillCompare,
        points: NumberSpec,
    },
    WatchedContact {
        min_characters: u16,
        #[serde(skip_serializing_if = "Option::is_none")]
        party: Option<Party>,
    },
    Killmail {
        role: KillRole,
        party: Party,
        within_days: NumberSpec,
    },
}

impl Condition {
    pub fn type_name(&self) -> &'static str {
        match self {
            Condition::IskTransfer { .. } => "isk_transfer",
            Condition::MailWith { .. } => "mail_with",
            Condition::CorpHop { .. } => "corp_hop",
            Condition::ListedTenure { .. } => "listed_tenure",
            Condition::Standing { .. } => "standing",
            Condition::CorpCluster { .. } => "corp_cluster",
            Condition::Membership { .. } => "membership",
            Condition::Contract { .. } => "contract",
            Condition::AssetValue { .. } => "asset_value",
            Condition::CharacterAge { .. } => "character_age",
            Condition::SkillPoints { .. } => "skill_points",
            Condition::WatchedContact { .. } => "watched_contact",
            Condition::Killmail { .. } => "killmail",
        }
    }

    /// Scope category this condition reads. `None` is public or org data, which is not a
    /// pilot's optional share. A withdrawn category is not re-checked.
    pub fn category(&self) -> Option<&'static str> {
        match self {
            Condition::IskTransfer { .. } => Some("wallet"),
            Condition::MailWith { .. } => Some("mail"),
            Condition::Contract { .. } => Some("contracts"),
            Condition::AssetValue { .. } => Some("assets"),
            Condition::Standing { .. } | Condition::WatchedContact { .. } => Some("contacts"),
            Condition::Killmail { .. } => Some("killmails"),
            Condition::SkillPoints { .. } => Some("skills"),
            Condition::CorpHop { .. }
            | Condition::ListedTenure { .. }
            | Condition::CharacterAge { .. }
            | Condition::CorpCluster { .. }
            | Condition::Membership { .. } => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RuleBody {
    pub name: String,
    pub description: String,
    pub severity: Severity,
    pub scope: Scope,
    pub enabled: bool,
    pub logic: Logic,
}

impl RuleBody {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "description": self.description,
            "severity": self.severity,
            "scope": self.scope,
            "enabled": self.enabled,
            "logic": self.logic,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PackRule {
    pub key: String,
    pub body: RuleBody,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PackFile {
    pub key: String,
    pub name: String,
    pub description: String,
    pub version: i32,
    pub rules: Vec<PackRule>,
}

impl PackFile {
    pub fn to_json(&self) -> Value {
        json!({
            "schema": SCHEMA_VERSION,
            "pack": {
                "key": self.key,
                "name": self.name,
                "description": self.description,
                "version": self.version,
            },
            "rules": self.rules.iter().map(|r| {
                let mut v = r.body.to_json();
                v.as_object_mut().unwrap().insert("key".into(), json!(r.key));
                v
            }).collect::<Vec<_>>(),
        })
    }
}

#[derive(Clone, Debug)]
pub struct StoredRule {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub severity: i16,
    pub scope: Scope,
    pub enabled: bool,
    pub logic: Logic,
    pub version: i32,
}

impl StoredRule {
    pub fn check_name(&self) -> String {
        check_name(self.id)
    }

    pub fn severity(&self) -> Severity {
        Severity::from_code(self.severity)
    }
}

impl Severity {
    pub fn from_code(code: i16) -> Self {
        if code >= HIGH {
            Severity::High
        } else if code >= MEDIUM {
            Severity::Medium
        } else {
            Severity::Low
        }
    }
}

pub fn check_name(id: Uuid) -> String {
    format!("rule:{id}")
}

pub fn rule_id_from_check(name: &str) -> Option<Uuid> {
    let rest = name.strip_prefix("rule:")?;
    Uuid::parse_str(rest).ok()
}

pub fn data_categories(logic: &Logic) -> Vec<&'static str> {
    let mut out = Vec::new();
    walk(logic, &mut |c| {
        if let Some(cat) = c.category()
            && !out.contains(&cat)
        {
            out.push(cat);
        }
    });
    out
}

fn walk(logic: &Logic, f: &mut dyn FnMut(&Condition)) {
    for node in &logic.conditions {
        match node {
            Node::Leaf(c) => f(c),
            Node::Group(g) => walk(g, f),
        }
    }
}

pub fn parse_rule(value: &Value) -> Result<RuleBody, String> {
    let obj = object(value, "rule")?;
    only_keys(
        obj,
        &[
            "name",
            "description",
            "severity",
            "scope",
            "enabled",
            "logic",
        ],
        "rule",
    )?;
    Ok(RuleBody {
        name: text(req(obj, "name", "rule")?, "Name", 1, MAX_NAME)?,
        description: text(
            req(obj, "description", "rule")?,
            "Description",
            0,
            MAX_DESCRIPTION,
        )?,
        severity: Severity::parse(req_str(obj, "severity", "rule")?)?,
        scope: Scope::parse(req_str(obj, "scope", "rule")?)?,
        enabled: req_bool(obj, "enabled", "rule")?,
        logic: parse_logic(req(obj, "logic", "rule")?)?,
    })
}

pub fn parse_pack(value: &Value) -> Result<PackFile, String> {
    let obj = object(value, "pack file")?;
    only_keys(obj, &["schema", "pack", "rules"], "pack file")?;
    let schema = req_u64(obj, "schema", "pack file")?;
    if schema != SCHEMA_VERSION {
        return Err(format!(
            "Unsupported pack schema {schema}. This version reads schema {SCHEMA_VERSION}."
        ));
    }
    let pack = object(req(obj, "pack", "pack file")?, "pack")?;
    only_keys(pack, &["key", "name", "description", "version"], "pack")?;
    let rules_v = req(obj, "rules", "pack file")?
        .as_array()
        .ok_or("rules must be a list")?;
    if rules_v.is_empty() {
        return Err("A pack needs at least one rule".into());
    }
    if rules_v.len() > MAX_PACK_RULES {
        return Err(format!("A pack can hold at most {MAX_PACK_RULES} rules"));
    }
    let mut rules = Vec::with_capacity(rules_v.len());
    let mut seen = Vec::new();
    for (i, raw) in rules_v.iter().enumerate() {
        let rule_obj = object(raw, "rule")?;
        only_keys(
            rule_obj,
            &[
                "key",
                "name",
                "description",
                "severity",
                "scope",
                "enabled",
                "logic",
            ],
            "rule",
        )?;
        let key = slug(req_str(rule_obj, "key", "rule")?)?;
        if seen.contains(&key) {
            return Err(format!("Rule key {key} is used more than once"));
        }
        seen.push(key.clone());
        let mut without_key = raw.clone();
        without_key
            .as_object_mut()
            .expect("rule is an object")
            .remove("key");
        let body = parse_rule(&without_key).map_err(|e| format!("Rule {} ({key}): {e}", i + 1))?;
        rules.push(PackRule { key, body });
    }
    Ok(PackFile {
        key: slug(req_str(pack, "key", "pack")?)?,
        name: text(req(pack, "name", "pack")?, "Pack name", 1, MAX_NAME)?,
        description: text(
            req(pack, "description", "pack")?,
            "Pack description",
            0,
            MAX_DESCRIPTION,
        )?,
        version: range_i32(req_u64(pack, "version", "pack")?, 1, 10_000, "Pack version")?,
        rules,
    })
}

pub fn parse_logic(value: &Value) -> Result<Logic, String> {
    let logic = parse_group(value, 0)?;
    let mut count = 0;
    count_leaves(&logic, &mut count)?;
    if count == 0 {
        return Err("Add at least one condition".into());
    }
    Ok(logic)
}

fn count_leaves(logic: &Logic, count: &mut usize) -> Result<(), String> {
    for node in &logic.conditions {
        match node {
            Node::Leaf(_) => {
                *count += 1;
                if *count > MAX_CONDITIONS {
                    return Err(format!(
                        "A rule can have at most {MAX_CONDITIONS} conditions"
                    ));
                }
            }
            Node::Group(g) => count_leaves(g, count)?,
        }
    }
    Ok(())
}

fn parse_group(value: &Value, depth: u8) -> Result<Logic, String> {
    let obj = object(value, "group")?;
    only_keys(obj, &["op", "conditions"], "group")?;
    let op = match req_str(obj, "op", "group")? {
        "and" => Op::And,
        "or" => Op::Or,
        other => return Err(format!("op must be and or or, not {other}")),
    };
    let list = req(obj, "conditions", "group")?
        .as_array()
        .ok_or("conditions must be a list")?;
    if list.is_empty() {
        return Err("A group needs at least one condition".into());
    }
    let mut conditions = Vec::with_capacity(list.len());
    for item in list {
        conditions.push(parse_node(item, depth)?);
    }
    Ok(Logic { op, conditions })
}

fn parse_node(value: &Value, depth: u8) -> Result<Node, String> {
    let obj = object(value, "condition")?;
    if obj.contains_key("op") {
        if depth >= MAX_NESTED_GROUPS {
            return Err("Rules can group conditions once. This group is nested further.".into());
        }
        if obj.contains_key("type") {
            return Err("A group has op and conditions, not a condition type".into());
        }
        return Ok(Node::Group(parse_group(value, depth + 1)?));
    }
    Ok(Node::Leaf(parse_condition(obj)?))
}

fn parse_condition(obj: &Map<String, Value>) -> Result<Condition, String> {
    let type_name = req_str(obj, "type", "condition")?;
    match type_name {
        "isk_transfer" => {
            only_keys(
                obj,
                &["type", "direction", "party", "min_isk", "within_days"],
                "isk_transfer",
            )?;
            Ok(Condition::IskTransfer {
                direction: transfer_direction(req_str(obj, "direction", "isk_transfer")?)?,
                party: party(req(obj, "party", "isk_transfer")?, false)?,
                min_isk: amount(req(obj, "min_isk", "isk_transfer")?, "min_isk", 0.0, 1e15)?,
                within_days: days(
                    req(obj, "within_days", "isk_transfer")?,
                    "within_days",
                    3650.0,
                )?,
            })
        }
        "mail_with" => {
            only_keys(
                obj,
                &["type", "direction", "party", "within_days"],
                "mail_with",
            )?;
            Ok(Condition::MailWith {
                direction: mail_direction(req_str(obj, "direction", "mail_with")?)?,
                party: party(req(obj, "party", "mail_with")?, false)?,
                within_days: days(req(obj, "within_days", "mail_with")?, "within_days", 3650.0)?,
            })
        }
        "corp_hop" => {
            only_keys(obj, &["type", "max_days", "min_hops"], "corp_hop")?;
            Ok(Condition::CorpHop {
                max_days: days(req(obj, "max_days", "corp_hop")?, "max_days", 3650.0)?,
                min_hops: small(req(obj, "min_hops", "corp_hop")?, "min_hops", 1, 100)?,
            })
        }
        "listed_tenure" => {
            only_keys(obj, &["type", "party", "kind", "min_days"], "listed_tenure")?;
            Ok(Condition::ListedTenure {
                party: party(req(obj, "party", "listed_tenure")?, false)?,
                kind: entity_kind(req_str(obj, "kind", "listed_tenure")?, true)?,
                min_days: days(req(obj, "min_days", "listed_tenure")?, "min_days", 20000.0)?,
            })
        }
        "standing" => {
            only_keys(
                obj,
                &["type", "compare", "value", "contact_type", "party"],
                "standing",
            )?;
            Ok(Condition::Standing {
                compare: standing_compare(req_str(obj, "compare", "standing")?)?,
                value: amount(req(obj, "value", "standing")?, "value", -10.0, 10.0)?,
                contact_type: contact_kind(req_str(obj, "contact_type", "standing")?)?,
                party: opt_party(obj, false)?,
            })
        }
        "corp_cluster" => {
            only_keys(
                obj,
                &["type", "min_characters", "outside_only"],
                "corp_cluster",
            )?;
            Ok(Condition::CorpCluster {
                min_characters: count_spec(
                    req(obj, "min_characters", "corp_cluster")?,
                    "min_characters",
                )?,
                outside_only: match obj.get("outside_only") {
                    None => true,
                    Some(v) => v.as_bool().ok_or("outside_only must be true or false")?,
                },
            })
        }
        "membership" => {
            only_keys(obj, &["type", "list", "kind"], "membership")?;
            Ok(Condition::Membership {
                list: membership_list(req_str(obj, "list", "membership")?)?,
                kind: entity_kind(req_str(obj, "kind", "membership")?, true)?,
            })
        }
        "contract" => {
            only_keys(
                obj,
                &["type", "direction", "party", "min_isk", "within_days"],
                "contract",
            )?;
            Ok(Condition::Contract {
                direction: contract_direction(req_str(obj, "direction", "contract")?)?,
                party: party(req(obj, "party", "contract")?, false)?,
                min_isk: amount(req(obj, "min_isk", "contract")?, "min_isk", 0.0, 1e15)?,
                within_days: days(req(obj, "within_days", "contract")?, "within_days", 3650.0)?,
            })
        }
        "asset_value" => {
            only_keys(obj, &["type", "min_isk"], "asset_value")?;
            Ok(Condition::AssetValue {
                min_isk: amount(req(obj, "min_isk", "asset_value")?, "min_isk", 0.0, 1e15)?,
            })
        }
        "character_age" => {
            only_keys(obj, &["type", "compare", "days"], "character_age")?;
            Ok(Condition::CharacterAge {
                compare: age_compare(req_str(obj, "compare", "character_age")?)?,
                days: days(req(obj, "days", "character_age")?, "days", 20000.0)?,
            })
        }
        "skill_points" => {
            only_keys(obj, &["type", "compare", "points"], "skill_points")?;
            Ok(Condition::SkillPoints {
                compare: skill_compare(req_str(obj, "compare", "skill_points")?)?,
                points: amount(req(obj, "points", "skill_points")?, "points", 0.0, 1e12)?,
            })
        }
        "watched_contact" => {
            only_keys(obj, &["type", "min_characters", "party"], "watched_contact")?;
            Ok(Condition::WatchedContact {
                min_characters: small(
                    req(obj, "min_characters", "watched_contact")?,
                    "min_characters",
                    1,
                    50,
                )?,
                party: opt_party(obj, false)?,
            })
        }
        "killmail" => {
            only_keys(obj, &["type", "role", "party", "within_days"], "killmail")?;
            Ok(Condition::Killmail {
                role: kill_role(req_str(obj, "role", "killmail")?)?,
                party: party(req(obj, "party", "killmail")?, true)?,
                within_days: days(req(obj, "within_days", "killmail")?, "within_days", 3650.0)?,
            })
        }
        other => Err(format!(
            "Unknown condition type {other}. Pick a type from the list."
        )),
    }
}

fn opt_party(obj: &Map<String, Value>, allow_same_corp: bool) -> Result<Option<Party>, String> {
    match obj.get("party") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => Ok(Some(party(v, allow_same_corp)?)),
    }
}

fn party(value: &Value, allow_same_corp: bool) -> Result<Party, String> {
    match value {
        Value::String(s) => {
            let name = match s.as_str() {
                "hostile" => PartyName::Hostile,
                "friendly" => PartyName::Friendly,
                "blacklist" => PartyName::Blacklist,
                "any_player" => PartyName::AnyPlayer,
                "same_corporation" if allow_same_corp => PartyName::SameCorporation,
                "same_corporation" => {
                    return Err("same_corporation is only for the killmail condition".into());
                }
                other => {
                    return Err(format!(
                        "Unknown party {other}. Use hostile, friendly, blacklist, any_player, or a list of ids."
                    ));
                }
            };
            Ok(Party::Name(name))
        }
        Value::Object(obj) => {
            only_keys(obj, &["ids"], "party")?;
            let ids = req(obj, "ids", "party")?
                .as_array()
                .ok_or("party.ids must be a list")?;
            if ids.is_empty() || ids.len() > MAX_IDS {
                return Err(format!("party.ids needs 1 to {MAX_IDS} ids"));
            }
            let mut out = Vec::with_capacity(ids.len());
            for id in ids {
                let n = id.as_i64().ok_or("Each party id must be a whole number")?;
                if !(1..=1_000_000_000_000).contains(&n) {
                    return Err(format!("Party id {n} is out of range"));
                }
                out.push(n);
            }
            Ok(Party::Ids { ids: out })
        }
        _ => Err("party must be a name or {\"ids\": [...]}".into()),
    }
}

fn amount(value: &Value, name: &str, min: f64, max: f64) -> Result<NumberSpec, String> {
    number_spec(value, name, min, max, true)
}

fn days(value: &Value, name: &str, max: f64) -> Result<NumberSpec, String> {
    number_spec(value, name, 1.0, max, false)
}

fn count_spec(value: &Value, name: &str) -> Result<NumberSpec, String> {
    number_spec(value, name, 1.0, 100.0, false)
}

fn number_spec(
    value: &Value,
    name: &str,
    min: f64,
    max: f64,
    standing_ok: bool,
) -> Result<NumberSpec, String> {
    let obj = object(value, name)?;
    only_keys(obj, &["value", "threshold"], name)?;
    match (obj.get("value"), obj.get("threshold")) {
        (Some(v), None) => {
            let n = v
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| format!("{name} must be a number"))?;
            if n < min || n > max {
                return Err(format!("{name} must be between {min} and {max}"));
            }
            if !standing_ok && n < 0.0 {
                return Err(format!("{name} can't be negative"));
            }
            Ok(NumberSpec::Value { value: n })
        }
        (None, Some(v)) => {
            let key = v
                .as_str()
                .ok_or_else(|| format!("{name} threshold must be a name"))?;
            if reporter::threshold_meta(key).is_none() {
                return Err(format!("Unknown threshold {key}"));
            }
            Ok(NumberSpec::Threshold {
                threshold: key.to_string(),
            })
        }
        _ => Err(format!(
            "{name} needs either a value or a threshold, not both"
        )),
    }
}

fn transfer_direction(s: &str) -> Result<TransferDirection, String> {
    match s {
        "to" => Ok(TransferDirection::To),
        "from" => Ok(TransferDirection::From),
        "either" => Ok(TransferDirection::Either),
        _ => Err("direction must be to, from or either".into()),
    }
}
fn mail_direction(s: &str) -> Result<MailDirection, String> {
    match s {
        "from" => Ok(MailDirection::From),
        "to" => Ok(MailDirection::To),
        "either" => Ok(MailDirection::Either),
        _ => Err("direction must be from, to or either".into()),
    }
}
fn contract_direction(s: &str) -> Result<ContractDirection, String> {
    match s {
        "issued" => Ok(ContractDirection::Issued),
        "received" => Ok(ContractDirection::Received),
        "either" => Ok(ContractDirection::Either),
        _ => Err("direction must be issued, received or either".into()),
    }
}
fn kill_role(s: &str) -> Result<KillRole, String> {
    match s {
        "victim" => Ok(KillRole::Victim),
        "attacker" => Ok(KillRole::Attacker),
        "either" => Ok(KillRole::Either),
        _ => Err("role must be victim, attacker or either".into()),
    }
}
fn standing_compare(s: &str) -> Result<StandingCompare, String> {
    match s {
        "at_or_below" => Ok(StandingCompare::AtOrBelow),
        "at_or_above" => Ok(StandingCompare::AtOrAbove),
        _ => Err("compare must be at_or_below or at_or_above".into()),
    }
}
fn age_compare(s: &str) -> Result<AgeCompare, String> {
    match s {
        "younger_than" => Ok(AgeCompare::YoungerThan),
        "older_than" => Ok(AgeCompare::OlderThan),
        _ => Err("compare must be younger_than or older_than".into()),
    }
}
fn skill_compare(s: &str) -> Result<SkillCompare, String> {
    match s {
        "below" => Ok(SkillCompare::Below),
        "at_or_above" => Ok(SkillCompare::AtOrAbove),
        _ => Err("compare must be below or at_or_above".into()),
    }
}
fn contact_kind(s: &str) -> Result<ContactKind, String> {
    match s {
        "any" => Ok(ContactKind::Any),
        "character" => Ok(ContactKind::Character),
        "corporation" => Ok(ContactKind::Corporation),
        "alliance" => Ok(ContactKind::Alliance),
        _ => Err("contact_type must be any, character, corporation or alliance".into()),
    }
}
fn entity_kind(s: &str, allow_either: bool) -> Result<EntityKind, String> {
    match s {
        "corporation" => Ok(EntityKind::Corporation),
        "alliance" => Ok(EntityKind::Alliance),
        "either" if allow_either => Ok(EntityKind::Either),
        "either" => Err("kind must be corporation or alliance".into()),
        _ => Err("kind must be corporation, alliance or either".into()),
    }
}
fn membership_list(s: &str) -> Result<MembershipList, String> {
    match s {
        "hostile" => Ok(MembershipList::Hostile),
        "blacklist" => Ok(MembershipList::Blacklist),
        "either" => Ok(MembershipList::Either),
        _ => Err("list must be hostile, blacklist or either".into()),
    }
}

fn object<'a>(value: &'a Value, what: &str) -> Result<&'a Map<String, Value>, String> {
    value
        .as_object()
        .ok_or_else(|| format!("{what} must be an object"))
}

fn only_keys(obj: &Map<String, Value>, allowed: &[&str], what: &str) -> Result<(), String> {
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("Unknown field {key} on {what}"));
        }
    }
    Ok(())
}

fn req<'a>(obj: &'a Map<String, Value>, key: &str, what: &str) -> Result<&'a Value, String> {
    obj.get(key).ok_or_else(|| format!("{what} needs {key}"))
}

fn req_str<'a>(obj: &'a Map<String, Value>, key: &str, what: &str) -> Result<&'a str, String> {
    req(obj, key, what)?
        .as_str()
        .ok_or_else(|| format!("{what}.{key} must be text"))
}

fn req_bool(obj: &Map<String, Value>, key: &str, what: &str) -> Result<bool, String> {
    req(obj, key, what)?
        .as_bool()
        .ok_or_else(|| format!("{what}.{key} must be true or false"))
}

fn req_u64(obj: &Map<String, Value>, key: &str, what: &str) -> Result<u64, String> {
    let v = req(obj, key, what)?;
    if let Some(n) = v.as_u64() {
        return Ok(n);
    }
    if let Some(n) = v.as_f64()
        && n.is_finite()
        && n >= 0.0
        && n.fract() == 0.0
    {
        return Ok(n as u64);
    }
    Err(format!("{what}.{key} must be a whole number"))
}

fn range_i32(n: u64, min: i32, max: i32, what: &str) -> Result<i32, String> {
    if n > i32::MAX as u64 || (n as i32) < min || (n as i32) > max {
        return Err(format!("{what} must be between {min} and {max}"));
    }
    Ok(n as i32)
}

fn small(value: &Value, name: &str, min: u16, max: u16) -> Result<u16, String> {
    let n = value
        .as_u64()
        .or_else(|| {
            value
                .as_f64()
                .filter(|n| n.is_finite() && n.fract() == 0.0 && *n >= 0.0)
                .map(|n| n as u64)
        })
        .ok_or_else(|| format!("{name} must be a whole number"))?;
    if n < min as u64 || n > max as u64 {
        return Err(format!("{name} must be between {min} and {max}"));
    }
    Ok(n as u16)
}

fn text(value: &Value, field: &str, min: usize, max: usize) -> Result<String, String> {
    let s = value
        .as_str()
        .ok_or_else(|| format!("{field} must be text"))?
        .trim();
    if s.chars().any(|c| c.is_control()) {
        return Err(format!("{field} can't include control characters"));
    }
    let len = s.chars().count();
    if len < min {
        return Err(format!("{field} is required"));
    }
    if len > max {
        return Err(format!("{field} must be at most {max} characters"));
    }
    Ok(s.to_string())
}

fn slug(s: &str) -> Result<String, String> {
    let s = s.trim();
    let ok = (1..=MAX_KEY).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.contains("--");
    if ok {
        Ok(s.to_string())
    } else {
        Err("A key uses lower-case letters, digits and single hyphens, up to 40 characters".into())
    }
}

/// Field metadata for the builder. `example` is a condition the parser accepts.
pub fn catalog() -> Value {
    json!({
        "schema": SCHEMA_VERSION,
        "severities": ["low", "medium", "high"],
        "scopes": [
            {"value": "applicant", "label": "Applicants"},
            {"value": "member", "label": "Members"},
            {"value": "both", "label": "Applicants and members"}
        ],
        "parties": ["hostile", "friendly", "blacklist", "any_player"],
        "thresholds": reporter::DEFAULT_THRESHOLDS.iter().map(|(k, _, _)| *k).collect::<Vec<_>>(),
        "types": examples().into_iter().map(|(name, label, help, example)| {
            json!({
                "type": name,
                "label": label,
                "help": help,
                "example": example,
            })
        }).collect::<Vec<_>>(),
    })
}

pub fn examples() -> Vec<(&'static str, &'static str, &'static str, Value)> {
    vec![
        (
            "isk_transfer",
            "ISK transfer",
            "A player donation or player trade to or from a party, at or above an amount, inside a window.",
            json!({"type":"isk_transfer","direction":"either","party":"hostile","min_isk":{"threshold":"isk_medium_amount"},"within_days":{"threshold":"member_report_days"}}),
        ),
        (
            "mail_with",
            "Mail",
            "A mail header sent to or received from a party inside a window. The subject is not read.",
            json!({"type":"mail_with","direction":"either","party":"hostile","within_days":{"threshold":"hostile_mail_days"}}),
        ),
        (
            "corp_hop",
            "Corporation hops",
            "Corporation stays shorter than a number of days. The current stay counts.",
            json!({"type":"corp_hop","max_days":{"threshold":"corp_hop_days"},"min_hops":3}),
        ),
        (
            "listed_tenure",
            "Time in a listed group",
            "Days spent in corporations or alliances that match a party. Alliance membership uses the corporation's current alliance.",
            json!({"type":"listed_tenure","party":"blacklist","kind":"corporation","min_days":{"value":7}}),
        ),
        (
            "standing",
            "Contact standing",
            "A contact at or beyond a standing. Optionally only contacts that match a party.",
            json!({"type":"standing","compare":"at_or_below","value":{"threshold":"hostile_standing_max"},"contact_type":"any","party":"hostile"}),
        ),
        (
            "corp_cluster",
            "Corporation cluster",
            "This many of the account's characters share one corporation. Outside corporations are the ones that are not home.",
            json!({"type":"corp_cluster","min_characters":{"threshold":"corp_cluster_min_characters"},"outside_only":true}),
        ),
        (
            "membership",
            "Group membership",
            "The character's current corporation or alliance is on the hostile list or a blacklist.",
            json!({"type":"membership","list":"blacklist","kind":"either"}),
        ),
        (
            "contract",
            "Contract",
            "A contract with a party at or above an amount, inside a window. Skipped when the character has no contract rows.",
            json!({"type":"contract","direction":"either","party":"hostile","min_isk":{"threshold":"isk_medium_amount"},"within_days":{"threshold":"member_report_days"}}),
        ),
        (
            "asset_value",
            "Asset value",
            "Estimated asset value, using average prices, at or above an amount. Skipped when the character has no asset rows.",
            json!({"type":"asset_value","min_isk":{"value":1000000000}}),
        ),
        (
            "character_age",
            "Character age",
            "Age from the stored birthday. Skipped when no birthday is stored.",
            json!({"type":"character_age","compare":"younger_than","days":{"value":90}}),
        ),
        (
            "skill_points",
            "Skill points",
            "Total skill points. Skipped when skills are not stored.",
            json!({"type":"skill_points","compare":"below","points":{"value":5000000}}),
        ),
        (
            "watched_contact",
            "Watched contact",
            "A watched contact. min_characters is how many of the account's characters watch the same contact.",
            json!({"type":"watched_contact","min_characters":1}),
        ),
        (
            "killmail",
            "Killmail",
            "A killmail where this character is the victim, an attacker, or either, and another party matches.",
            json!({"type":"killmail","role":"either","party":"hostile","within_days":{"value":90}}),
        ),
    ]
}

/// A fixed instant for tests. Not "now", so age math stays still.
#[cfg(test)]
pub fn sample_now() -> chrono::DateTime<chrono::Utc> {
    use chrono::{DateTime, Utc};
    DateTime::parse_from_rfc3339("2026-06-01T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(logic: Value) -> Value {
        json!({
            "name": "Demo rule",
            "description": "A generic check.",
            "severity": "medium",
            "scope": "both",
            "enabled": false,
            "logic": logic
        })
    }

    #[test]
    fn every_condition_example_parses_and_roundtrips() {
        let catalog = catalog();
        let types = catalog["types"].as_array().unwrap();
        assert_eq!(types.len(), 13);
        for item in types {
            let example = &item["example"];
            let body = parse_rule(&rule(json!({"op":"and","conditions":[example]}))).unwrap();
            let again = parse_rule(&body.to_json()).unwrap();
            assert_eq!(body, again, "{}", item["type"]);
            assert_eq!(item["type"], example["type"]);
        }
    }

    #[test]
    fn unknown_type_extra_field_and_range_are_rejected() {
        let bad_type = rule(json!({"op":"and","conditions":[{"type":"regex_name","pattern":"a"}]}));
        assert!(
            parse_rule(&bad_type)
                .unwrap_err()
                .contains("Unknown condition type")
        );
        let extra = rule(json!({"op":"and","conditions":[{
            "type":"corp_hop","max_days":{"value":30},"min_hops":2,"note":"nope"
        }]}));
        assert!(
            parse_rule(&extra)
                .unwrap_err()
                .contains("Unknown field note")
        );
        let range = rule(json!({"op":"and","conditions":[{
            "type":"character_age","compare":"younger_than","days":{"value":999999}
        }]}));
        assert!(parse_rule(&range).unwrap_err().contains("between"));
        let standing = rule(json!({"op":"and","conditions":[{
            "type":"standing","compare":"at_or_below","value":{"value":11},"contact_type":"any"
        }]}));
        assert!(parse_rule(&standing).unwrap_err().contains("between"));
        let unknown_threshold = rule(json!({"op":"and","conditions":[{
            "type":"isk_transfer","direction":"to","party":"hostile",
            "min_isk":{"threshold":"not_a_threshold"},"within_days":{"value":30}
        }]}));
        assert!(
            parse_rule(&unknown_threshold)
                .unwrap_err()
                .contains("Unknown threshold")
        );
        let both = rule(json!({"op":"and","conditions":[{
            "type":"asset_value","min_isk":{"value":1,"threshold":"isk_medium_amount"}
        }]}));
        assert!(parse_rule(&both).unwrap_err().contains("not both"));
    }

    #[test]
    fn grouping_is_one_level_and_a_bad_rule_rejects_the_pack() {
        let nested = rule(json!({
            "op": "and",
            "conditions": [{
                "op": "or",
                "conditions": [{
                    "op": "and",
                    "conditions": [{"type":"membership","list":"hostile","kind":"either"}]
                }]
            }]
        }));
        assert!(
            parse_rule(&nested)
                .unwrap_err()
                .contains("group conditions once")
        );
        let ok = rule(json!({
            "op": "and",
            "conditions": [
                {"type":"membership","list":"hostile","kind":"corporation"},
                {"op":"or","conditions":[
                    {"type":"character_age","compare":"younger_than","days":{"value":30}},
                    {"type":"skill_points","compare":"below","points":{"value":1000000}}
                ]}
            ]
        }));
        assert!(parse_rule(&ok).is_ok());

        let pack = json!({
            "schema": 1,
            "pack": {"key":"demo","name":"Demo pack","description":"","version":1},
            "rules": [
                {
                    "key": "good",
                    "name": "Good",
                    "description": "",
                    "severity": "low",
                    "scope": "applicant",
                    "enabled": false,
                    "logic": {"op":"and","conditions":[{"type":"membership","list":"blacklist","kind":"either"}]}
                },
                {
                    "key": "bad",
                    "name": "Bad",
                    "description": "",
                    "severity": "low",
                    "scope": "both",
                    "enabled": true,
                    "logic": {"op":"and","conditions":[{"type":"not_a_real_check"}]}
                }
            ]
        });
        let err = parse_pack(&pack).unwrap_err();
        assert!(err.contains("Unknown condition type"), "{err}");
        assert!(err.contains("bad"), "{err}");
    }

    #[test]
    fn pack_schema_and_keys_are_strict() {
        let mut pack = json!({
            "schema": 2,
            "pack": {"key":"demo","name":"Demo","description":"","version":1},
            "rules": []
        });
        assert!(
            parse_pack(&pack)
                .unwrap_err()
                .contains("Unsupported pack schema")
        );
        pack["schema"] = json!(1);
        pack["rules"] = json!([{
            "key": "Demo",
            "name": "X",
            "description": "",
            "severity": "low",
            "scope": "both",
            "enabled": false,
            "logic": {"op":"and","conditions":[{"type":"membership","list":"hostile","kind":"either"}]}
        }]);
        assert!(parse_pack(&pack).unwrap_err().contains("key"));
        pack["surprise"] = json!(true);
        assert!(
            parse_pack(&pack)
                .unwrap_err()
                .contains("Unknown field surprise")
        );
    }

    #[test]
    fn same_corporation_is_only_a_killmail_party() {
        let isk = rule(json!({"op":"and","conditions":[{
            "type":"isk_transfer","direction":"to","party":"same_corporation",
            "min_isk":{"value":1},"within_days":{"value":1}
        }]}));
        assert!(parse_rule(&isk).unwrap_err().contains("killmail"));
        let kill = rule(json!({"op":"and","conditions":[{
            "type":"killmail","role":"attacker","party":"same_corporation","within_days":{"value":30}
        }]}));
        assert!(parse_rule(&kill).is_ok());
    }

    #[test]
    fn categories_follow_the_data_a_condition_reads() {
        let body = parse_rule(&rule(json!({
            "op":"or",
            "conditions":[
                {"type":"isk_transfer","direction":"either","party":"any_player","min_isk":{"value":1},"within_days":{"value":7}},
                {"op":"and","conditions":[
                    {"type":"character_age","compare":"older_than","days":{"value":365}},
                    {"type":"mail_with","direction":"from","party":"hostile","within_days":{"value":14}}
                ]}
            ]
        })))
        .unwrap();
        let cats = data_categories(&body.logic);
        assert!(cats.contains(&"wallet"));
        assert!(cats.contains(&"mail"));
        assert!(!cats.iter().any(|c| c.is_empty()));
        assert_eq!(Severity::High.score(), 80);
        assert!(Scope::Applicant.applies(true));
        assert!(!Scope::Member.applies(true));
        let id = Uuid::nil();
        assert_eq!(rule_id_from_check(&check_name(id)), Some(id));
        assert!(rule_id_from_check("hostile_mail").is_none());
    }
}
