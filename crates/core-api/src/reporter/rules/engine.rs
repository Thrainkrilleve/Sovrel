// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Load stored rows and evaluate rules. This module does not call ESI. Public corporation
//! history and names come from tables Sovrel already filled. The lookup job that does call
//! ESI still stops when the error budget is low.

use super::{
    eval::{self, Facts, Parties, Stay},
    schema::{self, Condition, Node, StoredRule},
};
use crate::reporter::{blacklist, checks, lists::EntityLists};
use chrono::{DateTime, Duration, Utc};
use serde_json::json;
use sqlx::PgPool;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

struct ListParties<'a>(&'a EntityLists);

impl Parties for ListParties<'_> {
    fn hostile(&self, id: i64) -> bool {
        self.0.hostile_hit(id).is_some()
    }
    fn friendly(&self, id: i64) -> bool {
        self.0.is_friendly(id)
    }
    fn blacklist(&self, id: i64) -> bool {
        self.0
            .hostile_hit(id)
            .is_some_and(|h| blacklist::is_blacklist_source(&h.hit.source))
    }
    fn home(&self, id: i64) -> bool {
        self.0.is_home(Some(id))
    }
}

struct Windows {
    isk: Option<DateTime<Utc>>,
    mail: Option<DateTime<Utc>>,
    contract: Option<DateTime<Utc>>,
    kill: Option<DateTime<Utc>>,
    history: bool,
    contacts: bool,
    assets: bool,
    age: bool,
    skills: bool,
    cluster: bool,
    watched: bool,
}

impl Windows {
    fn for_rules(
        rules: &[&StoredRule],
        config: &crate::reporter::Config,
        now: DateTime<Utc>,
    ) -> Self {
        let mut out = Windows {
            isk: None,
            mail: None,
            contract: None,
            kill: None,
            history: false,
            contacts: false,
            assets: false,
            age: false,
            skills: false,
            cluster: false,
            watched: false,
        };
        for rule in rules {
            note_logic(&rule.logic, config, now, &mut out);
        }
        out
    }
}

fn note_logic(
    logic: &schema::Logic,
    config: &crate::reporter::Config,
    now: DateTime<Utc>,
    out: &mut Windows,
) {
    for node in &logic.conditions {
        match node {
            Node::Group(g) => note_logic(g, config, now, out),
            Node::Leaf(c) => note_condition(c, config, now, out),
        }
    }
}

fn note_condition(
    cond: &Condition,
    config: &crate::reporter::Config,
    now: DateTime<Utc>,
    out: &mut Windows,
) {
    let widen = |slot: &mut Option<DateTime<Utc>>, days: f64| {
        let t = now - Duration::seconds((days * 86_400.0) as i64);
        *slot = Some(slot.map_or(t, |s| s.min(t)));
    };
    match cond {
        Condition::IskTransfer { within_days, .. } => {
            widen(&mut out.isk, within_days.resolve(config))
        }
        Condition::MailWith { within_days, .. } => {
            widen(&mut out.mail, within_days.resolve(config))
        }
        Condition::Contract { within_days, .. } => {
            widen(&mut out.contract, within_days.resolve(config))
        }
        Condition::Killmail { within_days, .. } => {
            widen(&mut out.kill, within_days.resolve(config))
        }
        Condition::CorpHop { .. } | Condition::ListedTenure { .. } => out.history = true,
        Condition::Standing { .. } => out.contacts = true,
        Condition::WatchedContact { .. } => out.watched = true,
        Condition::AssetValue { .. } => out.assets = true,
        Condition::CharacterAge { .. } => out.age = true,
        Condition::SkillPoints { .. } => out.skills = true,
        Condition::CorpCluster { .. } => out.cluster = true,
        Condition::Membership { .. } => {}
    }
}

