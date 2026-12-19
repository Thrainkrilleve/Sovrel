-- SPDX-FileCopyrightText: 2026 Thrainkrilleve
-- SPDX-License-Identifier: AGPL-3.0-only

-- Refresh on a pilot's page marked their sections due with fetched_at = '-infinity', which
-- can't be read back as a date: the profile failed with an error until the sweep fetched the
-- section again, and for good for a section that is no longer fetched. Due is now the Unix
-- epoch; rows already marked the old way move to it.
UPDATE character_snapshots SET fetched_at = 'epoch' WHERE fetched_at = '-infinity';
