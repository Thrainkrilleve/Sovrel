// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

// The IT page's cheat sheet of host commands, per install kind. No imports, so
// `node --test` runs scripts/host-commands.test.mjs against it without a build.

/** Mirrors `Install` in crates/core-api/src/install.rs; "bare-metal" is Linux without Docker. */
export type Install = "docker" | "bare-metal" | "windows" | "other";

export interface CommandGroup {
  group: string;
  items: { what: string; cmd: string }[];
}

export interface CommandSheetText {
  /** Where to run the commands. */
  intro: string;
  groups: CommandGroup[];
}

/** The installer, run in the install folder (Linux shell; in PowerShell, ${PWD} works as is). */
const INSTALLER =
  'docker run --rm -it -v "${PWD}:/work" -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/thrainkrilleve/sovrel-installer:latest';

const DOCKER: CommandSheetText = {
  intro:
    "Restores, backup copies and updates are done on the server, not here. Run these in the folder that holds Sovrel's docker-compose.yml, over SSH or on the server itself. They're the same on Linux and Windows. Restoring a backup is step by step in the Operations guide, under Backups.",
  groups: [
    {
      group: "Installer (installs made with it)",
      items: [
        { what: "Menus for everything below", cmd: INSTALLER },
        { what: "Check this install", cmd: `${INSTALLER} doctor` },
        {
          what: "Update to the newest release",
          cmd: `${INSTALLER.replace("--rm -it", "--rm -it --pull always")} update`,
        },
        { what: "Undo the last update", cmd: `${INSTALLER} rollback` },
        {
          what: "Automatic updates: patch releases, at night",
          cmd: `${INSTALLER} update policy patch --window 03:00-05:00`,
        },
        { what: "List the backups", cmd: `${INSTALLER} backup list` },
        {
          what: "Copy a backup out, still encrypted",
          cmd: `${INSTALLER} backup export <file>.dump.age /mnt/usb`,
        },
        { what: "Restore a backup", cmd: `${INSTALLER} restore <file>.dump.age` },
      ],
    },
    {
      group: "Status and logs",
      items: [
        { what: "What's running", cmd: "docker compose ps" },
        { what: "Sovrel's log, last hour", cmd: "docker compose logs --since 1h sovrel" },
        { what: "Follow Sovrel's log", cmd: "docker compose logs -f sovrel" },
        { what: "Backup log", cmd: "docker compose logs backup" },
        { what: "Tunnel log", cmd: "docker compose logs cloudflared" },
      ],
    },
    {
      group: "Backups",
      items: [
        { what: "Back up now", cmd: "docker compose exec backup sh /usr/local/bin/backup.sh now" },
        { what: "Stop Sovrel before a restore", cmd: "docker compose stop sovrel" },
        {
          what: "Restore an encrypted backup",
          cmd: "docker compose run --rm --no-deps -v /path/to/backup.key:/run/secrets/backup.key:ro --entrypoint /usr/local/bin/restore.sh backup /backups/<file>.dump.age",
        },
      ],
    },
    {
      group: "Updates",
      items: [
        { what: "Get the new release", cmd: "docker compose pull" },
        { what: "Start it", cmd: "docker compose up -d" },
      ],
    },
    {
      group: "Accounts",
      items: [
        { what: "Local admin account", cmd: "docker compose exec sovrel core-api admin status" },
        {
          what: "Clear an admin's second factor",
          cmd: 'docker compose exec sovrel core-api mfa-reset "Character Name"',
        },
      ],
    },
  ],
};

/**
 * The `sovrel` program's commands, for an install without Docker. `run` is how it is started
 * there; the rest is what differs between Linux and Windows.
 */
function sovrelSheet(o: {
  intro: string;
  run: string;
  key: string;
  copyBackup: string;
  updates: CommandGroup["items"];
}): CommandSheetText {
  const { run } = o;
  return {
    intro: o.intro,
    groups: [
      {
        group: "Status and checks",
        items: [
          { what: "What's running", cmd: `${run} status` },
          { what: "Check this install", cmd: `${run} doctor` },
          { what: "Repair the install", cmd: `${run} setup` },
        ],
      },
      {
        group: "Updates",
        items: [
          { what: "Update to the newest release", cmd: `${run} update` },
          { what: "Show what an update would do", cmd: `${run} update --check` },
          { what: "Undo the last update", cmd: `${run} rollback` },
          { what: "Move the database to a newer PostgreSQL", cmd: `${run} upgrade postgres` },
          ...o.updates,
          {
            what: "Automatic updates: patch releases, at night",
            cmd: `${run} update policy patch --window 03:00-05:00`,
          },
        ],
      },
      {
        group: "Logs",
        items: [
          { what: "Sovrel's log, newest 200 lines", cmd: `${run} logs -n 200` },
          { what: "Follow Sovrel's log", cmd: `${run} logs -f` },
          { what: "Backup log", cmd: `${run} logs --backup` },
          { what: "Update log", cmd: `${run} logs --update` },
          { what: "Tunnel log", cmd: `${run} logs --tunnel` },
          { what: "Caddy (HTTPS) log", cmd: `${run} logs --caddy` },
        ],
      },
      {
        group: "Backups",
        items: [
          { what: "Back up now", cmd: `${run} backup` },
          { what: "List the backups", cmd: `${run} restore` },
          { what: "Restore a backup", cmd: `${run} restore <file>.dump.age --key-file ${o.key}` },
          { what: "Copy a backup out, still encrypted", cmd: o.copyBackup },
        ],
      },
      {
        group: "Accounts",
        items: [
          { what: "Local admin account", cmd: `${run} admin status` },
          { what: "Clear an admin's second factor", cmd: `${run} mfa-reset "Character Name"` },
        ],
      },
    ],
  };
}

const LINUX = sovrelSheet({
  intro:
    "Restores, backup copies and updates are done on the server, not here. Run these on the server, over SSH or at its console. They need sudo: they read the install's settings and reach the database as root. Every command explains itself with --help.",
  run: "sudo sovrel",
  key: "/path/to/backup.key",
  copyBackup: "sudo cp /var/lib/sovrel/backups/<file>.dump.age /mnt/usb/",
  updates: [],
});

const WINDOWS = sovrelSheet({
  intro:
    "Restores, backup copies and updates are done on the server, not here. Run these on the server, in PowerShell opened with Run as administrator. Every command explains itself with --help.",
  run: "sovrel",
  key: "C:\\path\\to\\backup.key",
  copyBackup: "Copy-Item C:\\ProgramData\\Sovrel\\backups\\<file>.dump.age E:\\",
  updates: [{ what: "PostgreSQL, Caddy and cloudflared versions", cmd: "sovrel components" }],
});

/** Runs as a service of its own, without Docker. */
export function withoutDocker(install: Install): boolean {
  return install === "bare-metal" || install === "windows";
}

/** The cheat sheet for this install. `other` (built from source) gets Docker's, the default. */
export function commandsFor(install: Install): CommandSheetText {
  if (install === "windows") return WINDOWS;
  return install === "bare-metal" ? LINUX : DOCKER;
}

/** Where automatic updates are set, for the System Health rows. */
export function policyCommand(install: Install): string {
  return withoutDocker(install) ? "sovrel update policy" : "installer: update policy";
}
