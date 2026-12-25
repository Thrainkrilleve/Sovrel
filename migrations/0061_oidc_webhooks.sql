-- SPDX-FileCopyrightText: 2026 Thrainkrilleve
-- SPDX-License-Identifier: AGPL-3.0-only

-- Live updates for connected apps: a signed POST when a pilot's State, groups or access to the
-- app changes (docs/design/read-api.md). Off unless an admin sets an address for the app, and
-- only for pilots who agreed to it on the app's consent screen.

CREATE TABLE oidc_webhooks (
    client_id      UUID PRIMARY KEY REFERENCES oidc_clients(id) ON DELETE CASCADE,
    url            TEXT NOT NULL,
    enabled        BOOLEAN NOT NULL DEFAULT TRUE,
    -- The signing secret, sealed with the vault key.
    ciphertext     BYTEA NOT NULL,
    nonce          BYTEA NOT NULL,
    key_version    SMALLINT NOT NULL,
    set_by         UUID REFERENCES accounts(id) ON DELETE SET NULL,
    set_at         TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    last_ok_at     TIMESTAMPTZ,
    last_error     TEXT,
    last_error_at  TIMESTAMPTZ,
    failures       INTEGER NOT NULL DEFAULT 0,
    -- When it is looked at next: moved ahead while one run is busy, and after a failure.
    next_run_at    TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- What the app was last told about each account. The difference with now is what is sent next,
-- so nothing is lost while the app is down, and several changes become one message.
-- account_id has no foreign key on purpose: when an account is deleted, the app is still told
-- that its access ended, and then the row goes.
CREATE TABLE oidc_webhook_seen (
    client_id       UUID NOT NULL REFERENCES oidc_webhooks(client_id) ON DELETE CASCADE,
    account_id      UUID NOT NULL,
    app_access      BOOLEAN NOT NULL,
    state           TEXT,
    state_sent_at   TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    -- NULL: the groups weren't sent yet.
    groups          TEXT[],
    groups_sent_at  TIMESTAMPTZ,
    PRIMARY KEY (client_id, account_id)
);

-- The pilot agreed that the app hears about changes between sign-ins.
ALTER TABLE oidc_grants ADD COLUMN live_updates BOOLEAN NOT NULL DEFAULT FALSE;
