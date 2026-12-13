// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Evaluate a parsed rule against facts already loaded from the database.
//! No user code, no regular expressions, and no ESI calls.

use chrono::{DateTime, Utc};
use serde_json::Value;

use super::schema::{
    AgeCompare, Condition, ContactKind, ContractDirection, EntityKind, KillRole, Logic,
    MailDirection, MembershipList, Node, NumberSpec, Op, Party, PartyName, SkillCompare,
    StandingCompare, TransferDirection,
};
use crate::reporter::{self, is_player_character};

const KEEP_IDS: usize = 10;

#[derive(Clone, Debug, Default)]
pub struct Transfer {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub amount: f64,
    pub party_id: i64,
}

#[derive(Clone, Debug, Default)]
pub struct MailRow {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub from_id: Option<i64>,
    pub recipient_ids: Vec<i64>,
}

#[derive(Clone, Debug)]
pub struct Stay {
    pub corporation_id: i64,
    pub alliance_id: Option<i64>,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct ContactRow {
    pub contact_id: i64,
    pub contact_type: String,
    pub standing: f64,
}

#[derive(Clone, Debug)]
pub struct ContractRow {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub issuer_id: i64,
    pub assignee_id: Option<i64>,
    pub acceptor_id: Option<i64>,
    pub amount: f64,
}

#[derive(Clone, Debug)]
pub struct KillParty {
    pub character_id: Option<i64>,
    pub corporation_id: Option<i64>,
    pub alliance_id: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct KillRow {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub victim_id: Option<i64>,
    pub victim_corp: Option<i64>,
    pub victim_alliance: Option<i64>,
    pub attacker_ids: Vec<i64>,
    pub attackers: Vec<KillParty>,
}

#[derive(Clone, Debug)]
pub struct Watched {
    pub contact_id: i64,
    pub watchers: usize,
}

/// One character's rows, already capped by the loader.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub character_id: i64,
    pub corporation_id: i64,
    pub alliance_id: Option<i64>,
    pub transfers: Vec<Transfer>,
    pub mails: Vec<MailRow>,
    pub stays: Vec<Stay>,
    pub contacts: Vec<ContactRow>,
    pub contracts: Vec<ContractRow>,
    pub has_contracts: bool,
    pub kills: Vec<KillRow>,
    pub has_assets: bool,
    pub asset_isk: Option<f64>,
    pub age_days: Option<f64>,
    pub skill_points: Option<f64>,
    /// Characters on this account in the same corporation, including this one.
    pub corp_mates: usize,
    /// Same count when the corporation is not a home corporation, otherwise 0.
    pub outside_mates: usize,
    pub watched: Vec<Watched>,
    pub truncated: bool,
}

pub trait Parties: Send + Sync {
    fn hostile(&self, id: i64) -> bool;
    fn friendly(&self, id: i64) -> bool;
    fn blacklist(&self, id: i64) -> bool;
    fn home(&self, id: i64) -> bool;
}

#[derive(Clone, Debug)]
pub struct Step {
    pub label: String,
    pub matched: bool,
    pub detail: String,
    pub note: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Outcome {
    pub matched: bool,
    pub detail: String,
    pub notes: Vec<String>,
    pub subject_id: Option<i64>,
    pub amount: Option<f64>,
    pub count: usize,
    pub source_ids: Vec<i64>,
    pub window: (Option<DateTime<Utc>>, Option<DateTime<Utc>>),
    pub steps: Vec<Step>,
}

pub fn evaluate(
    logic: &Logic,
    facts: &Facts,
    parties: &dyn Parties,
    config: &reporter::Config,
    now: DateTime<Utc>,
) -> Outcome {
    eval_logic(logic, facts, parties, config, now)
}

fn eval_logic(
    logic: &Logic,
    facts: &Facts,
    parties: &dyn Parties,
    config: &reporter::Config,
    now: DateTime<Utc>,
) -> Outcome {
    let parts: Vec<Outcome> = logic
        .conditions
        .iter()
        .map(|n| eval_node(n, facts, parties, config, now))
        .collect();
    combine(logic.op, &parts)
}

fn eval_node(
    node: &Node,
    facts: &Facts,
    parties: &dyn Parties,
    config: &reporter::Config,
    now: DateTime<Utc>,
) -> Outcome {
    match node {
        Node::Group(g) => {
            let mut out = eval_logic(g, facts, parties, config, now);
            let label = match g.op {
                Op::And => "all of",
                Op::Or => "any of",
            };
            out.steps.insert(
                0,
                Step {
                    label: label.into(),
                    matched: out.matched,
                    detail: out.detail.clone(),
                    note: None,
                },
            );
            out
        }
        Node::Leaf(c) => eval_condition(c, facts, parties, config, now),
    }
}

fn combine(op: Op, parts: &[Outcome]) -> Outcome {
    let matched = match op {
        Op::And => parts.iter().all(|p| p.matched),
        Op::Or => parts.iter().any(|p| p.matched),
    };
    let shown: Vec<&Outcome> = match op {
        Op::And => parts.iter().collect(),
        Op::Or => {
            let hits: Vec<&Outcome> = parts.iter().filter(|p| p.matched).collect();
            if hits.is_empty() {
                parts.iter().collect()
            } else {
                hits
            }
        }
    };
    let detail = shown
        .iter()
        .map(|p| p.detail.as_str())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("; ");
    let mut notes = Vec::new();
    let mut source_ids = Vec::new();
    let mut amount = 0.0;
    let mut amount_some = false;
    let mut count = 0;
    let mut start = None;
    let mut end = None;
    let mut subject_id = None;
    let mut steps = Vec::new();
    for part in shown {
        notes.extend(part.notes.iter().cloned());
        for id in &part.source_ids {
            if source_ids.len() < KEEP_IDS && !source_ids.contains(id) {
                source_ids.push(*id);
            }
        }
        if let Some(a) = part.amount {
            amount += a;
            amount_some = true;
        }
        count += part.count;
        if let Some(t) = part.window.0
            && start.is_none_or(|s| t < s)
        {
            start = Some(t);
        }
        if let Some(t) = part.window.1
            && end.is_none_or(|e| t > e)
        {
            end = Some(t);
        }
        if subject_id.is_none() {
            subject_id = part.subject_id;
        }
        steps.extend(part.steps.iter().cloned());
    }
    Outcome {
        matched,
        detail,
        notes,
        subject_id,
        amount: amount_some.then_some(amount),
        count,
        source_ids,
        window: (start, end),
        steps,
    }
}

fn eval_condition(
    cond: &Condition,
    facts: &Facts,
    parties: &dyn Parties,
    config: &reporter::Config,
    now: DateTime<Utc>,
) -> Outcome {
    let (matched, detail, note, subject, amount, count, ids, window) = match cond {
        Condition::IskTransfer {
            direction,
            party,
            min_isk,
            within_days,
        } => isk(
            facts,
            parties,
            *direction,
            party,
            min_isk,
            within_days,
            config,
            now,
        ),
        Condition::MailWith {
            direction,
            party,
            within_days,
        } => mail(facts, parties, *direction, party, within_days, config, now),
        Condition::CorpHop { max_days, min_hops } => hops(facts, max_days, *min_hops, config),
        Condition::ListedTenure {
            party,
            kind,
            min_days,
        } => tenure(facts, parties, party, *kind, min_days, config, now),
        Condition::Standing {
            compare,
            value,
            contact_type,
            party,
        } => standing(
            facts,
            parties,
            *compare,
            value,
            *contact_type,
            party.as_ref(),
            config,
        ),
        Condition::CorpCluster {
            min_characters,
            outside_only,
        } => cluster(facts, min_characters, *outside_only, config),
        Condition::Membership { list, kind } => membership(facts, parties, *list, *kind),
        Condition::Contract {
            direction,
            party,
            min_isk,
            within_days,
        } => contract(
            facts,
            parties,
            *direction,
            party,
            min_isk,
            within_days,
            config,
            now,
        ),
        Condition::AssetValue { min_isk } => assets(facts, min_isk, config),
        Condition::CharacterAge { compare, days } => age(facts, *compare, days, config),
        Condition::SkillPoints { compare, points } => skills(facts, *compare, points, config),
        Condition::WatchedContact {
            min_characters,
            party,
        } => watched(facts, parties, *min_characters, party.as_ref()),
        Condition::Killmail {
            role,
            party,
            within_days,
        } => kills(facts, parties, *role, party, within_days, config, now),
    };
    let label = cond.type_name().to_string();
    Outcome {
        matched,
        detail: detail.clone(),
        notes: note.clone().into_iter().collect(),
        subject_id: subject,
        amount,
        count,
        source_ids: ids,
        window,
        steps: vec![Step {
            label,
            matched,
            detail,
            note,
        }],
    }
}

#[allow(clippy::too_many_arguments)]
fn isk(
    facts: &Facts,
    parties: &dyn Parties,
    direction: TransferDirection,
    party: &Party,
    min_isk: &NumberSpec,
    within_days: &NumberSpec,
    config: &reporter::Config,
    now: DateTime<Utc>,
) -> Hit {
    let min = min_isk.resolve(config);
    let since = since(within_days.resolve(config), now);
    let rows: Vec<&Transfer> = facts
        .transfers
        .iter()
        .filter(|t| t.at >= since && direction_ok(direction, t.amount) && t.amount.abs() >= min)
        .filter(|t| t.party_id != facts.character_id && party_ok(party, t.party_id, parties))
        .collect();
    let amount = rows.iter().map(|t| t.amount.abs()).sum();
    hit_rows(
        !rows.is_empty(),
        format!("{} transfers, {} ISK", rows.len(), isk_text(amount)),
        None,
        rows.first().map(|t| t.party_id),
        Some(amount),
        rows.len(),
        rows.iter().map(|t| t.id),
        window_of(rows.iter().map(|t| t.at)),
    )
}

fn direction_ok(direction: TransferDirection, amount: f64) -> bool {
    match direction {
        TransferDirection::To => amount < 0.0,
        TransferDirection::From => amount > 0.0,
        TransferDirection::Either => amount != 0.0,
    }
}

fn mail(
    facts: &Facts,
    parties: &dyn Parties,
    direction: MailDirection,
    party: &Party,
    within_days: &NumberSpec,
    config: &reporter::Config,
    now: DateTime<Utc>,
) -> Hit {
    let since = since(within_days.resolve(config), now);
    let rows: Vec<&MailRow> = facts
        .mails
        .iter()
        .filter(|m| m.at >= since && mail_party(facts, m, direction, party, parties))
        .collect();
    let subject = rows
        .iter()
        .find_map(|m| mail_subject(facts, m, direction, party, parties));
    hit_rows(
        !rows.is_empty(),
        format!("{} mails", rows.len()),
        None,
        subject,
        None,
        rows.len(),
        rows.iter().map(|m| m.id),
        window_of(rows.iter().map(|m| m.at)),
    )
}

fn mail_party(
    facts: &Facts,
    mail: &MailRow,
    direction: MailDirection,
    party: &Party,
    parties: &dyn Parties,
) -> bool {
    let from_ok = mail
        .from_id
        .is_some_and(|id| id != facts.character_id && party_ok(party, id, parties));
    let to_ok = mail
        .recipient_ids
        .iter()
        .any(|id| *id != facts.character_id && party_ok(party, *id, parties));
    match direction {
        MailDirection::From => from_ok,
        MailDirection::To => to_ok,
        MailDirection::Either => from_ok || to_ok,
    }
}

fn mail_subject(
    facts: &Facts,
    mail: &MailRow,
    direction: MailDirection,
    party: &Party,
    parties: &dyn Parties,
) -> Option<i64> {
    let from = mail
        .from_id
        .filter(|id| *id != facts.character_id && party_ok(party, *id, parties));
    let to = mail
        .recipient_ids
        .iter()
        .copied()
        .find(|id| *id != facts.character_id && party_ok(party, *id, parties));
    match direction {
        MailDirection::From => from,
        MailDirection::To => to,
        MailDirection::Either => from.or(to),
    }
}

fn hops(facts: &Facts, max_days: &NumberSpec, min_hops: u16, config: &reporter::Config) -> Hit {
    let max = max_days.resolve(config);
    let short: Vec<&Stay> = facts.stays.iter().filter(|s| stay_days(s) < max).collect();
    hit_rows(
        short.len() >= min_hops as usize,
        format!("{} stays under {} days", short.len(), trim_num(max)),
        None,
        short.first().map(|s| s.corporation_id),
        None,
        short.len(),
        short.iter().map(|s| s.corporation_id),
        window_of(short.iter().map(|s| s.start)),
    )
}

fn tenure(
    facts: &Facts,
    parties: &dyn Parties,
    party: &Party,
    kind: EntityKind,
    min_days: &NumberSpec,
    config: &reporter::Config,
    _now: DateTime<Utc>,
) -> Hit {
    let min = min_days.resolve(config);
    let mut days = 0.0;
    let mut ids = Vec::new();
    for stay in &facts.stays {
        let corp_hit = matches!(kind, EntityKind::Corporation | EntityKind::Either)
            && party_ok(party, stay.corporation_id, parties);
        let ally_hit = matches!(kind, EntityKind::Alliance | EntityKind::Either)
            && stay
                .alliance_id
                .is_some_and(|id| party_ok(party, id, parties));
        if corp_hit || ally_hit {
            days += stay_days(stay);
            if let Some(id) = if ally_hit {
                stay.alliance_id
            } else {
                Some(stay.corporation_id)
            } && ids.len() < KEEP_IDS
                && !ids.contains(&id)
            {
                ids.push(id);
            }
        }
    }
    hit_rows(
        days >= min,
        format!("{:.1} days in listed groups", days),
        None,
        ids.first().copied(),
        None,
        ids.len(),
        ids.into_iter(),
        (None, None),
    )
}

fn standing(
    facts: &Facts,
    parties: &dyn Parties,
    compare: StandingCompare,
    value: &NumberSpec,
    contact_type: ContactKind,
    party: Option<&Party>,
    config: &reporter::Config,
) -> Hit {
    let line = value.resolve(config);
    let rows: Vec<&ContactRow> = facts
        .contacts
        .iter()
        .filter(|c| kind_ok(contact_type, &c.contact_type))
        .filter(|c| match compare {
            StandingCompare::AtOrBelow => c.standing <= line,
            StandingCompare::AtOrAbove => c.standing >= line,
        })
        .filter(|c| party.is_none_or(|p| party_ok(p, c.contact_id, parties)))
        .collect();
    hit_rows(
        !rows.is_empty(),
        format!("{} contacts", rows.len()),
        None,
        rows.first().map(|c| c.contact_id),
        rows.first().map(|c| c.standing),
        rows.len(),
        rows.iter().map(|c| c.contact_id),
        (None, None),
    )
}

fn cluster(
    facts: &Facts,
    min_characters: &NumberSpec,
    outside_only: bool,
    config: &reporter::Config,
) -> Hit {
    let min = min_characters.resolve(config);
    let n = if outside_only {
        facts.outside_mates
    } else {
        facts.corp_mates
    };
    hit_rows(
        n as f64 >= min && n > 0,
        format!("{n} characters in one corporation"),
        None,
        Some(facts.corporation_id).filter(|id| *id > 0),
        None,
        n,
        std::iter::once(facts.corporation_id).filter(|id| *id > 0),
        (None, None),
    )
}

fn membership(facts: &Facts, parties: &dyn Parties, list: MembershipList, kind: EntityKind) -> Hit {
    let corp = facts.corporation_id;
    let ally = facts.alliance_id;
    let listed = |id: i64| match list {
        MembershipList::Hostile => parties.hostile(id),
        MembershipList::Blacklist => parties.blacklist(id),
        MembershipList::Either => parties.hostile(id) || parties.blacklist(id),
    };
    let corp_hit =
        corp > 0 && matches!(kind, EntityKind::Corporation | EntityKind::Either) && listed(corp);
    let ally_hit = ally
        .is_some_and(|id| matches!(kind, EntityKind::Alliance | EntityKind::Either) && listed(id));
    let subject = if ally_hit {
        ally
    } else if corp_hit {
        Some(corp)
    } else {
        None
    };
    hit_rows(
        corp_hit || ally_hit,
        if corp_hit || ally_hit {
            "Current group is listed".into()
        } else {
            "Current group is not listed".into()
        },
        None,
        subject,
        None,
        usize::from(corp_hit || ally_hit),
        subject.into_iter(),
        (None, None),
    )
}

#[allow(clippy::too_many_arguments)]
fn contract(
    facts: &Facts,
    parties: &dyn Parties,
    direction: ContractDirection,
    party: &Party,
    min_isk: &NumberSpec,
    within_days: &NumberSpec,
    config: &reporter::Config,
    now: DateTime<Utc>,
) -> Hit {
    if !facts.has_contracts {
        return hit_rows(
            false,
            "No contract rows".into(),
            Some("No contract rows for this character.".into()),
            None,
            None,
            0,
            std::iter::empty(),
            (None, None),
        );
    }
    let min = min_isk.resolve(config);
    let since = since(within_days.resolve(config), now);
    let rows: Vec<&ContractRow> = facts
        .contracts
        .iter()
        .filter(|c| c.at >= since && c.amount >= min)
        .filter(|c| contract_party(facts, c, direction, party, parties))
        .collect();
    let amount = rows.iter().map(|c| c.amount).sum();
    hit_rows(
        !rows.is_empty(),
        format!("{} contracts, {} ISK", rows.len(), isk_text(amount)),
        None,
        rows.first()
            .and_then(|c| contract_subject(facts, c, direction)),
        Some(amount),
        rows.len(),
        rows.iter().map(|c| c.id),
        window_of(rows.iter().map(|c| c.at)),
    )
}

fn contract_party(
    facts: &Facts,
    row: &ContractRow,
    direction: ContractDirection,
    party: &Party,
    parties: &dyn Parties,
) -> bool {
    let issued = row.issuer_id == facts.character_id;
    let received =
        row.assignee_id == Some(facts.character_id) || row.acceptor_id == Some(facts.character_id);
    let counter = contract_subject(facts, row, direction);
    let side_ok = match direction {
        ContractDirection::Issued => issued,
        ContractDirection::Received => received,
        ContractDirection::Either => issued || received,
    };
    side_ok && counter.is_some_and(|id| party_ok(party, id, parties))
}

fn contract_subject(facts: &Facts, row: &ContractRow, direction: ContractDirection) -> Option<i64> {
    let other = if row.issuer_id == facts.character_id {
        row.assignee_id.or(row.acceptor_id)
    } else {
        Some(row.issuer_id)
    };
    match direction {
        ContractDirection::Issued if row.issuer_id != facts.character_id => None,
        ContractDirection::Received
            if row.assignee_id != Some(facts.character_id)
                && row.acceptor_id != Some(facts.character_id) =>
        {
            None
        }
        _ => other.filter(|id| *id != facts.character_id),
    }
}

fn assets(facts: &Facts, min_isk: &NumberSpec, config: &reporter::Config) -> Hit {
    if !facts.has_assets {
        return hit_rows(
            false,
            "No asset rows".into(),
            Some("No asset rows for this character.".into()),
            None,
            None,
            0,
            std::iter::empty(),
            (None, None),
        );
    }
    let min = min_isk.resolve(config);
    let value = facts.asset_isk.unwrap_or(0.0);
    hit_rows(
        value >= min,
        format!("{} ISK of assets", isk_text(value)),
        None,
        None,
        Some(value),
        1,
        std::iter::empty(),
        (None, None),
    )
}

fn age(facts: &Facts, compare: AgeCompare, days: &NumberSpec, config: &reporter::Config) -> Hit {
    let Some(age) = facts.age_days else {
        return hit_rows(
            false,
            "No birthday stored".into(),
            Some("No birthday is stored for this character.".into()),
            None,
            None,
            0,
            std::iter::empty(),
            (None, None),
        );
    };
    let line = days.resolve(config);
    let matched = match compare {
        AgeCompare::YoungerThan => age < line,
        AgeCompare::OlderThan => age > line,
    };
    hit_rows(
        matched,
        format!("{:.0} days old", age),
        None,
        None,
        Some(age),
        1,
        std::iter::empty(),
        (None, None),
    )
}

fn skills(
    facts: &Facts,
    compare: SkillCompare,
    points: &NumberSpec,
    config: &reporter::Config,
) -> Hit {
    let Some(sp) = facts.skill_points else {
        return hit_rows(
            false,
            "No skill points stored".into(),
            Some("No skill points are stored for this character.".into()),
            None,
            None,
            0,
            std::iter::empty(),
            (None, None),
        );
    };
    let line = points.resolve(config);
    let matched = match compare {
        SkillCompare::Below => sp < line,
        SkillCompare::AtOrAbove => sp >= line,
    };
    hit_rows(
        matched,
        format!("{sp:.0} skill points"),
        None,
        None,
        Some(sp),
        1,
        std::iter::empty(),
        (None, None),
    )
}

fn watched(
    facts: &Facts,
    parties: &dyn Parties,
    min_characters: u16,
    party: Option<&Party>,
) -> Hit {
    let rows: Vec<&Watched> = facts
        .watched
        .iter()
        .filter(|w| w.watchers >= min_characters as usize)
        .filter(|w| party.is_none_or(|p| party_ok(p, w.contact_id, parties)))
        .collect();
    hit_rows(
        !rows.is_empty(),
        format!("{} watched contacts", rows.len()),
        None,
        rows.first().map(|w| w.contact_id),
        None,
        rows.len(),
        rows.iter().map(|w| w.contact_id),
        (None, None),
    )
}

fn kills(
    facts: &Facts,
    parties: &dyn Parties,
    role: KillRole,
    party: &Party,
    within_days: &NumberSpec,
    config: &reporter::Config,
    now: DateTime<Utc>,
) -> Hit {
    let since = since(within_days.resolve(config), now);
    let rows: Vec<&KillRow> = facts
        .kills
        .iter()
        .filter(|k| {
            k.at >= since && kill_role(facts, k, role) && kill_party(facts, k, party, parties)
        })
        .collect();
    hit_rows(
        !rows.is_empty(),
        format!("{} killmails", rows.len()),
        None,
        rows.first()
            .and_then(|k| kill_subject(facts, k, party, parties)),
        None,
        rows.len(),
        rows.iter().map(|k| k.id),
        window_of(rows.iter().map(|k| k.at)),
    )
}

fn kill_role(facts: &Facts, kill: &KillRow, role: KillRole) -> bool {
    let victim = kill.victim_id == Some(facts.character_id);
    let attacker = kill.attacker_ids.contains(&facts.character_id);
    match role {
        KillRole::Victim => victim,
        KillRole::Attacker => attacker,
        KillRole::Either => victim || attacker,
    }
}

fn kill_party(facts: &Facts, kill: &KillRow, party: &Party, parties: &dyn Parties) -> bool {
    kill_subject(facts, kill, party, parties).is_some()
}

fn kill_subject(
    facts: &Facts,
    kill: &KillRow,
    party: &Party,
    parties: &dyn Parties,
) -> Option<i64> {
    if let Party::Name(PartyName::SameCorporation) = party {
        let corp = facts.corporation_id;
        if corp <= 0 {
            return None;
        }
        let victim_same =
            kill.victim_corp == Some(corp) && kill.victim_id != Some(facts.character_id);
        let attacker_same = kill
            .attackers
            .iter()
            .any(|a| a.corporation_id == Some(corp) && a.character_id != Some(facts.character_id));
        return victim_same
            .then_some(kill.victim_id)
            .flatten()
            .or_else(|| attacker_same.then_some(corp));
    }
    let mut ids = Vec::new();
    if kill.victim_id != Some(facts.character_id) {
        ids.extend(kill.victim_id);
        ids.extend(kill.victim_corp);
        ids.extend(kill.victim_alliance);
    }
    for attacker in &kill.attackers {
        if attacker.character_id == Some(facts.character_id) {
            continue;
        }
        ids.extend(attacker.character_id);
        ids.extend(attacker.corporation_id);
        ids.extend(attacker.alliance_id);
    }
    ids.into_iter().find(|id| party_ok(party, *id, parties))
}

fn party_ok(party: &Party, id: i64, parties: &dyn Parties) -> bool {
    match party {
        Party::Name(PartyName::Hostile) => parties.hostile(id),
        Party::Name(PartyName::Friendly) => parties.friendly(id),
        Party::Name(PartyName::Blacklist) => parties.blacklist(id),
        Party::Name(PartyName::AnyPlayer) => is_player_character(id, None),
        Party::Name(PartyName::SameCorporation) => false,
        Party::Ids { ids } => ids.contains(&id),
    }
}

fn kind_ok(kind: ContactKind, stored: &str) -> bool {
    match kind {
        ContactKind::Any => true,
        ContactKind::Character => stored == "character",
        ContactKind::Corporation => stored == "corporation",
        ContactKind::Alliance => stored == "alliance",
    }
}

fn stay_days(stay: &Stay) -> f64 {
    (stay.end - stay.start).num_seconds().max(0) as f64 / 86_400.0
}

fn since(days: f64, now: DateTime<Utc>) -> DateTime<Utc> {
    now - chrono::Duration::seconds((days * 86_400.0) as i64)
}

fn window_of(
    times: impl Iterator<Item = DateTime<Utc>>,
) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>) {
    let mut start = None;
    let mut end = None;
    for t in times {
        if start.is_none_or(|s| t < s) {
            start = Some(t);
        }
        if end.is_none_or(|e| t > e) {
            end = Some(t);
        }
    }
    (start, end)
}

type Hit = (
    bool,
    String,
    Option<String>,
    Option<i64>,
    Option<f64>,
    usize,
    Vec<i64>,
    (Option<DateTime<Utc>>, Option<DateTime<Utc>>),
);

#[allow(clippy::too_many_arguments)]
fn hit_rows(
    matched: bool,
    detail: String,
    note: Option<String>,
    subject: Option<i64>,
    amount: Option<f64>,
    count: usize,
    ids: impl Iterator<Item = i64>,
    window: (Option<DateTime<Utc>>, Option<DateTime<Utc>>),
) -> Hit {
    let mut source_ids = Vec::new();
    for id in ids {
        if source_ids.len() >= KEEP_IDS {
            break;
        }
        if !source_ids.contains(&id) {
            source_ids.push(id);
        }
    }
    (
        matched, detail, note, subject, amount, count, source_ids, window,
    )
}

fn isk_text(value: f64) -> String {
    let v = value.abs();
    if v >= 1e12 {
        format!("{:.2}T", v / 1e12)
    } else if v >= 1e9 {
        format!("{:.2}B", v / 1e9)
    } else if v >= 1e6 {
        format!("{:.2}M", v / 1e6)
    } else {
        format!("{v:.0}")
    }
}

fn trim_num(n: f64) -> String {
    if n.fract() == 0.0 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// Names and categories the loader may attach. The evaluator itself never calls ESI.
pub fn subject_label(names: &[(i64, String)], id: Option<i64>) -> String {
    let Some(id) = id else {
        return String::new();
    };
    names
        .iter()
        .find(|(i, _)| *i == id)
        .map(|(_, n)| n.clone())
        .unwrap_or_else(|| id.to_string())
}

pub fn truncated_note(facts: &Facts) -> Option<String> {
    facts
        .truncated
        .then(|| "Only the latest 500 rows of each table were checked.".into())
}

/// Silence a value import some callers use when building evidence JSON.
pub fn evidence_summary(detail: &str) -> Value {
    serde_json::json!({ "summary": detail })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reporter::rules::schema::{parse_rule, sample_now};
    use chrono::Duration;
    use serde_json::json;
    use std::collections::BTreeSet;

    struct Lists {
        hostile: BTreeSet<i64>,
        friendly: BTreeSet<i64>,
        blacklist: BTreeSet<i64>,
        home: BTreeSet<i64>,
    }

    impl Parties for Lists {
        fn hostile(&self, id: i64) -> bool {
            self.hostile.contains(&id)
        }
        fn friendly(&self, id: i64) -> bool {
            self.friendly.contains(&id)
        }
        fn blacklist(&self, id: i64) -> bool {
            self.blacklist.contains(&id)
        }
        fn home(&self, id: i64) -> bool {
            self.home.contains(&id)
        }
    }

    fn lists() -> Lists {
        Lists {
            hostile: BTreeSet::from([9001, 9100]),
            friendly: BTreeSet::from([9003]),
            blacklist: BTreeSet::from([9002]),
            home: BTreeSet::from([98_000_001]),
        }
    }

    fn facts() -> Facts {
        Facts {
            character_id: 2_111_111_111,
            corporation_id: 98_111_111,
            ..Facts::default()
        }
    }

    fn at(days_ago: i64) -> DateTime<Utc> {
        sample_now() - Duration::days(days_ago)
    }

    fn run(logic: serde_json::Value, facts: &Facts) -> Outcome {
        let body = parse_rule(&json!({
            "name": "T",
            "description": "",
            "severity": "low",
            "scope": "both",
            "enabled": true,
            "logic": logic
        }))
        .unwrap();
        evaluate(
            &body.logic,
            facts,
            &lists(),
            &reporter::Config::default(),
            sample_now(),
        )
    }

    fn leaf(cond: serde_json::Value) -> serde_json::Value {
        json!({"op":"and","conditions":[cond]})
    }

    #[test]
    fn isk_transfer_direction_party_and_amount() {
        let mut f = facts();
        f.transfers = vec![
            Transfer {
                id: 1,
                at: at(2),
                amount: -2_000_000_000.0,
                party_id: 9001,
            },
            Transfer {
                id: 2,
                at: at(3),
                amount: 50.0,
                party_id: 9001,
            },
            Transfer {
                id: 3,
                at: at(1),
                amount: -2_000_000_000.0,
                party_id: 42,
            },
            Transfer {
                id: 4,
                at: at(400),
                amount: -9_000_000_000.0,
                party_id: 9001,
            },
        ];
        let hit = run(
            leaf(json!({
                "type":"isk_transfer","direction":"to","party":"hostile",
                "min_isk":{"value":1_000_000_000},"within_days":{"value":30}
            })),
            &f,
        );
        assert!(hit.matched);
        assert_eq!(hit.source_ids, vec![1]);
        assert_eq!(hit.subject_id, Some(9001));

        let miss = run(
            leaf(json!({
                "type":"isk_transfer","direction":"from","party":"hostile",
                "min_isk":{"value":1_000_000_000},"within_days":{"value":30}
            })),
            &f,
        );
        assert!(
            !miss.matched,
            "a small incoming transfer is under the amount"
        );

        let ids = run(
            leaf(json!({
                "type":"isk_transfer","direction":"either","party":{"ids":[42]},
                "min_isk":{"value":1},"within_days":{"value":30}
            })),
            &f,
        );
        assert!(ids.matched);
        assert_eq!(ids.subject_id, Some(42));
    }

    #[test]
    fn mail_with_hostile_and_not_self() {
        let mut f = facts();
        f.mails = vec![MailRow {
            id: 7,
            at: at(1),
            from_id: Some(9001),
            recipient_ids: vec![f.character_id],
        }];
        assert!(run(leaf(json!({
            "type":"mail_with","direction":"from","party":"hostile","within_days":{"value":90}
        })), &f).matched);
        assert!(!run(leaf(json!({
            "type":"mail_with","direction":"from","party":"friendly","within_days":{"value":90}
        })), &f).matched);
        f.mails[0].from_id = Some(f.character_id);
        f.mails[0].recipient_ids = vec![9001];
        assert!(
            run(
                leaf(json!({
                    "type":"mail_with","direction":"to","party":"hostile","within_days":{"value":90}
                })),
                &f
            )
            .matched
        );
    }

    #[test]
    fn corp_hops_count_short_stays() {
        let mut f = facts();
        f.stays = vec![
            Stay {
                corporation_id: 1,
                alliance_id: None,
                start: at(80),
                end: at(70),
            },
            Stay {
                corporation_id: 2,
                alliance_id: None,
                start: at(70),
                end: at(10),
            },
            Stay {
                corporation_id: 3,
                alliance_id: None,
                start: at(10),
                end: at(0),
            },
        ];
        assert!(
            run(
                leaf(json!({"type":"corp_hop","max_days":{"value":30},"min_hops":2})),
                &f
            )
            .matched
        );
        assert!(
            !run(
                leaf(json!({"type":"corp_hop","max_days":{"value":30},"min_hops":3})),
                &f
            )
            .matched
        );
    }

    #[test]
    fn listed_tenure_sums_days_in_a_blacklisted_corp() {
        let mut f = facts();
        f.stays = vec![Stay {
            corporation_id: 9002,
            alliance_id: Some(9100),
            start: at(20),
            end: at(0),
        }];
        assert!(run(leaf(json!({
            "type":"listed_tenure","party":"blacklist","kind":"corporation","min_days":{"value":7}
        })), &f).matched);
        assert!(!run(leaf(json!({
            "type":"listed_tenure","party":"friendly","kind":"corporation","min_days":{"value":1}
        })), &f).matched);
        assert!(run(leaf(json!({
            "type":"listed_tenure","party":"hostile","kind":"alliance","min_days":{"value":7}
        })), &f).matched);
    }

    #[test]
    fn standing_threshold_and_party() {
        let mut f = facts();
        f.contacts = vec![
            ContactRow {
                contact_id: 9001,
                contact_type: "character".into(),
                standing: -10.0,
            },
            ContactRow {
                contact_id: 9003,
                contact_type: "corporation".into(),
                standing: 5.0,
            },
        ];
        assert!(
            run(
                leaf(json!({
                    "type":"standing","compare":"at_or_below","value":{"value":-5},
                    "contact_type":"character","party":"hostile"
                })),
                &f
            )
            .matched
        );
        assert!(
            !run(
                leaf(json!({
                    "type":"standing","compare":"at_or_above","value":{"value":5},
                    "contact_type":"character"
                })),
                &f
            )
            .matched,
            "the positive standing is a corporation contact"
        );
        assert!(run(leaf(json!({
            "type":"standing","compare":"at_or_above","value":{"threshold":"friendly_standing_min"},
            "contact_type":"any","party":"friendly"
        })), &f).matched);
    }

    #[test]
    fn cluster_ignores_a_home_corporation_when_asked() {
        let mut f = facts();
        f.corporation_id = 98_000_001;
        f.corp_mates = 4;
        f.outside_mates = 0;
        assert!(
            !run(
                leaf(json!({
                    "type":"corp_cluster","min_characters":{"value":3},"outside_only":true
                })),
                &f
            )
            .matched
        );
        assert!(
            run(
                leaf(json!({
                    "type":"corp_cluster","min_characters":{"value":3},"outside_only":false
                })),
                &f
            )
            .matched
        );
        f.corporation_id = 98_111_111;
        f.outside_mates = 3;
        assert!(run(leaf(json!({
            "type":"corp_cluster","min_characters":{"threshold":"corp_cluster_min_characters"},"outside_only":true
        })), &f).matched);
    }

    #[test]
    fn membership_matches_blacklist_and_hostile() {
        let mut f = facts();
        f.corporation_id = 9002;
        f.alliance_id = Some(1);
        assert!(
            run(
                leaf(json!({"type":"membership","list":"blacklist","kind":"corporation"})),
                &f
            )
            .matched
        );
        assert!(
            !run(
                leaf(json!({"type":"membership","list":"blacklist","kind":"alliance"})),
                &f
            )
            .matched
        );
        f.corporation_id = 9100;
        assert!(
            run(
                leaf(json!({"type":"membership","list":"hostile","kind":"either"})),
                &f
            )
            .matched
        );
        f.corporation_id = 5;
        f.alliance_id = None;
        assert!(
            !run(
                leaf(json!({"type":"membership","list":"either","kind":"either"})),
                &f
            )
            .matched
        );
    }

    #[test]
    fn contract_uses_the_other_party_and_notices_missing_rows() {
        let mut f = facts();
        let none = run(
            leaf(json!({
                "type":"contract","direction":"either","party":"hostile",
                "min_isk":{"value":1},"within_days":{"value":30}
            })),
            &f,
        );
        assert!(!none.matched);
        assert!(none.notes.iter().any(|n| n.contains("No contract")));
        f.has_contracts = true;
        f.contracts = vec![ContractRow {
            id: 3,
            at: at(1),
            issuer_id: f.character_id,
            assignee_id: Some(9001),
            acceptor_id: None,
            amount: 2_000_000_000.0,
        }];
        assert!(
            run(
                leaf(json!({
                    "type":"contract","direction":"issued","party":"hostile",
                    "min_isk":{"value":1_000_000_000},"within_days":{"value":30}
                })),
                &f
            )
            .matched
        );
        assert!(
            !run(
                leaf(json!({
                    "type":"contract","direction":"received","party":"hostile",
                    "min_isk":{"value":1},"within_days":{"value":30}
                })),
                &f
            )
            .matched
        );
    }

    #[test]
    fn assets_age_and_skills_skip_when_the_data_is_absent() {
        let f = facts();
        for (cond, needle) in [
            (
                json!({"type":"asset_value","min_isk":{"value":1}}),
                "No asset",
            ),
            (
                json!({"type":"character_age","compare":"younger_than","days":{"value":30}}),
                "birthday",
            ),
            (
                json!({"type":"skill_points","compare":"below","points":{"value":1}}),
                "skill points",
            ),
        ] {
            let out = run(leaf(cond), &f);
            assert!(!out.matched);
            let notes = out.notes.join(" ");
            assert!(
                out.notes
                    .iter()
                    .any(|n| n.to_lowercase().contains(&needle.to_lowercase())),
                "{notes}"
            );
        }
        let mut f = facts();
        f.has_assets = true;
        f.asset_isk = Some(5_000_000_000.0);
        f.age_days = Some(10.0);
        f.skill_points = Some(1000.0);
        assert!(
            run(
                leaf(json!({"type":"asset_value","min_isk":{"value":1_000_000_000}})),
                &f
            )
            .matched
        );
        assert!(
            run(
                leaf(json!({"type":"character_age","compare":"younger_than","days":{"value":30}})),
                &f
            )
            .matched
        );
        assert!(
            !run(
                leaf(json!({"type":"character_age","compare":"older_than","days":{"value":30}})),
                &f
            )
            .matched
        );
        assert!(
            run(
                leaf(json!({"type":"skill_points","compare":"below","points":{"value":5_000_000}})),
                &f
            )
            .matched
        );
        assert!(!run(leaf(json!({"type":"skill_points","compare":"at_or_above","points":{"value":5_000_000}})), &f).matched);
    }

    #[test]
    fn watched_contacts_and_killmails() {
        let mut f = facts();
        f.watched = vec![Watched {
            contact_id: 9001,
            watchers: 2,
        }];
        assert!(
            run(
                leaf(json!({"type":"watched_contact","min_characters":2,"party":"hostile"})),
                &f
            )
            .matched
        );
        assert!(
            !run(
                leaf(json!({"type":"watched_contact","min_characters":3})),
                &f
            )
            .matched
        );

        f.kills = vec![KillRow {
            id: 11,
            at: at(1),
            victim_id: Some(77),
            victim_corp: Some(f.corporation_id),
            victim_alliance: None,
            attacker_ids: vec![f.character_id, 9001],
            attackers: vec![
                KillParty {
                    character_id: Some(f.character_id),
                    corporation_id: Some(f.corporation_id),
                    alliance_id: None,
                },
                KillParty {
                    character_id: Some(9001),
                    corporation_id: Some(9100),
                    alliance_id: None,
                },
            ],
        }];
        assert!(
            run(
                leaf(json!({
                    "type":"killmail","role":"attacker","party":"hostile","within_days":{"value":30}
                })),
                &f
            )
            .matched
        );
        assert!(run(leaf(json!({
            "type":"killmail","role":"attacker","party":"same_corporation","within_days":{"value":30}
        })), &f).matched);
        assert!(
            !run(
                leaf(json!({
                    "type":"killmail","role":"victim","party":"hostile","within_days":{"value":30}
                })),
                &f
            )
            .matched
        );
    }

    #[test]
    fn and_or_and_one_group() {
        let mut f = facts();
        f.age_days = Some(10.0);
        f.skill_points = Some(100.0);
        f.corporation_id = 9002;
        let both = run(
            json!({
                "op":"and",
                "conditions":[
                    {"type":"character_age","compare":"younger_than","days":{"value":30}},
                    {"type":"skill_points","compare":"below","points":{"value":1000}}
                ]
            }),
            &f,
        );
        assert!(both.matched);
        assert_eq!(both.steps.len(), 2);

        let one = run(
            json!({
                "op":"and",
                "conditions":[
                    {"type":"character_age","compare":"older_than","days":{"value":30}},
                    {"type":"skill_points","compare":"below","points":{"value":1000}}
                ]
            }),
            &f,
        );
        assert!(!one.matched);

        let either = run(
            json!({
                "op":"or",
                "conditions":[
                    {"type":"character_age","compare":"older_than","days":{"value":30}},
                    {"type":"membership","list":"blacklist","kind":"corporation"}
                ]
            }),
            &f,
        );
        assert!(either.matched);

        let grouped = run(
            json!({
                "op":"and",
                "conditions":[
                    {"type":"membership","list":"blacklist","kind":"corporation"},
                    {"op":"or","conditions":[
                        {"type":"character_age","compare":"older_than","days":{"value":1000}},
                        {"type":"skill_points","compare":"below","points":{"value":1000}}
                    ]}
                ]
            }),
            &f,
        );
        assert!(grouped.matched, "{}", grouped.detail);

        let grouped_miss = run(
            json!({
                "op":"and",
                "conditions":[
                    {"type":"membership","list":"hostile","kind":"corporation"},
                    {"op":"or","conditions":[
                        {"type":"skill_points","compare":"below","points":{"value":1000}}
                    ]}
                ]
            }),
            &f,
        );
        assert!(!grouped_miss.matched);
    }

    #[test]
    fn npc_ids_are_not_any_player() {
        let mut f = facts();
        f.transfers = vec![Transfer {
            id: 1,
            at: at(1),
            amount: -100.0,
            party_id: 1_000_125,
        }];
        assert!(
            !run(
                leaf(json!({
                    "type":"isk_transfer","direction":"to","party":"any_player",
                    "min_isk":{"value":1},"within_days":{"value":7}
                })),
                &f
            )
            .matched
        );
    }
}
