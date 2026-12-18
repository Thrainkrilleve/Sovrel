-- SPDX-FileCopyrightText: 2026 Thrainkrilleve
-- SPDX-License-Identifier: AGPL-3.0-only

-- Add-on interface 0.1.3 (docs/design/addons.md): reading fleets and pages, audit entries.

-- An admin can narrow an add-on's fleet reads to chosen pages (each with every page under it).
-- Narrowed with no pages left (they were deleted) reads nothing, never everything.
ALTER TABLE addons ADD COLUMN fleet_pages_limited BOOLEAN NOT NULL DEFAULT FALSE;
CREATE TABLE addon_fleet_pages (
    addon_id        UUID NOT NULL REFERENCES addons(id) ON DELETE CASCADE,
    unit_id         UUID NOT NULL REFERENCES org_units(id) ON DELETE CASCADE,
    PRIMARY KEY (addon_id, unit_id)
);

-- How much an add-on read and wrote through the 0.1.3 calls, per day, shown on its admin card.
-- `what`: fleet_reads, pap_rows, page_reads, audit_entries. Kept 30 days.
CREATE TABLE addon_usage (
    addon_id        UUID NOT NULL REFERENCES addons(id) ON DELETE CASCADE,
    day             DATE NOT NULL DEFAULT CURRENT_DATE,
    what            TEXT NOT NULL,
    count           BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (addon_id, day, what)
);
