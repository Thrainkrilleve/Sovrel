#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

"""Decide whether a CI job has anything to do for a diff.

Exit 0 when the job should run. Exit 2 when the diff cannot affect it, so the
workflow can succeed without doing the work. A docs-only change still reports
the required check names as success.

Unknown or empty input means run. That covers a new branch and a schedule.
"""

from __future__ import annotations

import argparse
import sys

WORKFLOW = ".github/workflows/"
# The starter and the OpenAPI file are compared with the code by Rust tests.
RUST_PREFIXES = ("crates/", "migrations/", "addons/", "examples/addons/starter/")
RUST_FILES = {"Cargo.toml", "Cargo.lock", "deny.toml", "docs/openapi-read-api.yaml"}
WEB_PREFIXES = ("web/",)
DOCKER_PREFIXES = ("docker/",)
DOCKER_FILES = {
    "Dockerfile",
    "Cargo.toml",
    "Cargo.lock",
    "web/package.json",
    "web/package-lock.json",
}


def _hits(path: str) -> set[str]:
    hit: set[str] = set()
    if path.startswith(WORKFLOW):
        hit.update(("app", "deps"))
    if path.startswith(("docker/backup/", "crates/backup/")) or path in {
        "docker-compose.yml",
        "Cargo.toml",
        "Cargo.lock",
        "scripts/test-backup-roundtrip.sh",
        ".github/workflows/ci.yml",
    }:
        hit.add("backup")
    if path.startswith(("docker/backup/", "docker/installer/", "docker/postgres/", "crates/installer/", "crates/setup/", "crates/backup/")) or path in {
        "docker-compose.yml",
        ".env.example",
        ".dockerignore",
        "Cargo.toml",
        "Cargo.lock",
        "scripts/test-installer.sh",
        "scripts/test-installer-update.sh",
        "scripts/release_compose.py",
        "scripts/compose_inline.py",
        ".github/workflows/ci.yml",
    }:
        hit.add("installer")
    # The bare-metal tarball: its build, install.sh, and what most often breaks a binary on an
    # older distribution (dependencies, the start-up commands). Other Rust changes are covered
    # by the app job here and by the release workflow's own build.
    if path.startswith(("docker/linux/", "docker/postgres/", "migrations/", "crates/core-api/src/host/", "crates/setup/", "crates/release-verify/", "crates/backup/")) or path in {
        "Cargo.toml",
        "Cargo.lock",
        "crates/core-api/src/main.rs",
        "crates/core-api/src/tunnel.rs",
        "scripts/test-linux-tarball.sh",
        "scripts/test-linux-setup.sh",
        "scripts/test-linux-update.sh",
        ".github/workflows/ci.yml",
        ".github/workflows/release.yml",
    }:
        hit.add("linux")
    # The Windows zip: its build, install.ps1, the add-on engine it tests, and what most often
    # breaks a Windows build (dependencies, start-up, backups, platform code under host/).
    if path.startswith(("packaging/windows/", "migrations/", "crates/core-api/src/host/", "crates/core-api/src/addons/", "crates/backup/", "crates/winsvc/", "crates/setup/", "addons/", "examples/addons/starter/")) or path in {
        "Cargo.toml",
        "Cargo.lock",
        ".gitattributes",
        "crates/core-api/Cargo.toml",
        "crates/core-api/src/main.rs",
        "crates/core-api/src/listen.rs",
        "crates/core-api/src/tunnel.rs",
        "scripts/test-windows-zip.ps1",
        "scripts/test-windows-services.ps1",
        "scripts/test-windows-setup.ps1",
        "scripts/test-windows-update.ps1",
        ".github/workflows/ci.yml",
        ".github/workflows/release.yml",
    }:
        hit.add("windows")
    if path in {".github/workflows/codeql.yml", ".github/workflows/trivy.yml"}:
        hit.add("docker")
    if path.startswith(RUST_PREFIXES) or path in RUST_FILES:
        # The API embeds web/dist, so a Rust change still builds the frontend,
        # and a frontend change still runs the Rust tests.
        hit.update(("app", "deps"))
    if path.startswith(WEB_PREFIXES):
        hit.add("app")
    if path.startswith(DOCKER_PREFIXES) or path in DOCKER_FILES:
        hit.add("docker")
    return hit


def job_needed(job: str, paths: list[str]) -> bool:
    if not paths:
        return True
    return any(job in _hits(path) for path in paths)


