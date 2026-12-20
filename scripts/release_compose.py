#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only
"""The release's docker-compose.yml, made from the repository's copy.

The repository's copy builds the backup and cloudflared images from the checkout, so `main`
never asks for images that are not published yet. The release's copy pulls all three signed
images, each pinned by digest, and needs no checkout.

    release_compose.py check v0.7.0
        exit 1 unless the three image tags in docker-compose.yml are v0.7.0
    release_compose.py write v0.7.0 OUT --sovrel sha256:.. --backup sha256:.. --cloudflared sha256:..
        write the release's compose file to OUT
    release_compose.py write v0.7.0 OUT --local
        the same without digests, for images built on this machine (the CI installer test)
"""
import argparse
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
COMPOSE = ROOT / "docker-compose.yml"
REGISTRY = "ghcr.io/thrainkrilleve"
IMAGES = {
    "sovrel": re.compile(r"(\$\{SOVREL_IMAGE:-" + re.escape(REGISTRY) + r"/sovrel):(v[^}@\s]+)\}"),
    "backup": re.compile(r"(image: " + re.escape(REGISTRY) + r"/sovrel-backup):(v[^@\s]+)$", re.M),
    "cloudflared": re.compile(r"(image: " + re.escape(REGISTRY) + r"/sovrel-cloudflared):(v[^@\s]+)$", re.M),
}
DIGEST = re.compile(r"^sha256:[0-9a-f]{64}$")
REPO_NOTE = re.compile(r"# This is the repository's copy.*?(?=# COMPOSE_PROFILES)", re.S)
RELEASE_NOTE = """# This is a release's copy: every image is pulled and pinned by digest, and no checkout is
# needed. The release workflow made it from the repository's docker-compose.yml and signed it
# (docker-compose.yml.sigstore.json on the release page). To update, run the next release's
# installer with `upgrade` in this folder (docs/wiki/Upgrading.md).
#
"""


def tags(text: str) -> dict[str, list[str]]:
    return {name: [m.group(2) for m in rx.finditer(text)] for name, rx in IMAGES.items()}


def check(text: str, version: str) -> list[str]:
    problems = []
    for name, found in tags(text).items():
        # sovrel's image is named twice (sovrel and migrate); every copy must match.
        if not found or any(tag != version for tag in found):
            problems.append(f"{name}: expected images tagged {version}, found {found or 'none'}")
    return problems


def strip_builds(text: str) -> str:
    out = []
    skipping = False
    for line in text.splitlines(True):
        if skipping:
            if line.startswith("      ") or not line.strip():
                if line.strip():
                    continue
            else:
                skipping = False
        if line.rstrip() == "    build:":
            skipping = True
            continue
        if line.strip() == "pull_policy: build":
            continue
        out.append(line)
    return "".join(out)


def release(text: str, version: str, digests: dict[str, str] | None) -> str:
    for name, rx in IMAGES.items():
        if digests is None:
            continue
        digest = digests[name]
        if name == "sovrel":
            text = rx.sub(lambda m: f"{m.group(1)}:{version}@{digest}}}", text)
        else:
            text = rx.sub(lambda m: f"{m.group(1)}:{version}@{digest}", text)
    text = REPO_NOTE.sub(RELEASE_NOTE, text, count=1)
    return strip_builds(text)


def main() -> int:
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="cmd", required=True)
    c = sub.add_parser("check")
    c.add_argument("version")
    w = sub.add_parser("write")
    w.add_argument("version")
    w.add_argument("out")
    w.add_argument("--local", action="store_true")
    for name in IMAGES:
        w.add_argument(f"--{name}")
    args = parser.parse_args()
    text = COMPOSE.read_text()
    problems = check(text, args.version)
    if problems:
        for p in problems:
            print(f"docker-compose.yml: {p}", file=sys.stderr)
        return 1
    if args.cmd == "check":
        print(f"docker-compose.yml names {args.version} for every Sovrel image.")
        return 0
    digests = None
    if not args.local:
        digests = {name: getattr(args, name) or "" for name in IMAGES}
        for name, digest in digests.items():
            if not DIGEST.match(digest):
                print(f"--{name}: not a sha256 digest: {digest!r}", file=sys.stderr)
                return 1
    out = release(text, args.version, digests)
    if "build:" in out or "pull_policy" in out or "./docker/" in out:
        print("the release compose file still refers to the checkout", file=sys.stderr)
        return 1
    pathlib.Path(args.out).write_text(out)
    print(f"wrote {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
