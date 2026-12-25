-- SPDX-FileCopyrightText: 2026 Thrainkrilleve
-- SPDX-License-Identifier: AGPL-3.0-only

-- What a pilot shares stays shared until they turn it off (docs/design/scope-model.md). A new or
-- updated app or add-on doesn't ask again, so what is kept is the "off", not each agreement.

CREATE TABLE sharing_off (
    account_id  UUID NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    client_id   UUID REFERENCES oidc_clients(id) ON DELETE CASCADE,
    addon_id    UUID REFERENCES addons(id) ON DELETE CASCADE,
    since       TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT sharing_off_one_target CHECK ((client_id IS NULL) <> (addon_id IS NULL)),
    UNIQUE (account_id, client_id),
    UNIQUE (account_id, addon_id)
);

-- Whoever revoked an app or stopped lending to an add-on before this keeps it off: their last
-- choice is in the audit log.
INSERT INTO sharing_off (account_id, client_id, since)
SELECT last.account_id, c.id, last.created_at
FROM (
    SELECT DISTINCT ON (actor_account_id, target_id)
           actor_account_id AS account_id, target_id, action, created_at
    FROM audit_logs
    WHERE action IN ('oidc.consent_granted', 'oidc.consent_revoked')
    ORDER BY actor_account_id, target_id, created_at DESC
) last
JOIN accounts a ON a.id = last.account_id
JOIN oidc_clients c ON c.id::text = last.target_id
WHERE last.action = 'oidc.consent_revoked'
  AND NOT EXISTS (SELECT 1 FROM oidc_grants g WHERE g.account_id = a.id AND g.client_id = c.id);

INSERT INTO sharing_off (account_id, addon_id, since)
SELECT last.account_id, d.id, last.created_at
FROM (
    SELECT DISTINCT ON (actor_account_id, target_id)
           actor_account_id AS account_id, target_id, action, created_at
    FROM audit_logs
    WHERE action IN ('addon.consent_given', 'addon.consent_withdrawn')
    ORDER BY actor_account_id, target_id, created_at DESC
) last
JOIN accounts a ON a.id = last.account_id
JOIN addons d ON d.id::text = last.target_id
WHERE last.action = 'addon.consent_withdrawn'
  AND NOT EXISTS (SELECT 1 FROM addon_consents s WHERE s.account_id = a.id AND s.addon_id = d.id);

-- Agreements are no longer asked for or read. The audit log keeps when each was given.
DROP TABLE addon_consents;
ALTER TABLE oidc_grants DROP COLUMN esi_categories;
