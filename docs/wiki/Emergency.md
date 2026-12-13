<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Emergency revoke

Revoke every ESI grant from Admin → Emergency. The incident runbook is the longer version.

## Emergency revoke

**Admin → Emergency** (permission `admin.emergency.revoke`; a superadmin has it without a
grant) revokes ESI refresh tokens at CCP, wipes the stored ciphertext, ends every Sovrel
session and every OIDC access and refresh token, and can turn maintenance mode on. The
confirmation phrase is on the page. One pilot can be revoked from the same page, and banning
a pilot does that pilot's revoke before the local token is wiped. See
[the incident runbook](../security/incident-runbook.md). Access tokens CCP has already issued
keep working for about 20 minutes. A row that fails at CCP is still wiped here, so it cannot
be retried; reset the EVE application if those grants must die.

**Connected but the site shows an error:** check that `PUBLIC_URL` is the tunnel's address (the
page warns if not), and that no other tunnel in your Cloudflare account serves the same hostname.
