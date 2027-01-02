<!-- SPDX-FileCopyrightText: 2026 Thrainkrilleve -->
<!-- SPDX-License-Identifier: AGPL-3.0-only -->

# Add-ons

Install, run and remove add-ons on a Sovrel server. Writing one is a separate page.

## Add-ons

**Admin → Add-ons** (`admin.addons.manage`) installs add-ons: features anyone can write that
run inside Sovrel, in a sandbox. An add-on is a WebAssembly component. It reaches only what it
declared and you approved: no files, no environment, no network beyond the hosts you approve,
and none of Sovrel's own tables.

An add-on can have its **own API, storage, pages, background jobs and network access** to the
hosts you approve, and, as its package asks and you approve, **read Sovrel's members**, **borrow
ESI** for characters that share it, and **post to a Discord channel** you pick.

### Installing

1. **Paste the add-on's link** and click **Read from link**, or **upload** its `.sovrel-addon` file.
   Nothing is installed yet. Links to paste for Sovrel's own add-ons, step by step:
   [the add-ons folder](https://github.com/Thrainkrilleve/Sovrel/tree/main/addons#readme).
2. **Read the review:** name, author, version and the signing key's fingerprint, then everything
   it asks for in plain words, and any problem. A package whose signature doesn't match its files,
   or whose code isn't a Sovrel add-on, can't be installed.
3. **Install.** It asks for your passkey. An unsigned package needs "I trust this package without
   a signature" ticked.

The first install remembers the signing key. An update signed by a different key is shown in red
and needs "Accept the new signing key"; only accept it if the author told you they changed keys.
An update lists what it asks for that the installed version didn't.

**Which links work** (from v0.7.1):

- an add-on's folder, repository or release page on GitHub: Sovrel takes the `.sovrel-addon` file from
  the project's latest release, or from the release you linked;
- a direct `https://` link to a `.sovrel-addon` file, on any public site.

A package can be 20 MB at most. v0.7.0 and older take only the direct link.

### Running

- Pilots reach an add-on at `/api/v1/addons/<slug>/...`. Sovrel checks the session first: Guests
  and signed-out visitors never reach it. The add-on is told who is calling (account, main
  character, State) and which of its own permissions they hold.
- Its permissions (`addon.<slug>.<code>`) appear in **Access Control** like any other; grant them
  to States or groups.
- **Pages** appear in the menu in the section the add-on names (Apps if it names none), only for
  pilots who hold the page's permission, and can be moved like any other page with
  **Customize menu**. A page opens at `/addons/<slug>/<page>` inside Sovrel, in a sandboxed frame:
  it can't read Sovrel's cookies or pages and has no network of its own.
- **Jobs** run on the schedule in the add-on's `[[jobs]]` (every minute at the shortest), only
  while it is on. Its card lists each job with when it last ran and next runs. A job that fails
  five times in a row is **paused** with its last error shown; **Resume** (or **Run now**) runs
  it at once. Installing an update resumes paused jobs.
- **Members:** an add-on that reads members ("Reads every member's main…") sees every member's
  main character, corporation, alliance, State and groups, and their characters. Members are
  active accounts outside the Guest State. Without it, an add-on sees only the pilot calling it.
- **ESI:** an add-on that borrows a category ("Borrows Location & ship access…") gets
  short-lived tokens for characters that share it. Pilots aren't asked, also not when an update
  borrows more, so check what it borrows before you approve it. A pilot can turn an add-on off on
  **Connected Services**, where it stays off, and see there how often it borrowed. A token covers only what the character shares now
  (Characters & Tokens), never a Guest's characters, and every loan is recorded (audit log
  `esi.token_lent`). The categories it borrows count as needed for automatic scope levels on
  Admin → Organisation.
- **Structures:** an add-on that reads structures ("Reads every corporation's structures…") sees the
  name, type, system, state, fuel and timers of every structure on the **Structures** page, except a
  holding corporation's. Its own page may show them to pilots you give its permission, and it can
  post them to its Discord channel, so check who can see both.
- **Discord:** an add-on that posts to Discord has a **Discord channel** field on its card: paste
  a webhook from the channel's Integrations → Webhooks. Until then its posts are refused. Posts
  go out under the add-on's name with mentions off, 30 a minute at most, and are audited
  (`addon.discord_posted`).
- **Network:** an add-on reaches only the hosts listed on its card ("Talks to …"), over https,
  at public addresses only, and never follows a redirect. Everything else is refused.
- **Limits:** 5 seconds per request and 60 per job, 64 MB of memory, 4 calls at once (requests
  and jobs together; other requests wait, then get 503, and a job is skipped until next time),
  1 MB per request and answer, storage up to the package's `storage.quota_mb`, and per network
  call 10 seconds and 5 MB, 600 calls a minute. A call that breaks a limit is stopped (504 or
  502 for a request, an error for a job); Sovrel and other add-ons keep running.
- **Log:** the add-on's own log lines and every stopped request, the last 1,000, under **Log** on
  its card.
- **Turn off** answers 404 on its API and keeps everything. **Remove** deletes its code and its
  permissions (with every grant of them) and keeps its data for 30 days, so installing it again
  brings the data back; tick "Delete its data now" to delete it at once.

Its data is in Sovrel's database, so every backup has it. Audit log: `addon.installed`,
`addon.updated`, `addon.enabled`, `addon.disabled`, `addon.uninstalled`, `addon.job_run`,
`addon.discord_set`, `addon.discord_posted`, `addon.lending_off`, `addon.lending_on`.

### Writing one

[Writing add-ons](Writing-Add-ons.md) covers the `sovrel-addon` kit, the Rust and TypeScript
templates, every host call, the limits and how to publish. The Sovrel image also has the kit's
commands (`docker compose exec sovrel core-api addon ...`), but no Rust or Node.js and a
read-only file system, so build and pack add-ons on another machine.

Three add-ons come with Sovrel's source: [R3V-Coin](../../addons/fleet-rewards) (coins for fleets,
spent in a store), [Fleet Activity](../../addons/fleet-activity) (a leaderboard with a weekly Discord
summary) and [Structure Fuel](../../addons/structure-fuel) (fuel and timers on one page, with alerts).
Each one's README says what it asks for and has the link to paste.