/// Categories the account is not sharing, plus every token-backed category when the token is
/// revoked or the character was transferred. Rules that read those categories are left as they
/// are, the same way the runner keeps findings it can no longer rebuild.
pub async fn withheld_categories(
    db: &PgPool,
    account: Uuid,
) -> Result<HashSet<String>, sqlx::Error> {
    let mut set: HashSet<String> = sqlx::query_scalar(
        "SELECT DISTINCT r.category FROM scope_restrictions r
         JOIN characters c ON c.character_id = r.character_id
         WHERE c.account_id = $1",
    )
    .bind(account)
    .fetch_all(db)
    .await?
    .into_iter()
    .collect();
    let token_lost: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM esi_tokens t
                        JOIN characters c ON c.character_id = t.character_id
                        WHERE c.account_id = $1 AND t.status IN ('revoked', 'owner_changed'))",
    )
    .bind(account)
    .fetch_one(db)
    .await?;
    if token_lost {
        for category in [
            "skills",
            "wallet",
            "assets",
            "contracts",
            "mail",
            "killmails",
            "contacts",
            "location",
            "market",
            "notifications",
        ] {
            set.insert(category.to_string());
        }
    }
    Ok(set)
}

pub fn blocked(rule: &StoredRule, withheld: &HashSet<String>) -> bool {
    schema::data_categories(&rule.logic)
        .iter()
        .any(|c| withheld.contains(*c))
}

pub async fn character_findings(
    ctx: &mut checks::Ctx<'_>,
    cp: &checks::Checkpoint,
    rules: &[StoredRule],
) -> Result<Vec<checks::Finding>, sqlx::Error> {
    let applicable: Vec<&StoredRule> = rules
        .iter()
        .filter(|r| r.scope.applies(ctx.applicant))
        .collect();
    if applicable.is_empty() {
        return Ok(Vec::new());
    }
    let parties = ListParties(ctx.lists);
    let facts = load_facts(
        ctx.db,
        ctx.account,
        cp,
        &applicable,
        ctx.config,
        ctx.now,
        &parties,
    )
    .await?;
    let mut matched: Vec<(&StoredRule, eval::Outcome)> = Vec::new();
    for rule in &applicable {
        let outcome = eval::evaluate(&rule.logic, &facts, &parties, ctx.config, ctx.now);
        if outcome.matched {
            matched.push((rule, outcome));
        }
    }
    let ids: Vec<i64> = matched.iter().filter_map(|(_, o)| o.subject_id).collect();
    let names = lookup_names(ctx.db, &ids).await?;
    let character_name = ctx
        .own
        .get(&cp.character_id)
        .cloned()
        .unwrap_or_else(|| cp.character_id.to_string());
    let mut findings = Vec::with_capacity(matched.len());
    for (rule, outcome) in matched {
        let subject_name = outcome
            .subject_id
            .map(|id| eval::subject_label(&names, Some(id)))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| character_name.clone());
        let mut extra = eval::evidence_summary(&outcome.detail);
        if let Some(obj) = extra.as_object_mut() {
            obj.insert("rule_id".into(), json!(rule.id));
            obj.insert("rule_name".into(), json!(rule.name));
        }
        let name = rule.check_name();
        findings.push(checks::Finding {
            check_name: name.clone(),
            account_id: ctx.account,
            character_id: Some(cp.character_id),
            subject_id: outcome.subject_id,
            severity: rule.severity,
            evidence: checks::make_evidence(
                outcome.subject_id,
                &subject_name,
                "reporter_rules",
                &outcome.source_ids,
                outcome.amount,
                Some(outcome.count),
                outcome.window,
                extra,
            ),
            dedup_key: checks::dedup_key(&name, Some(cp.character_id), "reporter_rules", &[]),
        });
    }
    Ok(findings)
}

pub struct Preview {
    pub matched: bool,
    pub character_id: i64,
    pub character_name: String,
    pub summary: String,
    pub notes: Vec<String>,
    pub steps: Vec<eval::Step>,
}

