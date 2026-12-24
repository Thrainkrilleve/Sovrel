// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

// The IT page's cheat sheet shows the commands of the install it runs on.
//   npm test

import { test } from "node:test";
import assert from "node:assert/strict";
import { commandsFor, policyCommand, withoutDocker } from "../src/lib/hostCommands.ts";

const all = (install) => commandsFor(install).groups.flatMap((g) => g.items.map((i) => i.cmd));

test("a Linux install shows sovrel commands, never Docker", () => {
  const cmds = all("bare-metal");
  assert.ok(cmds.length > 10);
  for (const c of cmds) {
    assert.doesNotMatch(c, /docker|core-api|installer/, c);
    assert.match(c, /^sudo /, c);
  }
  for (const want of ["sudo sovrel update", "sudo sovrel rollback", "sudo sovrel doctor", "sudo sovrel status"]) {
    assert.ok(cmds.includes(want), want);
  }
  assert.match(commandsFor("bare-metal").intro, /sudo/);
  assert.equal(policyCommand("bare-metal"), "sovrel update policy");
});

test("a Windows install shows sovrel commands, never Linux or Docker ones", () => {
  const cmds = all("windows");
  for (const c of cmds) {
    assert.doesNotMatch(c, /docker|core-api|installer|sudo|systemctl|\/(path|var|mnt)/, c);
    assert.match(c, /^(sovrel|Copy-Item) /, c);
  }
  for (const want of ["sovrel update", "sovrel rollback", "sovrel doctor", "sovrel backup", "sovrel components"]) {
    assert.ok(cmds.includes(want), want);
  }
  assert.match(commandsFor("windows").intro, /administrator/);
  assert.equal(policyCommand("windows"), "sovrel update policy");
  assert.deepEqual(["docker", "bare-metal", "windows", "other"].map(withoutDocker), [false, true, true, false]);
});

test("a Docker install shows Docker and installer commands", () => {
  const cmds = all("docker");
  assert.ok(cmds.some((c) => c.startsWith("docker compose ")));
  assert.ok(cmds.some((c) => c.includes("sovrel-installer") && c.endsWith(" rollback")));
  assert.ok(!cmds.some((c) => c.startsWith("sudo sovrel")));
  assert.match(commandsFor("docker").intro, /docker-compose\.yml/);
});

test("a build from source gets Docker's sheet, the documented default", () => {
  assert.deepEqual(commandsFor("other"), commandsFor("docker"));
});

test("each command is listed once per sheet, with a description", () => {
  for (const install of ["docker", "bare-metal", "windows"]) {
    const cmds = all(install);
    assert.equal(new Set(cmds).size, cmds.length, install);
    for (const g of commandsFor(install).groups) {
      assert.ok(g.group && g.items.length > 0);
      for (const i of g.items) assert.ok(i.what.trim().length > 0);
    }
  }
});
