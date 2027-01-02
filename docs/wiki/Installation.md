# Installation

There are three ways to run Sovrel. You get the same Sovrel each time, with PostgreSQL 18, daily
encrypted backups, and HTTPS through Caddy or a Cloudflare Tunnel if you want it.

| | Choose it when | Guide |
|---|---|---|
| **Docker** | You have Docker, or aren't sure. It's the default and the best tested. | This page |
| **Linux without Docker** (preview) | You have a Debian or Ubuntu server and don't want Docker on it, for example a small VPS. | [Linux without Docker](Linux.md) |
| **Windows without Docker** (preview) | Your server runs Windows Server 2022 or 2025 and you don't want Docker on it. | [Windows without Docker](Windows.md) |

*Preview* means it is new in v0.7.0 and has been used less than Docker. The Windows programs aren't
code-signed yet. Which systems we have tested is in
[Requirements](Requirements.md#what-we-have-tested).

**The rest of this page is for Docker.** The installer writes the two files Compose needs, so you
don't clone anything or generate keys by hand. Plan on about 20 minutes, and check the
[Requirements](Requirements.md) first: Docker with Compose 2.24 or newer.

1. [Register an EVE application](#1-register-an-eve-application)
2. [Run the installer](#2-run-the-installer)
3. [First start](#3-first-start)
4. [Put it behind HTTPS](#4-put-it-behind-https)
5. [Become superadmin with the setup link](#5-become-superadmin-with-the-setup-link)
6. [Final checks](#6-final-checks)

Pick how pilots will reach Sovrel before you start. EVE sends them back to `PUBLIC_URL`, so
signing in with EVE only works once that address reaches the server.

| Path | You need | `PUBLIC_URL` |
|---|---|---|
| Try it on your own PC | Nothing | `http://localhost:8080` |
| [Cloudflare Tunnel](#option-a-cloudflare-tunnel-no-open-ports) | A domain on Cloudflare. No open ports. | `https://auth.example.com` |
| [Built-in Caddy](#option-b-caddy-built-in-automatic-certificates) | Ports 80 and 443, and DNS pointing here | `https://auth.example.com` |
| [A proxy you already run](#option-c-a-reverse-proxy-you-already-run) | That proxy, forwarding to `127.0.0.1:8080` | `https://auth.example.com` |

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

## 2. Run the installer

Make an empty folder for Sovrel and start the installer in it. It's one line, the same in bash
and PowerShell:

```bash
mkdir sovrel && cd sovrel
docker run --rm -it --pull always -p 127.0.0.1:9000:9000 -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/thrainkrilleve/sovrel-installer:latest
```

On Linux, put `sudo` in front if your account isn't in the `docker` group.

It opens a menu in the terminal (arrow keys and Enter). Pick what suits you:

- **Use the browser page instead.** The installer prints a link. Open it in a browser on this
  computer, on Windows or a Linux desktop. On a server without a screen, run
  `ssh -L 9000:localhost:9000 you@server` on your PC first, then open the link there. The page
  works only on the computer the installer runs on, and only with that link. If something else already uses port
  9000, change the first number in `-p 127.0.0.1:9000:9000` (for example `9009:9000`); the
  printed link follows it.
- **Install Sovrel in this folder,** right there in the terminal.

Either way it asks for:

- the EVE application's **Client ID** and **Secret Key** (step 1),
- the address pilots will use (`PUBLIC_URL`),
- how HTTPS is provided: Cloudflare Tunnel, the built-in Caddy, your own proxy, or none for a
  test on your own PC,
- with the tunnel, the connector token if you already have one (leave it empty to create the
  tunnel from Sovrel later),
- optionally, who runs the site and how pilots reach them about their data, for the privacy
  page (`SITE_OPERATOR`, `SITE_CONTACT`; you can add them to `.env` later).

It writes three things into the folder: `docker-compose.yml`, `.env` and an empty `backups/`.
`.env` gets random database passwords, the vault key, the public half of a new backup key,
and a one-time setup token. With Caddy, it also sets
`COMPOSE_PROFILES=caddy`. With the tunnel, it sets `TRUST_CLOUDFLARE_IPS=true`. The files
belong to you, not root, and `.env` can only be read by you.

Then it shows two secrets **once**:

- the **backup secret key** (`AGE-SECRET-KEY-PQ-1…`), which is the only thing that can decrypt
  your backups. It is not written to any file.
- the **vault key** (`VAULT_MASTER_KEYS`, also in `.env`). If it's lost, every pilot has to sign
  in again.

Put both in a password manager, not on the server itself, and confirm. They are different keys,
and a restore needs both ([Backups](Backups.md)).

**A second, test install on the same computer** (the page's "Test install next to another
one", or `-e INSTALL_NAME=test` with `init`) gets its own containers, database, port and
network range, so it can't touch the first one. Use a separate folder. The installer picks a
free port from 8091 up unless you give one (`-e INSTALL_PORT=8093`), refuses a port another
container already uses, and moves a `http://localhost` address to that port. If another
install already runs on this Docker, an install without a name is refused, and the terminal
menu asks for a name and a port instead.

**Without the menus or the page,** the same image takes commands. Add `-e` answers for a run
without questions:

| Command | What it does |
|---|---|
| `init` | New install in this folder (asks, or reads `-e EVE_CLIENT_ID=… -e EVE_CLIENT_SECRET=… -e PUBLIC_URL=… -e HTTPS=…`) |
| `start` | Downloads the images and starts Sovrel, then waits until it's healthy |
| `status` | What's running, and the newest backup |
| `update [--check] [--yes]` | Update to this installer's release ([Upgrading](Upgrading.md)) |
| `backup` | A backup now, with its offsite copy |
| `backup-key` | A backup key pair for an install that has none. Needs `-it`: the secret key is shown once, on the terminal only |
| `restore [<name>] [--yes]` | With no name, the backups in the backup folder. With one, backs up the database as it is now, then replaces it with that backup ([Backups](Backups.md#restore)) |
| `logs [--tail N]` | Sovrel's log |
| `ui` | The browser page |
| `menu` | The menus |

For example: `docker run --rm -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/thrainkrilleve/sovrel-installer:latest status`.

`.env` is the place for every later change. [Configuration](Configuration.md) explains each
setting.

## 3. First start

The installer offers to start Sovrel when the install is written (**Start Sovrel** on the page,
or the menu's question). It downloads the signed images, starts them, and waits until every
service reports healthy. By hand, it's:

```bash
docker compose up -d
docker compose logs -f sovrel
```

The `migrate` service creates the tables as the schema owner and exits; then Sovrel starts. A
healthy first start logs, in order:

```text
EVE SSO configured client_id=…
PostgreSQL connected; the schema is current migration=…
No superadmin yet. Open this setup link and sign in with EVE to become superadmin: …
Sovrel core-api listening bind=0.0.0.0:8080 public_url=https://auth.example.com
New CCP SDE release detected; importing …
SDE import committed release=… types=… systems=…
```

The static data import takes 10–60 seconds. Until it finishes, items and systems show as
numbers. Sovrel is now on `http://localhost:8080`, only on the server itself. The backup service
takes its first backup right away. `docker compose ps` shows it as `healthy` once it's running.

If it stops with an error instead, the installer shows the error. Look it up in
[Troubleshooting](Troubleshooting.md#server-wont-start). A port that's already in use is the
most common one: set `SOVREL_PORT` in `.env` and start again.

## 4. Put it behind HTTPS

Sovrel speaks plain HTTP, and Compose publishes it on `127.0.0.1` only. Something in front of
it must provide HTTPS. Skip this step for a test on your own PC.

### Option A: Cloudflare Tunnel (no open ports)

`cloudflared` runs as its own Compose service, with only the connector token: no vault key, no
database password, and no route to PostgreSQL. You need a domain whose DNS is on Cloudflare.
You don't open any port on your router; the connector calls out to Cloudflare.

**With a connector token from the Cloudflare dashboard** (Zero Trust → Networks → Tunnels →
Create a tunnel, Cloudflared): give the tunnel a public hostname (`auth.example.com`) whose
service is `http://sovrel:8080`. The token is the long `eyJ…` string in the dashboard's install
command, not the tunnel id. If you gave it to the installer, you're done. Otherwise put it in
`CLOUDFLARE_TUNNEL_TOKEN` in `.env` and run `docker compose up -d`.

**Or let Sovrel create the tunnel.** Sovrel can make the tunnel, its public hostname and the
DNS record. Until the tunnel exists, EVE can't send you back to `https://auth.example.com`, so
sign in on the server with the [local admin account](Local-Admin.md) instead of EVE.

1. Create a Cloudflare API token at <https://dash.cloudflare.com/profile/api-tokens>
   (**Create Token → Create Custom Token**) with these three permissions, and limit
   **Zone Resources** to the domain Sovrel will use:
    - Account › **Cloudflare Tunnel** › Edit (also called **Cloudflare One Connector: cloudflared** › Write)
    - Zone › **DNS** › Edit
    - Zone › **Zone** › Read
2. Make the local admin account: `docker compose exec sovrel core-api admin init`.
3. On the server, open `http://localhost:8080/admin-login`, sign in, and open **Admin → Tunnel**.
   Enter the hostname (`auth.example.com`) and paste the API token, then **Create the tunnel**.
   If that name already has a DNS record, Sovrel stops and says so. Choose **Replace the record**
   only if the old record can go.
4. The page shows the connector token **once**. Put it in `CLOUDFLARE_TUNNEL_TOKEN` in `.env`
   and run `docker compose up -d`.

Sovrel stores the API token encrypted with the vault key, so changing the hostname or removing
the tunnel later doesn't need it again. **Remove** deletes the tunnel and its DNS record at
Cloudflare. While `PUBLIC_URL` points at the tunnel, `http://localhost:8080` still works on the
server itself, so a broken tunnel can't lock you out. More on the [Tunnel](Tunnel.md) page.

### Option B: Caddy (built in, automatic certificates)

Point the domain's DNS at the server and open ports 80 and 443 to it. If you chose `caddy` in
the installer, `.env` already has `COMPOSE_PROFILES=caddy`, and `docker compose up -d` started
Caddy. It gets the certificate for the address in `PUBLIC_URL` on its own. Otherwise set
`COMPOSE_PROFILES=caddy` in `.env` and run `docker compose up -d`.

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

Caddy (Option B) avoids this step.

**Whichever you choose:** `PUBLIC_URL` must be the exact address pilots type, and the EVE
application's callback must be `PUBLIC_URL/sso/callback`. Once you're signed in (next step),
open **Admin → IT**. It should report `Detected protocol: https` and no warnings.

## 5. Become superadmin with the setup link

Open the setup link the installer showed: `PUBLIC_URL/sso/setup?token=…`. It's also in
`docker compose logs sovrel` until it is used. Then choose **Sign in with EVE Online** and sign
in with your main character. That account becomes superadmin, and Sovrel sends you to
**Security** to add a passkey or security key. Admin actions ask for it ([Admin MFA](Admin-MFA.md)).

The link works **once**. After it is used, or while any account is superadmin, it does nothing,
and `SOVREL_SETUP_TOKEN` can be removed from `.env`. Open it in the browser you will sign in
with. It only works through `PUBLIC_URL`, so finish step 4 first.

A superadmin bypasses every permission check. Others get it from **Admin → Users**, which asks for that passkey.
Without the link (an install from before the installer), sign in with EVE first, then run on the
server, with your main character's exact name:

```bash
docker compose exec sovrel core-api superadmin grant "Your Main Name"
```

## 6. Final checks

- [ ] `https://auth.example.com` loads, and **Sign in with EVE Online** works from a phone on mobile data (outside your network).
- [ ] **Admin → IT** shows Status `ok`, Database `connected`, an SDE release, protocol `https`, and no warnings.
- [ ] Linking an alt works: **Characters & Tokens → + Link Alt Character**.
- [ ] The backup secret key, the vault key and the EVE secret are in your password manager.
- [ ] `docker compose ps` shows the `backup` service as `healthy`, and `backups/` has a `sovrel-….dump.age` file. An off-site copy is configured, or you keep another copy of that encrypted file off the server ([Backups](Backups.md#off-site-copy)).
- [ ] Sovrel comes back after a reboot. Every service has `restart: unless-stopped`, so this only needs Docker itself to start at boot (in Docker Desktop, turn on starting it when you sign in).

Done. Pilots can now sign in at your public address. Updates are the
installer's same one line ([Upgrading](Upgrading.md)).

## Advanced

### Check the images

Every release image is built and signed by the repository's release workflow with
[cosign](https://docs.sigstore.dev/). cosign asks a public log whether that workflow built the
image from a `v*` tag or from the Release button on `main`. Use cosign 3 or newer: cosign 2
doesn't find these signatures ("no signatures found"). There is no key to download. Checking the installer covers the compose
file inside it, which pins the Sovrel, backup and connector images by digest:

```bash
cosign verify ghcr.io/thrainkrilleve/sovrel-installer:<release> \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  --certificate-identity-regexp '^https://github.com/Thrainkrilleve/Sovrel/\.github/workflows/release\.yml@refs/(heads/main|tags/v[0-9][^/]*)$'
```

The same command checks `sovrel`, `sovrel-backup` and `sovrel-cloudflared`. A good result lists
the signature and says the claims were validated. Any error means the image was not built by
the release workflow: don't run it. Each image also carries an SBOM and a build provenance
attestation (`docker buildx imagetools inspect <image> --format '{{ json .Provenance }}'`).

### Install without the installer

Each release attaches `docker-compose.yml`, its cosign bundle `docker-compose.yml.sigstore.json`,
and `env.example`. Check the compose file before you use it:

```bash
cosign verify-blob docker-compose.yml --bundle docker-compose.yml.sigstore.json \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  --certificate-identity-regexp '^https://github.com/Thrainkrilleve/Sovrel/\.github/workflows/release\.yml@refs/(heads/main|tags/v[0-9][^/]*)$'
```

Save `env.example` as `.env` and fill in what it marks as required. The database passwords are
letters and digits only. The vault key is `1:` followed by 64 random hex characters:

```bash
python3 -c "import secrets;print('1:'+secrets.token_hex(32))"
```

On Windows without Python, in PowerShell:

```powershell
$b = New-Object byte[] 32; [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b); '1:' + -join ($b | % { $_.ToString('x2') })
```

Back the vault key up off the server. Make the
backup key as in [Backups](Backups.md#a-new-backup-key). Leave `SOVREL_SETUP_TOKEN` empty and use
`core-api superadmin grant` for step 5, or set it to 32 or more random letters and digits.

### From a git checkout

The repository's `docker-compose.yml` is for a checkout: it builds the backup and connector
images from the checkout instead of pulling them, so `main` works between releases. Copy
`.env.example` to `.env`, fill it in as above, and run `docker compose up -d --build`. Update
with `git pull` and the same command. Don't run the installer's `upgrade` in a checkout: it
refuses, because overwriting the tracked compose file would break the next `git pull`.

### Building Sovrel yourself

A `docker-compose.override.yml` next to the compose file can build Sovrel from your own source.
Give the build its own `image:` name. The release compose file pins Sovrel by digest, and
Compose can't tag a local build with a digest:

```yaml
services:
  sovrel:
    build: /path/to/your/Sovrel
    image: sovrel-local:latest
  migrate:
    image: sovrel-local:latest
    pull_policy: never
```

`migrate` runs the database migrations from the same image before Sovrel starts, so it must name
the same build; otherwise it runs the release's migrations and Sovrel refuses a schema that
doesn't match it.

See [Development](Development.md).
