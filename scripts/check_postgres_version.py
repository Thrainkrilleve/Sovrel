#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

"""Require the same PostgreSQL version everywhere the repository names one.

docker-compose.yml decides. Dependabot moves the compose files, but not the tags inside
`docker run` lines, scripts and docs, and the backup image must never have an older pg_dump
than the server. A tag with only a major (`postgres:18-alpine`, in the development guide)
needs the right major. So does PG_MAJOR, which an install without Docker gets.

Sample text in the Rust tests and the changelog's history are not checked.
"""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TAG = re.compile(r"\bpostgres:(\d+)(?:\.(\d+))?-alpine\b")
SKIP = ("crates/", "CHANGELOG.md", "scripts/check_postgres_version.py")
SITE = "crates/core-api/src/host/site.rs"


def problems(files: dict[str, str]) -> list[str]:
    server = re.search(r"^\s*image: postgres:(\d+)\.(\d+)-alpine\b", files["docker-compose.yml"], re.M)
    if not server:
        return ["docker-compose.yml: no `image: postgres:<major>.<minor>-alpine` line"]
    major, minor = server.groups()
    found = []
    for path, text in sorted(files.items()):
        if path.startswith(SKIP):
            continue
        for number, line in enumerate(text.splitlines(), 1):
            for tag in TAG.finditer(line):
                if tag[1] != major or tag[2] not in (None, minor):
                    found.append(f"{path}:{number}: {tag[0]}, but docker-compose.yml runs {major}.{minor}")
    if not re.search(rf"^pub const PG_MAJOR: u32 = {major};$", files[SITE], re.M):
        found.append(f"{SITE}: PG_MAJOR is not {major}, the major docker-compose.yml runs")
    return found


def self_test() -> None:
    good = {
        "docker-compose.yml": "    image: postgres:18.7-alpine\n",
        "docker/backup/Dockerfile": "FROM postgres:18.7-alpine@sha256:ab\n",
        "docs/dev.md": "docker run postgres:18-alpine\n",
        "crates/x/src/lib.rs": '"postgres:17.1-alpine"\n',
        SITE: "pub const PG_MAJOR: u32 = 18;\n",
    }
    assert problems(good) == []
    for path, text in (
        ("docker/backup/Dockerfile", "FROM postgres:18.6-alpine@sha256:ab\n"),
        ("docs/dev.md", "docker run postgres:17-alpine\n"),
        (SITE, "pub const PG_MAJOR: u32 = 19;\n"),
        ("docker-compose.yml", "    image: postgres:18.8-alpine\n"),
        ("docker-compose.yml", "    image: postgres\n"),
    ):
        assert problems({**good, path: text}), (path, text)


def main() -> int:
    self_test()
    names = subprocess.run(
        ["git", "ls-files", "-z"], cwd=ROOT, check=True, capture_output=True
    ).stdout.decode().split("\0")
    files = {}
    for name in filter(None, names):
        try:
            files[name] = (ROOT / name).read_text(encoding="utf-8")
        except (UnicodeDecodeError, FileNotFoundError, IsADirectoryError):
            continue
    found = problems(files)
    for line in found:
        print(line, file=sys.stderr)
    if not found:
        print("Every PostgreSQL version matches docker-compose.yml.")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