def self_test() -> None:
    docs = ["docs/security/ci.md", "docs/wiki/Operations.md"]
    assert not job_needed("app", docs)
    assert not job_needed("deps", docs)
    assert not job_needed("docker", docs)
    assert job_needed("app", ["crates/core-api/src/main.rs"])
    assert job_needed("app", ["addons/fleet-rewards/src/lib.rs"])
    assert job_needed("app", ["docs/openapi-read-api.yaml"])
    assert job_needed("app", ["examples/addons/starter/src/lib.rs"])
    assert job_needed("windows", ["addons/structure-fuel/src/watch.rs"])
    assert job_needed("app", ["web/src/pages/Groups.tsx"])
    assert job_needed("deps", ["Cargo.lock"])
    assert not job_needed("deps", ["web/src/pages/Groups.tsx"])
    assert job_needed("docker", ["Dockerfile"])
    assert job_needed("docker", ["docker/ci-runner/Dockerfile"])
    assert job_needed("docker", [".github/workflows/trivy.yml"])
    assert not job_needed("docker", [".github/workflows/ci.yml"])
    assert job_needed("app", [".github/workflows/ci.yml"])
    assert job_needed("backup", ["docker/backup/backup.sh"])
    assert job_needed("backup", ["crates/backup/src/run.rs"])
    assert job_needed("backup", ["docker-compose.yml"])
    assert job_needed("backup", [".github/workflows/ci.yml"])
    assert not job_needed("backup", ["docs/wiki/Backups.md"])
    assert not job_needed("backup", ["crates/core-api/src/main.rs"])
    assert job_needed("installer", ["docker/installer/sovrel-install.sh"])
    assert job_needed("installer", [".env.example"])
    assert job_needed("installer", ["docker/backup/backup.sh"])
    assert not job_needed("installer", ["docs/wiki/Installation.md"])
    assert not job_needed("installer", ["crates/core-api/src/main.rs"])
    assert job_needed("installer", ["crates/installer/src/update.rs"])
    assert job_needed("installer", ["crates/setup/src/lib.rs"])
    assert job_needed("installer", ["scripts/test-installer-update.sh"])
    assert job_needed("linux", ["docker/linux/install.sh"])
    assert job_needed("linux", ["Cargo.lock"])
    assert job_needed("linux", ["scripts/test-linux-tarball.sh"])
    assert job_needed("linux", ["scripts/test-linux-setup.sh"])
    assert job_needed("linux", ["crates/core-api/src/host/setup.rs"])
    assert job_needed("linux", ["crates/setup/src/lib.rs"])
    assert job_needed("linux", ["scripts/test-linux-update.sh"])
    assert job_needed("linux", ["crates/release-verify/src/lib.rs"])
    assert job_needed("linux", ["crates/backup/src/notify.rs"])
    assert job_needed("linux", [".github/workflows/release.yml"])
    assert not job_needed("linux", ["web/src/pages/Groups.tsx"])
    assert not job_needed("linux", ["docs/wiki/Installation.md"])
    assert job_needed("windows", ["packaging/windows/install.ps1"])
    assert job_needed("windows", ["scripts/test-windows-zip.ps1"])
    assert job_needed("windows", ["scripts/test-windows-services.ps1"])
    assert job_needed("windows", ["scripts/test-windows-setup.ps1"])
    assert job_needed("windows", ["scripts/test-windows-update.ps1"])
    assert job_needed("windows", ["crates/setup/src/lib.rs"])
    assert job_needed("windows", ["crates/winsvc/src/sys.rs"])
    assert job_needed("windows", ["crates/core-api/src/addons/runtime.rs"])
    assert job_needed("windows", ["Cargo.lock"])
    assert job_needed("windows", [".github/workflows/release.yml"])
    assert not job_needed("windows", ["web/src/pages/Groups.tsx"])
    assert not job_needed("windows", ["docs/wiki/Installation.md"])
    assert job_needed("app", [])
    print("ci_scope self-test ok")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--job", choices=("app", "deps", "docker", "backup", "installer", "linux", "windows"))
    parser.add_argument("--all", action="store_true")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return 0
    if args.job is None:
        parser.error("--job is required")
    if args.all:
        return 0
    paths = [line.strip() for line in sys.stdin if line.strip()]
    if job_needed(args.job, paths):
        return 0
    print(f"No {args.job} inputs in this diff.", file=sys.stderr)
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
