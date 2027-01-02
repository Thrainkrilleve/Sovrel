<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Tunnel

What Admin → Tunnel does after the tunnel exists. Creating it is in the installation guide.

**Without Docker?** This page shows the Docker commands. [What to run without it](Operations.md#without-docker).

## Tunnel

**Admin → Tunnel** (superadmins only) creates the Cloudflare tunnel and its DNS record; see
[Installation, Option A](Installation.md#option-a-cloudflare-tunnel-no-open-ports).
`cloudflared` is a separate container. This page does not start it, and it does not show the
connector's log.

- **Create** stores the Cloudflare API token, sealed with the vault key, and shows the
  connector token once without storing it. Put the connector token in
  `CLOUDFLARE_TUNNEL_TOKEN` and run `docker compose up -d`. The public hostname's service is
  `http://sovrel:8080`.
- **Change** moves the tunnel to another hostname. Leave the token empty to use the stored one,
  or paste a new token to replace it (for example after rolling the token at Cloudflare). Copy
  the new connector token into `CLOUDFLARE_TUNNEL_TOKEN`.
- **Remove** deletes the tunnel and its DNS record at Cloudflare with the stored token, and
  deletes the stored token. If Cloudflare refuses part of it (a connection is still up, or the
  token was revoked), the page lists what is left to delete by hand. Stop the connector first
  with `docker compose stop cloudflared`. There is no button that turns the connector off from
  inside Sovrel.
- **Rotating the vault key** moves the stored API token to the new key when Sovrel starts
  ("Cloudflare API token re-sealed with the new vault key" in the log). If the key it was
  sealed with is removed first, the page asks for the token again.
- Restart the connector with `docker compose restart cloudflared`.

Every change is in the audit log (`tunnel.*`). With `CLOUDFLARE_TUNNEL_TOKEN` set (the connector
token, the long `eyJ...` string, not the tunnel id), the page stays read only; change the
tunnel in the Cloudflare dashboard instead. The public hostname's service must be
`http://sovrel:8080`.
