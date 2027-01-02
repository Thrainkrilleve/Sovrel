# Configuration

Sovrel reads its settings from environment variables. With Docker Compose you put them in the
`.env` file next to `docker-compose.yml`, and run `docker compose up -d` after any change.
Compose recreates the containers whose settings changed; `docker compose restart` does not
pick up a changed `.env`.

Without Docker, they are in `/etc/sovrel/sovrel.env` on Linux and `C:\ProgramData\Sovrel\sovrel.env`
on Windows, and each secret is a file of its own. See *Changing a setting* for
[Linux](Linux.md#changing-a-setting) or [Windows](Windows.md#changing-a-setting).

## How Compose passes settings

The `sovrel` container doesn't read `.env` itself. Compose reads it and passes the settings
listed under `sovrel: environment:` in `docker-compose.yml`. So:

- **From `.env`:** `VAULT_MASTER_KEYS`, `EVE_CLIENT_ID`, `EVE_CLIENT_SECRET`, `PUBLIC_URL`,
  `SOURCE_URL`, `TRUST_CLOUDFLARE_IPS`, `HSTS_INCLUDE_SUBDOMAINS`, `CONSENT_POLICY_VERSION`,
  `AFFILIATION_INTERVAL_MINUTES`, the five `DISCORD_*` settings, the four `OIDC_*_PER_MINUTE`
  limits, `TELEMETRY_URL`, `UPDATE_CHECK`, `REPORTER_THRESHOLDS_FILE`, each
  `REPORTER_THRESHOLD_*` setting and `RUST_LOG`.
- **Built or fixed by the compose file:** `DATABASE_URL` and `DATABASE_MIGRATE_URL` (from
  `POSTGRES_APP_PASSWORD` and `POSTGRES_PASSWORD`), `BIND_ADDR`, `TRUSTED_PROXIES` (plus
  `TRUSTED_PROXIES_EXTRA`), `CF_HEADER_PEERS`, `TUNNEL_ORIGIN`, and `TUNNEL_CONNECTOR` and
  `TUNNEL_METRICS_URL` (both set when `CLOUDFLARE_TUNNEL_TOKEN` is). Values for these in `.env` are ignored.

The rest of `.env` configures Compose and the other services: `SOVREL_IMAGE`, the database
passwords, `CLOUDFLARE_TUNNEL_TOKEN` for the connector,
`SOVREL_PORT`, the `BACKUP_*` settings, and `OPS_DISCORD_WEBHOOK`. Those backup settings are passed to the `backup` service, not to `sovrel`.

## Secrets from files

Seven settings hold secrets: `DATABASE_URL`, `DATABASE_MIGRATE_URL`, `EVE_CLIENT_SECRET`, `VAULT_MASTER_KEYS`, `DISCORD_CLIENT_SECRET`, `DISCORD_BOT_TOKEN`, `SOVREL_SETUP_TOKEN`. Each can also come from a file, so the value
isn't in the process's environment (where `docker inspect` and `/proc/<pid>/environ` show it).
For each one, the first of these that is set wins:

1. `$CREDENTIALS_DIRECTORY/<name>`: a systemd credential (`LoadCredential=`), named in lower
   case with dashes, for example `vault-master-keys`.
2. `<NAME>_FILE`: the path to a file holding the value, for example
   `VAULT_MASTER_KEYS_FILE=/run/secrets/vault-master-keys` with Compose secrets.
3. `<NAME>`: the setting itself, as in `.env`.

Setting both `<NAME>_FILE` and `<NAME>` stops Sovrel at start with a message saying so. A line
break at the end of the file is ignored. The standard `docker-compose.yml` still passes these
through the environment; files are for your own override, a systemd unit, or running the
binary by hand. The same applies to `core-api superadmin`, `mfa-reset` and `admin`.

## Reference

| Variable | Required | Default | What it does |
|---|---|---|---|
| `DATABASE_URL` | **yes** | set by Compose | PostgreSQL connection string for the API role. Compose sets it to `postgres://sovrel_app:<POSTGRES_APP_PASSWORD>@postgres:5432/sovrel`. That role does not own the tables. **Secret** (contains the password). |
| `DATABASE_MIGRATE_URL` | for `migrate` | set by Compose | Connection string for the schema owner, used by `core-api migrate` (Compose's `migrate` service), which applies the migrations and exits before Sovrel starts. Compose sets it to `postgres://sovrel_owner:<POSTGRES_PASSWORD>@postgres:5432/sovrel` for that service only, so the running app never has it. Sovrel itself checks at start that the schema matches its release and refuses to start otherwise. Given to the app anyway (an older compose file), it still migrates at start, with a warning. **Secret.** |
| `VAULT_MASTER_KEYS` | **yes** | — | Encryption key(s) for stored ESI tokens, `1:<64 hex chars>`. Several keys are comma-separated: `1:<hex>,2:<hex>`. The highest version encrypts; all listed versions can decrypt. Also derives the key for sign-in cookies. **Secret. Back it up.** |
| `EVE_CLIENT_ID` | **yes** | none; Compose will not start until it is set | Client ID of your EVE application. Sign-in fails while it's empty (the IT page warns). |
| `EVE_CLIENT_SECRET` | **yes** | — | Secret Key of your EVE application. Sovrel won't start without it. **Secret.** |
| `PUBLIC_URL` | **yes** | — | The exact address pilots use (`http://localhost:8080` for local testing), without a trailing slash. Drives the SSO callback (`PUBLIC_URL/sso/callback`), the OIDC issuer, secure cookies (on when it starts with `https://`) and the cross-site check on sign-out and consent. |
| `SOURCE_URL` | no | `https://github.com/Thrainkrilleve/Sovrel` | Repository linked from the web UI so people using this install can get its source (AGPL section 13). Must be an `http` or `https` URL with no username or password. A value that isn't is ignored. |
| `SITE_OPERATOR`, `SITE_CONTACT` | no | unset | Who runs this site, and how pilots reach them about their data, for the privacy page: `the directors of Example Alliance`, `EVE mail to Example Director`. Unset, the page names the organisation at the top of Sovrel's tree. One line of plain text, at most 160 characters, without `$`, quotes, `\`, `#` or backticks; a value with them is left out with a warning in the log. The installers ask for both. |
| `BIND_ADDR` | no | set by Compose | Address and port Sovrel listens on inside its container. Compose sets `0.0.0.0:8080` and publishes the port on `127.0.0.1` only (see `SOVREL_PORT`). |
| `LISTEN` | no | unset | Bare metal (preview). Comma-separated listeners, each with the headers it trusts, replacing `BIND_ADDR`: `unix:/run/sovrel/caddy.sock?trust=xff,unix:/run/sovrel/tunnel.sock?trust=cf,127.0.0.1:8080`. `trust=proxies` (the default on TCP) applies `TRUSTED_PROXIES` as today; `none` (the default on a socket) trusts no header; `xff` takes the client from `X-Forwarded-For`, `cf` from `CF-Connecting-IP`, each ignoring the other. `xff` and `cf` on TCP need a loopback address. `mode=660` (octal) sets a socket's permissions. The tunnel's origin follows the `cf` listener unless `TUNNEL_ORIGIN` is set. Docker doesn't use it. |
| `TRUSTED_PROXIES` | no | set by Compose | Comma-separated IP ranges (CIDR) allowed to set `X-Forwarded-For` / `X-Forwarded-Proto`. Compose trusts loopback, the built-in Caddy (`172.31.250.10`) and the `cloudflared` connector (`172.31.250.11`), plus `TRUSTED_PROXIES_EXTRA`. Entries may be bare addresses (`10.0.0.5` means `10.0.0.5/32`). |
| `TRUSTED_PROXIES_EXTRA` | no | empty | Docker Compose: comma-separated addresses or ranges added to `TRUSTED_PROXIES`, for a proxy of your own. See [Installation, Option C](Installation.md#option-c-a-reverse-proxy-you-already-run). |
| `TRUST_CLOUDFLARE_IPS` | no | `false` | `true` when traffic arrives through Cloudflare. Sovrel then trusts `CF-Connecting-IP` for the real client IP, and keeps Cloudflare's published ranges updated daily. |
| `CF_HEADER_PEERS` | no | set by Compose | Peers, besides loopback and Cloudflare's own ranges, allowed to set `CF-Connecting-IP`. Compose sets the `cloudflared` connector's address. Caddy is a trusted proxy but is deliberately not listed, so it can't choose the client address with that header. Only used when `TRUST_CLOUDFLARE_IPS=true`. |
| `HSTS_INCLUDE_SUBDOMAINS` | no | `false` | `true` adds `includeSubDomains` to the HSTS header Sovrel sends over HTTPS. Set it only when every name under the parent domain is HTTPS. |
| `CLOUDFLARE_TUNNEL_TOKEN` | no | not set | Connector token for the tunnel: the long `eyJ...` string from Admin → Tunnel or from the Cloudflare dashboard's install command, not the tunnel id. Compose passes it only to the `cloudflared` service, a separate container; Sovrel itself never receives it. The public hostname's service must be `http://sovrel:8080`. Empty leaves the connector idle. While it is set, Admin → Tunnel is read only. **Secret.** |
| `CONSENT_POLICY_VERSION` | no | built in (`5`) | Version of the privacy policy that pilots agree to by signing in or sharing something. The default text covers background checks, the HR snapshot, and apps and add-ons. Leave it unset unless you change that text; then set a higher number. A number below the built-in one is ignored. Pilots see the new version at their next sign-in. |
| `DISCORD_CLIENT_ID` | for Discord | not set | Application ID of your Discord app (Developer Portal → General Information). Discord sync is on only when all four `DISCORD_*` settings below are set. |
| `DISCORD_CLIENT_SECRET` | for Discord | not set | OAuth2 client secret of that app. **Secret.** |
| `DISCORD_BOT_TOKEN` | for Discord | not set | The app's bot token (Bot → Reset Token). **Secret.** |
| `DISCORD_GUILD_ID` | for Discord | not set | ID of your Discord server (Developer Mode on, right-click the server → Copy Server ID). |
| `DISCORD_SET_NICKNAMES` | no | `true` | `false` stops Sovrel setting members' server nicknames to their main character's name. |
| `AFFILIATION_INTERVAL_MINUTES` | no | `60` | How often each character's corporation and alliance are re-checked, 60 to 1440. CCP caches this data for an hour, so lower values wouldn't help. A pilot who leaves the corporation loses access within this interval plus up to an hour (the IT page shows the worst case). Raise it only for very large installs. |
| `OIDC_AUTHORIZE_PER_MINUTE` | no | `30` | How many `/oauth/authorize` requests one client IP may make in a minute. Separate from the EVE sign-in limit. 1 to 10000. |
| `OIDC_TOKEN_PER_MINUTE` | no | `120` | How many `/oauth/token` and `/oauth/revoke` requests one client id from one IP may make in a minute. 1 to 10000. |
| `OIDC_TOKEN_IP_PER_MINUTE` | no | `60` | How many of those requests one IP may make in a minute, whatever client id it sends. Stops a caller from rotating ids to force a password hash on every try. 1 to 10000. |
| `OIDC_JWKS_PER_MINUTE` | no | `60` | How many `/oauth/jwks` requests one client IP may make in a minute. 1 to 10000. |
| `TELEMETRY_URL` | no | the project's receiver | Where the opt-in daily usage report goes. `off` disables it for this install, whatever the switch on the IT page says. Any other value must be an `https://` URL with no username or password, or Sovrel won't start. Nothing is sent until a superadmin turns the report on. See [Telemetry](Telemetry.md). |
| `UPDATE_CHECK` | no | `on` | Every six hours, and on Refresh on the IT page, Sovrel asks GitHub for the latest Sovrel release, and the IT page says when a newer one is out. Nothing about this install is sent. `off` stops it. See [Telemetry → Update check](Telemetry.md#update-check). |
| `UPDATE_POLICY`, `UPDATE_WINDOW` | no | `off`, any hour | Docker Compose: automatic updates, written by the installer's `update policy`. `off`, `patch` or `all`, and the hours in UTC when they may run, for example `03:00-05:00`. See [Upgrading → Automatic updates](Upgrading.md#automatic-updates). |
| `REPORTER_THRESHOLDS_FILE` | no | unset | Optional. Path to a JSON file of background-check thresholds. Set these on Admin → Background Checks instead. See [Background-check thresholds](#background-check-thresholds). |
| `REPORTER_THRESHOLD_*` | no | unset | Optional. One background-check threshold. The name is `REPORTER_THRESHOLD_` plus the key in capitals, for example `REPORTER_THRESHOLD_CORP_HOP_DAYS`. A variable wins over the file. A value saved on the Admin page wins over both. Empty is unset. |
| `BACKUP_DIR` | no | `./backups` | Docker Compose: the folder the `backup` service writes daily database backups to. The files are age-encrypted. See [Backups](Backups.md). |
| `BACKUP_HOUR` | no | `3` | Docker Compose: the hour (UTC, 0 to 23) of the daily backup. |
| `BACKUP_KEEP_DAYS` | no | `14` | Docker Compose: daily backups older than this many days are deleted; the newest three always stay. A file whose name is not a daily backup is not deleted. |
| `BACKUP_AGE_RECIPIENT` | for production backups | unset | age public recipient (`age1pq1…`, the long post-quantum key). The backup service can encrypt and cannot decrypt. Without this or `BACKUP_AGE_RECIPIENT_FILE`, the job writes nothing. **Not a secret.** The matching secret key is. |
| `BACKUP_AGE_RECIPIENT_FILE` | no | unset | Path inside the backup container of a file that holds the recipient and not the secret key. Used instead of `BACKUP_AGE_RECIPIENT` when set. Mount the file yourself. |
| `BACKUP_ALLOW_PLAINTEXT` | no | unset | `1` writes an unencrypted `.dump` and never uploads it. Development only. |
| `BACKUP_S3_ENDPOINT` | for off-site copy | unset | S3 API endpoint. `https` required. Example for R2: `https://<account-id>.r2.cloudflarestorage.com`. |
| `BACKUP_S3_BUCKET` | for off-site copy | unset | Bucket name. Together with the endpoint and both keys, or all four empty. |
| `BACKUP_S3_PREFIX` | no | empty | Key prefix inside the bucket. No leading slash. |
| `BACKUP_S3_REGION` | no | `auto` | `auto` for Cloudflare R2. A region name for a store that requires one. |
| `BACKUP_S3_ACCESS_KEY_ID` | for off-site copy | unset | Access key id. **Secret.** |
| `BACKUP_S3_SECRET_ACCESS_KEY` | for off-site copy | unset | Secret access key. **Secret.** |
| `BACKUP_S3_KEEP_DAYS` | no | `BACKUP_KEEP_DAYS` | Remote daily objects older than this are deleted. `0` turns the day limit off. The newest three stay. |
| `BACKUP_S3_KEEP_COUNT` | no | unset | Also keep at most this many remote daily objects. At least 3. Unset means no count limit. |
| `BACKUP_S3_ALLOW_HTTP` | no | unset | `1` allows an `http://` endpoint. Local tests only. |
| `OPS_DISCORD_WEBHOOK` | no | unset | Discord webhook for backup events. Passed only to the backup container. `https://discord.com/api/webhooks/<id>/<token>`. **Secret.** |
| `RUST_LOG` | no | `core_api=info,esi_engine=info,tower_http=info,sqlx=warn` | Log detail. See [Operations → Logs](Server-Health.md#logs). |
| `SOVREL_IMAGE` | no | the image `docker-compose.yml` pins | Docker Compose: a different Sovrel image to run, such as your own build. The release's compose file already pins the signed image by digest, so most installs leave this unset ([Installation → Check the images](Installation.md#check-the-images)). |
| `SOVREL_SETUP_TOKEN` | no | — | The one-time setup link `PUBLIC_URL/sso/setup?token=…`: the first EVE sign-in through it becomes superadmin. 32 to 128 letters, digits, `-` or `_`; the installer writes one. It does nothing once used or while a superadmin exists ([Installation, step 5](Installation.md#5-become-superadmin-with-the-setup-link)). **Secret** until used. |
| `COMPOSE_PROFILES` | no | — | Docker Compose itself reads it. `caddy` starts the built-in Caddy on every `docker compose up`. |
| `POSTGRES_PASSWORD` | **yes** | — | Docker Compose: password of the schema owner (`sovrel_owner`) of the bundled PostgreSQL. Letters and digits only. Takes effect only when the database volume is first created. **Secret.** |
| `POSTGRES_APP_PASSWORD` | **yes** | — | Docker Compose: password of the role Sovrel runs as (`sovrel_app`). Letters and digits only. Takes effect only when the database volume is first created. **Secret.** |
| `SOVREL_PORT` | no | `8080` | Docker Compose: the port on `127.0.0.1` where Sovrel is published on this machine. |

## Background-check thresholds

The public build ships with no rules enabled, so reports stay empty until an admin adds some.
Build rules, or add the optional starter pack, under Admin → Background Checks → Rules. The
starter pack stays off until you enable it. Packs import and export as JSON. Set the thresholds
on the same page. No files needed.

The page starts with values a typical corporation can run with. Change any of them there and
save. The next check run uses what you saved.

Build detection rules under Admin → Background Checks → Rules. No code needed. They are stored
as data in your database, and you never need to publish them. See
[Development](Development.md#background-check-checks).

These are starting values, meant to be tuned. They are not a finished setup for every corporation.

| Setting | Starting value |
|---|---|
| Medium donation (`isk_medium_amount`) | 1,000,000,000 ISK |
| Hostile standing (`hostile_standing_max`) | -5 |
| Friendly standing (`friendly_standing_min`) | +5 |
| Hostile mail window (`hostile_mail_days`) | 90 days |
| Member report window (`member_report_days`) | 90 days |
| Applicant background (`applicant_background_days`) | 365 days |
| Corporation hop (`corp_hop_days`) | 30 days |
| Lookup batch (`lookup_batch`) | 100 characters |
| Lookup refresh (`lookup_refresh_days`) | 7 days |
| Corporation cluster (`corp_cluster_min_characters`) | 3 characters |

A player donation of at least the Medium amount is rated Medium. Standings run from -10 to 10.
At or below the hostile line counts as hostile, and at or above the friendly line counts as
friendly. For members, the report and the hostile-mail check use the windows above. Applicants
are checked on everything, and items older than the background window are listed apart. A
corporation stay shorter than the hop length counts as a hop. Lookup batch and refresh control
how quickly public data on outside characters is filled in. A cluster is that many outside
characters in one corporation.

A value saved on the page wins over an environment variable. An environment variable wins over
the file. The file wins over the starting value. A bad file or variable still stops Sovrel
from starting.

<details>
<summary>Advanced: config-as-code</summary>

Use this when the numbers should live in a file or in the environment, not only on the page.
Keep the file and `.env` out of git.

**A JSON file** outside the repository, named by `REPORTER_THRESHOLDS_FILE`. With Compose,
mount the file into the container (a volume in `docker-compose.override.yml`) and set the
variable to that path inside the container. The file is an object of threshold name to
number. Keys you leave out stay on the starting value, unless the page has saved that key.
An unknown key, or a number out of range, stops Sovrel from starting.

```json
{
  "isk_medium_amount": 500000000,
  "corp_hop_days": 14
}
```

**Environment variables**, one per key: `REPORTER_THRESHOLD_` plus the key in capitals.
`REPORTER_THRESHOLD_CORP_HOP_DAYS=14`. When the same key is in the file and a variable, the
variable wins. Standings are -10 to 10. Every other threshold is zero or greater.

The keys are `isk_medium_amount`, `hostile_standing_max`, `friendly_standing_min`,
`hostile_mail_days`, `member_report_days`, `applicant_background_days`, `corp_hop_days`,
`lookup_batch`, `lookup_refresh_days` and `corp_cluster_min_characters`.

</details>

## Common setups

These go in `.env`, on top of the settings every install needs
([Installation, step 2](Installation.md#2-run-the-installer)).

**Local testing on your own PC**

```ini
PUBLIC_URL=http://localhost:8080
```

Always browse to `http://localhost:8080`, not `http://127.0.0.1:8080`. Browsers treat them as
different sites, so sign-in breaks if you mix them.

**Built-in Caddy** (`docker compose --profile caddy up -d`)

```ini
PUBLIC_URL=https://auth.example.com
TRUST_CLOUDFLARE_IPS=false
```

**Cloudflare Tunnel** (the `cloudflared` service)

```ini
PUBLIC_URL=https://auth.example.com
TRUST_CLOUDFLARE_IPS=true
CLOUDFLARE_TUNNEL_TOKEN=<connector token>
```

Compose already trusts Caddy and the connector, so neither needs `TRUSTED_PROXIES`.

**A reverse proxy you already run:** set `PUBLIC_URL`, and the proxy's address in
`TRUSTED_PROXIES_EXTRA`, as in
[Installation, Option C](Installation.md#option-c-a-reverse-proxy-you-already-run).

## Discord

1. In the [Discord Developer Portal](https://discord.com/developers/applications), create an
   application. Under **OAuth2 → Redirects**, add `PUBLIC_URL/discord/callback`
   (for example `https://auth.example.com/discord/callback`).
2. Under **Bot**, reset and copy the token. No privileged intents are needed.
3. Put the four `DISCORD_*` settings in `.env` and run `docker compose up -d`.
4. Open **Admin → Access Control**. If the bot isn't in your server yet, the banner there has an
   **Invite the bot** link with the right permissions (Manage Roles, Manage Nicknames, Create
   Instant Invite).
5. In Discord, **Server Settings → Roles**: drag the bot's role **above** every role Sovrel should
   hand out. Roles above it show as "(above the bot's role)" in Sovrel and can't be picked.
6. In Access Control, pick a Discord role on a State or Group. Pilots link their account on
   **Connected Services**.

Sovrel only adds or removes the roles you've mapped to a State or Group; other roles members have
are left alone. A bot can never change the server owner's nickname, so the owner sees "Nickname
not set"; that's harmless.

## Sign in with Sovrel (OIDC)

There is no extra setting for this. The issuer other apps use is `PUBLIC_URL`. Signing keys are
created by Sovrel and sealed with `VAULT_MASTER_KEYS`; losing that key means Sovrel can no longer
sign ID tokens until you rotate the signing key on **Admin → OIDC Clients** (which needs the
vault key that is running now).

Register each app on **Admin → OIDC Clients**. The steps and an example client are in
[Operations → OIDC clients](Access-Control.md#oidc-clients-sign-in-with-sovrel).

## Checking your settings

Sign in as a superadmin and open **Admin → IT**. It shows the public URL, the callback
Sovrel expects, the imported static data release, and how it sees your connection: client IP,
protocol, and whether your proxy is trusted. It also warns about common mistakes. Every warning
is explained in [Troubleshooting → IT page warnings](Troubleshooting.md#it-page-warnings).

The server log never prints secrets. At startup it logs the EVE client id, never the secret.
