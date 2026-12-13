-- SPDX-FileCopyrightText: 2026 Thrainkrilleve
-- SPDX-License-Identifier: AGPL-3.0-only

-- Background-check rules are data. Admins build them under Admin → Background Checks → Rules.
-- A pack is a named set of rules that can be imported and exported. Nothing here is enabled
-- by default: the starter pack is added from that page, not by this migration.

CREATE TABLE reporter_rule_packs (
    id           UUID        PRIMARY KEY,
    key          TEXT        NOT NULL UNIQUE,
    name         TEXT        NOT NULL,
    description  TEXT        NOT NULL DEFAULT '',
    version      INTEGER     NOT NULL CHECK (version >= 1),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE reporter_rules (
    id                 UUID        PRIMARY KEY,
    pack_id            UUID        REFERENCES reporter_rule_packs(id) ON DELETE SET NULL,
    pack_key           TEXT,
    name               TEXT        NOT NULL,
    description        TEXT        NOT NULL DEFAULT '',
    severity           SMALLINT    NOT NULL CHECK (severity IN (10, 20, 30)),
    scope              TEXT        NOT NULL CHECK (scope IN ('applicant', 'member', 'both')),
    enabled            BOOLEAN     NOT NULL DEFAULT FALSE,
    logic              JSONB       NOT NULL CHECK (jsonb_typeof(logic) = 'object'),
    version            INTEGER     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at         TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    created_by         UUID        REFERENCES accounts(id) ON DELETE SET NULL,
    updated_by         UUID        REFERENCES accounts(id) ON DELETE SET NULL,
    last_matched_at    TIMESTAMPTZ,
    last_matched_count INTEGER     NOT NULL DEFAULT 0,
    UNIQUE (pack_id, pack_key)
);

CREATE INDEX idx_reporter_rules_enabled ON reporter_rules (enabled, name);
