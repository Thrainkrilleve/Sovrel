-- SPDX-FileCopyrightText: 2026 Thrainkrilleve
-- SPDX-License-Identifier: AGPL-3.0-only

-- For a receiver set up before report schema 2: the install kind column. Run once, before
-- deploying the Worker that writes it:
--   npx wrangler d1 execute sovrel-telemetry --remote --file migrations-0001-install.sql
ALTER TABLE reports ADD COLUMN install TEXT;
