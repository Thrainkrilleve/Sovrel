// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Data-driven background-check rules. Admins build them under Admin → Background Checks →
//! Rules. They are rows in the database, not code compiled into the binary.

mod api;
mod engine;
mod eval;
mod schema;
mod starter;
mod store;

pub use api::router;
pub use engine::{blocked, character_findings, withheld_categories};
pub use schema::{StoredRule, rule_id_from_check};
pub use store::{enabled, touch_matches};
