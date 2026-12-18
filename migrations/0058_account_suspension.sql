-- SPDX-FileCopyrightText: 2026 Thrainkrilleve
-- SPDX-License-Identifier: AGPL-3.0-only

-- Suspending an account (Admin → Users). A suspension sets `is_active` to FALSE, which sign-in,
-- sessions, OIDC and smart groups already honour, and these columns say why, by whom and until
-- when. NULL `suspended_until` means until an admin lifts it. An account that is inactive with
-- no `suspended_at` was imported that way (Alliance Auth) and is not a suspension.
ALTER TABLE accounts
    ADD COLUMN suspended_at     TIMESTAMPTZ,
    ADD COLUMN suspended_until  TIMESTAMPTZ,
    ADD COLUMN suspended_reason TEXT,
    ADD COLUMN suspended_by     UUID REFERENCES accounts(id) ON DELETE SET NULL;

-- The hourly sweep lifts suspensions that have run out.
CREATE INDEX idx_accounts_suspension_ends ON accounts (suspended_until)
    WHERE suspended_until IS NOT NULL;