pub async fn preview(
    db: &PgPool,
    config: &crate::reporter::Config,
    lists: &EntityLists,
    character_id: i64,
    rule: &StoredRule,
) -> Result<Preview, String> {
    let account: Option<(Uuid, String)> =
        sqlx::query_as("SELECT account_id, character_name FROM characters WHERE character_id = $1")
            .bind(character_id)
            .fetch_optional(db)
            .await
            .map_err(|e| e.to_string())?;
    let Some((account, character_name)) = account else {
        return Err("Character not found".into());
    };
    let ctx = checks::Ctx::new(db, config, lists, account)
        .await
        .map_err(|e| e.to_string())?;
    if !rule.scope.applies(ctx.applicant) {
        return Ok(Preview {
            matched: false,
            character_id,
            character_name,
            summary: "This rule's scope does not include this account.".into(),
            notes: vec!["This rule's scope does not include this account.".into()],
            steps: Vec::new(),
        });
    }
    let withheld = withheld_categories(db, account)
        .await
        .map_err(|e| e.to_string())?;
    if blocked(rule, &withheld) {
        return Ok(Preview {
            matched: false,
            character_id,
            character_name,
            summary: "This character is not sharing data the rule reads.".into(),
            notes: vec!["This character is not sharing data the rule reads.".into()],
            steps: Vec::new(),
        });
    }
    let cp = checkpoint(db, character_id)
        .await
        .map_err(|e| e.to_string())?;
    let parties = ListParties(lists);
    let facts = load_facts(db, account, &cp, &[rule], config, ctx.now, &parties)
        .await
        .map_err(|e| e.to_string())?;
    let outcome = eval::evaluate(&rule.logic, &facts, &parties, config, ctx.now);
    let mut notes = outcome.notes.clone();
    if let Some(note) = eval::truncated_note(&facts) {
        notes.push(note);
    }
    let summary = if outcome.detail.is_empty() {
        if outcome.matched {
            "Matched.".into()
        } else {
            "No match.".into()
        }
    } else {
        outcome.detail.clone()
    };
    Ok(Preview {
        matched: outcome.matched,
        character_id,
        character_name,
        summary,
        notes,
        steps: outcome.steps,
    })
}

async fn checkpoint(db: &PgPool, character: i64) -> Result<checks::Checkpoint, sqlx::Error> {
    let row: Option<(i64, i64, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT last_journal_ref, last_mail_id, last_run FROM reporter_checkpoints
         WHERE character_id = $1",
    )
    .bind(character)
    .fetch_optional(db)
    .await?;
    let (since_ref, since_mail, last_run) = row.unwrap_or((0, 0, None));
    let (ref_high, mail_high): (i64, i64) = sqlx::query_as(
        "SELECT COALESCE((SELECT MAX(ref_id) FROM wallet_journal WHERE character_id = $1), 0),
                COALESCE((SELECT MAX(mail_id) FROM character_mail WHERE character_id = $1), 0)",
    )
    .bind(character)
    .fetch_one(db)
    .await?;
    Ok(checks::Checkpoint {
        character_id: character,
        since_ref,
        ref_high,
        since_mail,
        mail_high,
        last_run,
    })
}

