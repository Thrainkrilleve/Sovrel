-- SPDX-FileCopyrightText: 2026 Thrainkrilleve
-- SPDX-License-Identifier: AGPL-3.0-only
--
-- Alliance Auth import, slice 2 (docs/design/aa-import.md): app data. What each AA fleet,
-- doctrine and buyback program became, and PAPs that came from Alliance Auth.

ALTER TABLE import_links DROP CONSTRAINT import_links_kind_check;
ALTER TABLE import_links ADD CONSTRAINT import_links_kind_check
    CHECK (kind IN ('user', 'state', 'group', 'fleet', 'doctrine', 'buyback'));

ALTER TABLE fleet_paps DROP CONSTRAINT fleet_paps_source_check;
ALTER TABLE fleet_paps ADD CONSTRAINT fleet_paps_source_check
    CHECK (source IN ('esi', 'link', 'manual', 'import'));
