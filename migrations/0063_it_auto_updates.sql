-- SPDX-FileCopyrightText: 2026 Thrainkrilleve
-- SPDX-License-Identifier: AGPL-3.0-only

-- The IT page's switch for automatic updates (docs/design/it-operations.md). Which releases and
-- when stay a setting on the server; the switch only turns them off, and on again.
INSERT INTO permissions (code, description) VALUES
    ('it.auto_updates', 'Turn automatic updates off, or on again, from the IT page');
