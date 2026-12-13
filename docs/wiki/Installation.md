# Installation

Sovrel runs with Docker Compose: the repository's `docker-compose.yml` starts Sovrel, PostgreSQL
18 and a daily backup service, and optionally Caddy or a Cloudflare Tunnel connector for HTTPS.
This is the only supported way to install it. Plan on about an hour the first time, and check
the [Requirements](Requirements.md) first.

1. [Register an EVE application](#1-register-an-eve-application)
2. [Get Sovrel and check the image](#2-get-sovrel-and-check-the-image)
3. [Fill in the settings](#3-fill-in-the-settings)
4. [First start](#4-first-start)
5. [Sign in and make yourself superadmin](#5-sign-in-and-make-yourself-superadmin)
6. [Put it behind HTTPS](#6-put-it-behind-https)
7. [Final checks](#7-final-checks)

Pick how pilots will reach Sovrel **before** step 5. EVE sends them back to `PUBLIC_URL`, so
sign-in with EVE only works once that address reaches this machine.

| Path | You open | Sign in with EVE |
|---|---|---|
| Try it on this PC | Nothing. `PUBLIC_URL` is `http://localhost:8080`. | Step 5, in a browser on this PC. |
| [Cloudflare Tunnel](#option-a-cloudflare-tunnel-no-open-ports) | No inbound ports. A domain on Cloudflare. | After the tunnel exists, or sooner with the [local admin account](Local-Admin.md) on the server. |
| [Built-in Caddy](#option-b-caddy-built-in-automatic-certificates) | Ports 80 and 443, and DNS pointing here. | After Caddy has a certificate. |
| [A proxy you already run](#option-c-a-reverse-proxy-you-already-run) | That proxy, forwarding to `127.0.0.1:8080`. | After the proxy serves `PUBLIC_URL`. |

## 1. Register an EVE application

1. Go to <https://developers.eveonline.com>, sign in, open **Applications** and choose **Create new application**.
2. **Connection type:** *Authentication & API Access*.
3. **Permissions (scopes):** add every scope Sovrel may ask for. Sign-in asks for identity and
   corporation roles; pilots share the other categories later, and EVE refuses any request the
   application doesn't allow. Categories you turn off on **Admin → Organisation → What Sovrel
   asks pilots for** are never asked for. The full list (that page shows the exact set in use):

    ```text
    publicData esi-characters.read_corporation_roles.v1 esi-skills.read_skills.v1 esi-skills.read_skillqueue.v1 esi-clones.read_clones.v1 esi-clones.read_implants.v1 esi-universe.read_structures.v1 esi-location.read_location.v1 esi-location.read_ship_type.v1 esi-location.read_online.v1 esi-characters.read_contacts.v1 esi-characters.read_standings.v1 esi-killmails.read_killmails.v1 esi-corporations.read_contacts.v1 esi-alliances.read_contacts.v1 esi-wallet.read_character_wallet.v1 esi-assets.read_assets.v1 esi-contracts.read_character_contracts.v1 esi-search.search_structures.v1 esi-mail.read_mail.v1 esi-markets.read_character_orders.v1 esi-characters.read_notifications.v1 esi-fleets.read_fleet.v1 esi-fittings.read_fittings.v1 esi-fittings.write_fittings.v1
    ```

    Also add `esi-wallet.read_corporation_wallets.v1` if leaders will connect corporation wallets
    (Management → Corp Wallets), and `esi-corporations.read_structures.v1` if they will connect
    structures (Operations → Structures). Only those connect sign-ins ask for them.

    You can add more later; pilots get new scopes the next time they sign in.

4. **Callback URL:** your public address followed by `/sso/callback`. It must match `PUBLIC_URL`
   exactly, including `https://` and with no trailing slash:
    - Production: `https://auth.example.com/sso/callback`
    - Local testing: `http://localhost:8080/sso/callback`
5. Save. Copy the **Client ID** and the **Secret Key**.

The **Secret Key** is a **Secret**. Store it in a password manager. If it leaks, regenerate it on the
same page and update `EVE_CLIENT_SECRET`.

## 2. Get Sovrel and check the image

Clone the repository and check out the release you want to run, so the compose file matches
the image. `<release>` below is a tag from the
[releases page](https://github.com/Thrainkrilleve/Sovrel/releases), usually the newest `v*` tag.
These pages are built from `main`, which can be ahead of that tag; a section says so when it is.

```bash
git clone https://github.com/Thrainkrilleve/Sovrel.git
cd Sovrel
git checkout <release>
```

Release tags are protected and can't be moved or deleted. The
[releases page](https://github.com/Thrainkrilleve/Sovrel/releases) lists them.

Sovrel itself runs from the signed release image: Compose pulls it. Two small images are built
on your server, outside that signature. The backup image (from `docker/backup/Dockerfile`) is
PostgreSQL's tools plus `age` and the AWS CLI. The `cloudflared` connector image (from
`docker/cloudflared/Dockerfile`) is built when you use a tunnel. Caddy and PostgreSQL are pulled
as published images.
Each release publishes the image to `ghcr.io/thrainkrilleve/sovrel` for `linux/amd64` and
`linux/arm64`, tagged with the version (the same `<release>` tag). The release workflow signs it
with [cosign](https://docs.sigstore.dev/). cosign is a small checker: it asks a public log whether
this repository's release workflow built that image from a `v*` tag. There is no key to download.
Check it before you run it:

```bash
cosign verify ghcr.io/thrainkrilleve/sovrel:<release> \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  --certificate-identity-regexp '^https://github.com/Thrainkrilleve/Sovrel/\.github/workflows/release\.yml@refs/tags/v'
```

A good result lists the signature and says the claims were validated. Any error means the image
was not built by the release workflow: don't run it. The output includes the image's
`docker-manifest-digest` (`sha256:…`), which the release notes also show. Each image also
carries an SBOM and a build provenance attestation
(`docker buildx imagetools inspect <image> --format '{{ json .Provenance }}'`).

Pin that digest in `.env` (next step) so the image you checked is the one you run, even if a
tag were ever pushed again:

```ini
SOVREL_IMAGE=ghcr.io/thrainkrilleve/sovrel@sha256:<digest from cosign verify>
```

Without `SOVREL_IMAGE`, Compose runs the release tag named in `docker-compose.yml`.

**v0.4.0 and older:** their `docker-compose.yml` builds the image on the server and has no
`SOVREL_IMAGE`. To run the signed image there, create `docker-compose.override.yml` next to it
(Compose reads it automatically; it needs Compose 2.24 or newer for `!reset`):

```yaml
services:
  sovrel:
    build: !reset null
    image: ghcr.io/thrainkrilleve/sovrel@sha256:<digest from cosign verify>
```

## 3. Fill in the settings

Copy the template:

```bash
cp .env.example .env
```

Generate the vault key, which encrypts every pilot's ESI token:

```bash
python3 -c "import secrets;print('1:'+secrets.token_hex(32))"
```

On Windows without Python, use PowerShell (cryptographically secure):

```powershell
$b = New-Object byte[] 32; [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b); '1:' + -join ($b | % { $_.ToString('x2') })
```

In `.env`, set at least:

| Setting | Value |
|---|---|
| `POSTGRES_PASSWORD` | A long random password, letters and digits only. The schema owner. |
| `POSTGRES_APP_PASSWORD` | A different long random password, letters and digits only. The role Sovrel runs as. |
| `VAULT_MASTER_KEYS` | `1:` followed by the 64 hex characters you just generated. **Back it up.** |
| `EVE_CLIENT_ID`, `EVE_CLIENT_SECRET` | From step 1 |
| `PUBLIC_URL` | The address pilots use, for example `https://auth.example.com` (`http://localhost:8080` for local testing) |
| `SOVREL_IMAGE` | Recommended: `ghcr.io/thrainkrilleve/sovrel@sha256:…`, the digest you checked in step 2 |

Compose refuses to start while any of the first six is empty, and names the missing one.

`docker-compose.yml` builds `DATABASE_URL` and `DATABASE_MIGRATE_URL` from the two passwords,
and sets `BIND_ADDR`, `TRUSTED_PROXIES` and `CF_HEADER_PEERS` itself. Every setting is
explained in [Configuration](Configuration.md).

**Back up `VAULT_MASTER_KEYS` now,** somewhere other than the server (a password manager). If you
lose it, every stored token is unreadable and every pilot must sign in again. The whole `.env`
file is **Secret**: restrict it to the account that runs Docker (`chmod 600 .env` on Linux).

**Backup key, before the first start.** The nightly job writes nothing until `BACKUP_AGE_RECIPIENT`
is set. It does not fall back to a plaintext dump. Build the backup image (this is the image
Compose builds on the server, not the signed Sovrel image), generate a key, and put only the
public recipient in `.env`. The full page is [Backups](Backups.md#before-you-update-an-existing-install).

```bash
docker compose build backup
mkdir -p backup-identity
docker compose run --rm --no-deps \
  -v "$PWD/backup-identity:/out" \
  --entrypoint age-keygen backup -o /out/key.txt
```

On Windows (PowerShell):

```powershell
docker compose build backup
New-Item -ItemType Directory -Force backup-identity | Out-Null
docker compose run --rm --no-deps -v "${PWD}/backup-identity:/out" --entrypoint age-keygen backup -o /out/key.txt
```

`backup-identity/key.txt` is the secret (`AGE-SECRET-KEY-PQ-1…`). Put that file in the password
manager. Do not commit it, do not leave it on the server, and do not put it in the environment
of the running backup service. It is not `VAULT_MASTER_KEYS`. The line `# public key: age1pq1…`
is the recipient (standard error also prints `Public key: age1pq1…`). Paste the whole value
after `# public key: ` into `.env` as `BACKUP_AGE_RECIPIENT`, then delete `backup-identity/`.

## 4. First start

```bash
docker compose up -d
docker compose logs -f sovrel
```

Compose pulls the Sovrel image and PostgreSQL. The backup image was built in the previous step.
Sovrel then waits for PostgreSQL to report healthy and creates its
tables. A healthy first start logs, in order:

```text
EVE SSO configured client_id=…
PostgreSQL connected and migrations verified
Sovrel core-api listening bind=0.0.0.0:8080 public_url=https://auth.example.com
New CCP SDE release detected; importing …
SDE import committed release=… types=… systems=…
```

The static data import takes 10–60 seconds. Until it finishes, items and systems show as numbers.
Sovrel is now on `http://localhost:8080`, on this machine only.

If it stops with an error instead, look it up in [Troubleshooting](Troubleshooting.md#server-wont-start).

## 5. Sign in and make yourself superadmin

1. Open `PUBLIC_URL` in a browser. EVE sends you back to `PUBLIC_URL/sso/callback`, so this
   works once that address reaches Sovrel: on a test install with `http://localhost:8080`, or
   after [step 6](#6-put-it-behind-https). To create the Cloudflare tunnel from Sovrel before
   that (step 6, Option A), sign in on the server with the
   [local admin account](Local-Admin.md) instead.
2. Choose **Sign in with EVE Online** and log in with your main character.
3. New accounts start as **Guest** with no admin rights. Promote your own account once, on the
   server (replace `Your Main Name`). The same line works in bash and PowerShell. A name with an
   apostrophe is safe: it is passed as data, not pasted into SQL.

```bash
docker compose exec sovrel core-api superadmin grant "Your Main Name"
```

The command prints that superadmin was granted. Refresh the page and the **Admin** section appears in the menu.
Only do this for people who should have full control. A superadmin bypasses every permission check.
The `is_main` match means a renamed alt is not enough. Then open **Security** and add a passkey
or security key: granting superadmin to anyone else from the web asks for it
([Admin MFA](Admin-MFA.md)).

## 6. Put it behind HTTPS

Sovrel speaks plain HTTP, and Compose publishes it on `127.0.0.1` only. Something in front of
it must provide HTTPS. Pick **one**.

### Option A: Cloudflare Tunnel (no open ports)

`cloudflared` runs as its own Compose service, with only the connector token: no vault key, no
database password, and no route to PostgreSQL. Sovrel can create the tunnel, its public
hostname and the DNS record for you. You need a domain whose DNS is on Cloudflare (the
domain's nameservers are Cloudflare's). You do not open any port on your router. Outbound
HTTPS from the server is enough; the connector calls out to Cloudflare.

Do this before step 5 if pilots will use the public name. Until the tunnel is up, EVE cannot
send them back to `https://auth.example.com`. On the server itself, `http://localhost:8080`
still works, which is how you create the tunnel: sign in there with the
[local admin account](Local-Admin.md), not with EVE.

1. Create a Cloudflare API token at <https://dash.cloudflare.com/profile/api-tokens>
   (**Create Token → Create Custom Token**) with these three permissions, and limit
   **Zone Resources** to the domain Sovrel will use:
    - Account › **Cloudflare Tunnel** › Edit
    - Zone › **DNS** › Edit
    - Zone › **Zone** › Read
2. In `.env`, set the address pilots will use, then run `docker compose up -d`:

    ```ini
    PUBLIC_URL=https://auth.example.com
    TRUST_CLOUDFLARE_IPS=true
    ```

    Compose already trusts the connector's address; you don't set `TRUSTED_PROXIES`.

3. On the server, open `http://localhost:8080`, sign in as a superadmin (or with the
   [local admin account](Local-Admin.md) at `/admin-login`) and open
   **Admin → Tunnel**.
   Enter the hostname (`auth.example.com`) and paste the API token, then **Create the tunnel**.
   If that name already has a DNS record, Sovrel stops and says so; choose **Replace the record**
   only if the old record can go (for example, it pointed at an older tunnel).
4. The page shows the connector token **once** and does not store it. Put it in
   `CLOUDFLARE_TUNNEL_TOKEN` in `.env` and run `docker compose up -d`. The public hostname's
   service is `http://sovrel:8080`. Open `https://auth.example.com` and sign in there from now on.

Sovrel stores the Cloudflare API token encrypted with the vault key, so changing the hostname
or removing the tunnel later doesn't need it again; paste a new one there to replace it. It
moves to the new key when you rotate the vault key. Sovrel does not start or stop `cloudflared`. **Remove** deletes the tunnel
and its DNS record at Cloudflare. Stop the connector with `docker compose stop cloudflared` if
Cloudflare says a connection is still up.

While `PUBLIC_URL` points at the tunnel, `http://localhost:8080` still works for admins on the
server itself, so you can't lock yourself out if the tunnel is down.

**Already have a tunnel?** Set `CLOUDFLARE_TUNNEL_TOKEN` to its connector token: the long
`eyJ...` string from the dashboard's install command, not the tunnel id. Set the public
hostname's service to `http://sovrel:8080` in the Cloudflare dashboard. There is no compose
profile for the tunnel; an empty token leaves the connector idle. Admin → Tunnel then stays
read only.

**Upgrading an install that ran cloudflared inside the sovrel container.** The public hostname's
service used to be `http://127.0.0.1:8080`, which was the API process in that same container.
The connector is now a different container, so that address is its own loopback and the tunnel
will not reach Sovrel. In the Cloudflare dashboard, set the public hostname's service to
`http://sovrel:8080`, keep `CLOUDFLARE_TUNNEL_TOKEN` in `.env`, and run `docker compose up -d`.
A tunnel created on Admin → Tunnel before this change still has the old origin at Cloudflare;
open Admin → Tunnel, save the hostname again (that rewrites the origin), copy the new connector
token into `CLOUDFLARE_TUNNEL_TOKEN`, and recreate the containers.

That `docker compose up` fails with `Pool overlaps with other one on this address space` while
the old `<project>_sovrel` network on `172.31.250.0/24` still exists, because the new edge
network uses the same subnet. Run `docker compose down`, then
`docker network rm <project>_sovrel`, then `docker compose up -d`. This compose file sets the
project name to `sovrel`, so the network is `sovrel_sovrel` unless the project name was
overridden.

### Option B: Caddy (built in, automatic certificates)

The compose file has a `caddy` profile that gets a certificate for your domain and forwards to
Sovrel. Point the domain's DNS at this server and open ports 80 and 443 to it, then in `.env`:

```ini
PUBLIC_URL=https://auth.example.com
SOVREL_DOMAIN=auth.example.com
```

```bash
docker compose --profile caddy up -d
```

Compose already trusts Caddy's address; you don't set `TRUSTED_PROXIES`. Keep using
`--profile caddy` on every later `docker compose up`, or set `COMPOSE_PROFILES=caddy` in `.env`.

### Option C: a reverse proxy you already run

A proxy on the same server (nginx, your own Caddy, Traefik) can forward to
`http://127.0.0.1:8080` (`SOVREL_PORT` in `.env` changes the port). It must send
`X-Forwarded-For` and `X-Forwarded-Proto`, for example in nginx:

```nginx
location / {
    proxy_pass http://127.0.0.1:8080;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
}
```

Connections to the published port reach Sovrel from the Docker network's gateway, which
Compose doesn't trust by default, so Sovrel ignores those headers until you list it. Sign in
and open **Admin → IT**: it shows that address as "Connecting peer". Put it in
`.env` and run `docker compose up -d`:

```ini
TRUSTED_PROXIES_EXTRA=<connecting peer>
```

Option B avoids this step.

**Whichever you choose:** `PUBLIC_URL` must be the exact address pilots type, and the EVE
application's callback must be `PUBLIC_URL/sso/callback`. After the switch, open
**Admin → IT**. It should report `Detected protocol: https` and no warnings.

## 7. Final checks

- [ ] `https://auth.example.com` loads, and **Sign in with EVE Online** works from a phone on mobile data (outside your network).
- [ ] **Admin → IT** shows Status `ok`, Database `connected`, an SDE release, protocol `https`, and no warnings.
- [ ] Linking an alt works: **Characters & Tokens → + Link Alt Character**.
- [ ] `VAULT_MASTER_KEYS`, the EVE secret, and the age backup secret key are in your password manager. The age key is not the vault key ([Backups](Backups.md)).
- [ ] `BACKUP_AGE_RECIPIENT` is set, and the `backup` service has written a `sovrel-….dump.age` file ([Backups](Backups.md)). An off-site copy is configured, or you have another copy of that encrypted file off the server.
- [ ] Sovrel comes back after a reboot. Every service has `restart: unless-stopped`, so this only needs Docker itself to start at boot (in Docker Desktop, turn on starting it when you sign in).

Done. Pilots can now sign in at your public address.
