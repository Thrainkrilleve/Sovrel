// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Permission layers for groups of routes.
//!
//! A router whose routes share a baseline permission is wrapped in [`require_perm`] (or
//! [`require_superadmin`]), so a handler added to it is closed before it runs, whether or not
//! it checks anything itself. Handlers keep their own checks for what a baseline can't say: a
//! narrower permission, same origin, step-up, or who leads a unit.
//!
//! Pages that leaders reach by heading a corporation, alliance or coalition (structures, SRP
//! queue, fleets, buyback, recruitment) have no baseline: a leader holds no permission code for
//! them. Their handlers decide, and the scan in `routes.rs` checks that a plain member is refused.

use crate::{AppState, session::CurrentAccount};
use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    middleware::{Next, from_fn_with_state},
    response::{IntoResponse, Response},
};

/// Every route already in `routes` needs at least one of `codes`. Routes added to the returned
/// router afterwards are not covered.
pub fn require_perm(
    state: &AppState,
    codes: &'static [&'static str],
    routes: Router<AppState>,
) -> Router<AppState> {
    debug_assert!(!codes.is_empty(), "name the permission");
    gate(state, codes, routes)
}

/// Every route already in `routes` needs a superadmin.
pub fn require_superadmin(state: &AppState, routes: Router<AppState>) -> Router<AppState> {
    gate(state, &[], routes)
}

fn gate(
    state: &AppState,
    codes: &'static [&'static str],
    routes: Router<AppState>,
) -> Router<AppState> {
    routes.route_layer(from_fn_with_state(
        state.clone(),
        move |State(_): State<AppState>, account: CurrentAccount, req: Request, next: Next| {
            check(codes, account, req, next)
        },
    ))
}

/// On a refusal from a layer, so the route scan can tell it from a handler's own check. It
/// never leaves the process.
#[derive(Clone, Copy)]
pub struct RefusedByLayer;

async fn check(
    codes: &'static [&'static str],
    account: CurrentAccount,
    mut req: Request,
    next: Next,
) -> Response {
    if !allowed(codes, &account) {
        let why = if codes.is_empty() {
            "Only a superadmin can do that"
        } else {
            "Missing required permission"
        };
        let mut refusal = (StatusCode::FORBIDDEN, why).into_response();
        refusal.extensions_mut().insert(RefusedByLayer);
        return refusal;
    }
    // The handler takes this one instead of reading the session from the database again.
    req.extensions_mut().insert(account);
    next.run(req).await
}

fn allowed(codes: &[&str], account: &CurrentAccount) -> bool {
    account.is_superadmin || codes.iter().any(|c| account.has_permission(c))
}