async fn load_facts(
    db: &PgPool,
    account: Uuid,
    cp: &checks::Checkpoint,
    rules: &[&StoredRule],
    config: &crate::reporter::Config,
    now: DateTime<Utc>,
    parties: &dyn Parties,
) -> Result<Facts, sqlx::Error> {
    let windows = Windows::for_rules(rules, config, now);
    let character = cp.character_id;
    let (corporation_id, alliance_id): (i64, Option<i64>) = sqlx::query_as(
        "SELECT corporation_id, alliance_id FROM characters WHERE character_id = $1",
    )
    .bind(character)
    .fetch_one(db)
    .await?;

    let mut facts = Facts {
        character_id: character,
        corporation_id,
        alliance_id,
        ..Facts::default()
    };
    let mut truncated = false;

    if let Some(since) = windows.isk {
        let rows: Vec<(i64, DateTime<Utc>, Option<f64>, Option<i64>, Option<i64>)> =
            sqlx::query_as(
                "SELECT ref_id, date, amount, first_party_id, second_party_id
             FROM wallet_journal
             WHERE character_id = $1
               AND ref_type IN ('player_donation', 'player_trading')
               AND date >= $2
               AND ($3::bigint = 0 OR ref_id <= $3)
             ORDER BY date DESC
             LIMIT 501",
            )
            .bind(character)
            .bind(since)
            .bind(cp.ref_high)
            .fetch_all(db)
            .await?;
        truncated |= rows.len() > schema::MAX_ROWS as usize;
        facts.transfers = rows
            .into_iter()
            .take(schema::MAX_ROWS as usize)
            .filter_map(|(id, at, amount, first, second)| {
                let amount = amount?;
                let party_id = if first == Some(character) {
                    second
                } else {
                    first
                };
                Some(eval::Transfer {
                    id,
                    at,
                    amount,
                    party_id: party_id?,
                })
            })
            .collect();
    }

    if let Some(since) = windows.mail {
        let rows: Vec<(i64, DateTime<Utc>, Option<i64>, serde_json::Value)> = sqlx::query_as(
            "SELECT mail_id, timestamp, from_id, recipients
             FROM character_mail
             WHERE character_id = $1 AND timestamp >= $2
               AND ($3::bigint = 0 OR mail_id <= $3)
             ORDER BY timestamp DESC
             LIMIT 501",
        )
        .bind(character)
        .bind(since)
        .bind(cp.mail_high)
        .fetch_all(db)
        .await?;
        truncated |= rows.len() > schema::MAX_ROWS as usize;
        facts.mails = rows
            .into_iter()
            .take(schema::MAX_ROWS as usize)
            .map(|(id, at, from_id, recipients)| eval::MailRow {
                id,
                at,
                from_id,
                recipient_ids: recipient_ids(&recipients),
            })
            .collect();
    }

    if windows.history {
        let raw = checks::corp_history(db, character).await?;
        let corp_ids: Vec<i64> = raw.iter().map(|s| s.corporation_id).collect();
        let alliances: Vec<(i64, Option<i64>)> = if corp_ids.is_empty() {
            Vec::new()
        } else {
            sqlx::query_as(
                "SELECT corporation_id, alliance_id FROM eve_corporation_info
                 WHERE corporation_id = ANY($1)",
            )
            .bind(&corp_ids)
            .fetch_all(db)
            .await?
        };
        let alliance_of: HashMap<i64, Option<i64>> = alliances.into_iter().collect();
        facts.stays = raw
            .iter()
            .enumerate()
            .map(|(i, stay)| Stay {
                corporation_id: stay.corporation_id,
                alliance_id: alliance_of.get(&stay.corporation_id).copied().flatten(),
                start: stay.start,
                end: raw.get(i + 1).map(|n| n.start).unwrap_or(now),
            })
            .collect();
    }

    if windows.contacts {
        let rows: Vec<(i64, String, f64)> = sqlx::query_as(
            "SELECT contact_id, contact_type, standing FROM character_contacts
             WHERE character_id = $1
             LIMIT 500",
        )
        .bind(character)
        .fetch_all(db)
        .await?;
        facts.contacts = rows
            .into_iter()
            .map(|(contact_id, contact_type, standing)| eval::ContactRow {
                contact_id,
                contact_type,
                standing,
            })
            .collect();
    }

    if windows.watched {
        let rows: Vec<(i64, i32)> = sqlx::query_as(
            "SELECT mine.contact_id, COUNT(DISTINCT allc.character_id)::int
             FROM character_contacts mine
             JOIN characters me ON me.character_id = mine.character_id
             JOIN character_contacts allc
               ON allc.contact_id = mine.contact_id AND allc.is_watched
             JOIN characters them
               ON them.character_id = allc.character_id AND them.account_id = me.account_id
             WHERE mine.character_id = $1 AND mine.is_watched
             GROUP BY mine.contact_id
             LIMIT 500",
        )
        .bind(character)
        .fetch_all(db)
        .await?;
        facts.watched = rows
            .into_iter()
            .map(|(contact_id, watchers)| eval::Watched {
                contact_id,
                watchers: watchers.max(0) as usize,
            })
            .collect();
    }

    if let Some(since) = windows.contract {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM character_contracts WHERE character_id = $1)",
        )
        .bind(character)
        .fetch_one(db)
        .await?;
        facts.has_contracts = exists;
        if exists {
            let rows: Vec<(
                i64,
                DateTime<Utc>,
                i64,
                Option<i64>,
                Option<i64>,
                Option<f64>,
                Option<f64>,
                Option<f64>,
            )> = sqlx::query_as(
                "SELECT contract_id, date_issued, issuer_id, assignee_id, acceptor_id,
                        price, reward, collateral
                 FROM character_contracts
                 WHERE character_id = $1 AND date_issued >= $2
                 ORDER BY date_issued DESC
                 LIMIT 501",
            )
            .bind(character)
            .bind(since)
            .fetch_all(db)
            .await?;
            truncated |= rows.len() > schema::MAX_ROWS as usize;
            facts.contracts = rows
                .into_iter()
                .take(schema::MAX_ROWS as usize)
                .map(
                    |(id, at, issuer_id, assignee_id, acceptor_id, price, reward, collateral)| {
                        let amount = [price, reward, collateral]
                            .into_iter()
                            .flatten()
                            .map(f64::abs)
                            .fold(0.0, f64::max);
                        eval::ContractRow {
                            id,
                            at,
                            issuer_id,
                            assignee_id,
                            acceptor_id,
                            amount,
                        }
                    },
                )
                .collect();
        }
    }

    if let Some(since) = windows.kill {
        let rows: Vec<(
            i64,
            DateTime<Utc>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Vec<i64>,
            Option<serde_json::Value>,
        )> = sqlx::query_as(
            "SELECT k.killmail_id, k.killmail_time, k.victim_character_id, k.victim_corporation_id,
                    k.victim_alliance_id, k.attacker_ids, k.parties
             FROM killmails k
             JOIN character_killmails c ON c.killmail_id = k.killmail_id
             WHERE c.character_id = $1 AND k.killmail_time >= $2
             ORDER BY k.killmail_time DESC
             LIMIT 501",
        )
        .bind(character)
        .bind(since)
        .fetch_all(db)
        .await?;
        truncated |= rows.len() > schema::MAX_ROWS as usize;
        facts.kills = rows
            .into_iter()
            .take(schema::MAX_ROWS as usize)
            .map(
                |(id, at, victim_id, victim_corp, victim_alliance, attacker_ids, parties)| {
                    eval::KillRow {
                        id,
                        at,
                        victim_id,
                        victim_corp,
                        victim_alliance,
                        attacker_ids,
                        attackers: parse_parties(parties.as_ref()),
                    }
                },
            )
            .collect();
    }

    if windows.assets {
        let (count, value): (i64, Option<f64>) = sqlx::query_as(
            "SELECT COUNT(*),
                    COALESCE(SUM(a.quantity::float8 * COALESCE(p.average_price, 0)), 0)
             FROM character_assets a
             LEFT JOIN market_prices p ON p.type_id = a.type_id
             WHERE a.character_id = $1",
        )
        .bind(character)
        .fetch_one(db)
        .await?;
        facts.has_assets = count > 0;
        facts.asset_isk = (count > 0).then_some(value.unwrap_or(0.0));
    }

    if windows.age {
        let birthday: Option<String> = sqlx::query_scalar(
            "SELECT data->>'birthday' FROM character_snapshots
             WHERE character_id = $1 AND section = 'public'",
        )
        .bind(character)
        .fetch_optional(db)
        .await?;
        facts.age_days = checks::parse_time(birthday.as_deref())
            .map(|born| (now - born).num_seconds().max(0) as f64 / 86_400.0);
    }

    if windows.skills {
        let sp: Option<String> = sqlx::query_scalar(
            "SELECT data->>'total_sp' FROM character_snapshots
             WHERE character_id = $1 AND section = 'skills'",
        )
        .bind(character)
        .fetch_optional(db)
        .await?;
        facts.skill_points = sp.and_then(|s| s.parse().ok());
    }

    if windows.cluster {
        let rows: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT character_id, corporation_id FROM characters WHERE account_id = $1",
        )
        .bind(account)
        .fetch_all(db)
        .await?;
        let mates = rows
            .iter()
            .filter(|(_, corp)| *corp == corporation_id)
            .count();
        facts.corp_mates = mates;
        facts.outside_mates = if parties.home(corporation_id) {
            0
        } else {
            mates
        };
    }

    facts.truncated = truncated;
    Ok(facts)
}

fn recipient_ids(value: &serde_json::Value) -> Vec<i64> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row.as_array()?.first()?.as_i64())
        .collect()
}

fn parse_parties(value: Option<&serde_json::Value>) -> Vec<eval::KillParty> {
    let Some(value) = value else {
        return Vec::new();
    };
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let row = row.as_array()?;
            Some(eval::KillParty {
                character_id: row.first().and_then(serde_json::Value::as_i64),
                corporation_id: row.get(1).and_then(serde_json::Value::as_i64),
                alliance_id: row.get(2).and_then(serde_json::Value::as_i64),
            })
        })
        .collect()
}

async fn lookup_names(db: &PgPool, ids: &[i64]) -> Result<Vec<(i64, String)>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let characters: Vec<(i64, String)> = sqlx::query_as(
        "SELECT character_id, character_name FROM characters WHERE character_id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    let cached: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, name FROM eve_entity_names WHERE id = ANY($1) AND name IS NOT NULL",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    let mut out = characters;
    for (id, name) in cached {
        if !out.iter().any(|(i, _)| *i == id) {
            out.push((id, name));
        }
    }
    Ok(out)
}
