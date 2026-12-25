#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

"""Scan the images a published release runs, as people have them, with Trivy.

    scan_release_images.py v0.7.0                 exit 1 on a finding we have to fix
    scan_release_images.py v0.7.0 --report-only   exit 1 only when an image can't be scanned
    scan_release_images.py --self-test

The images come from the release's own docker-compose.yml, by digest, plus its installer. Only
CRITICAL and HIGH vulnerabilities that have a fix count.

What fails: in Sovrel's images, a system package, a Rust crate, or anything CRITICAL.
What only warns: HIGH in a Go program, because Sovrel has none of its own. They are other
projects' programs (cloudflared, cosign, Docker Compose, age) that Dependabot already keeps on
the newest version, so the fix has to come from them. The same goes for the images other
projects publish (PostgreSQL, Caddy).

.trivyignore.yaml holds accepted findings, each with a reason and an end date.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
IMAGE = re.compile(r"^ *image: *(?:\$\{[A-Z_]+:-)?([^}\s]+)\}?", re.M)
TAG = re.compile(r"^v\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$")


def images(compose: str, registry: str, tag: str) -> list[str]:
    found = sorted(set(IMAGE.findall(compose))) + [f"{registry}/sovrel-installer:{tag}"]
    ours = [i for i in found if i.startswith(f"{registry}/sovrel")]
    if len(ours) < 4:
        raise SystemExit(f"Expected Sovrel's four images in {tag}, found {ours}")
    return found


def sort_findings(report: dict, ours: bool) -> tuple[list[str], list[str]]:
    """(findings that fail, findings that only warn), one line each."""
    fail, warn = [], []
    for result in report.get("Results") or []:
        for v in result.get("Vulnerabilities") or []:
            line = (
                f"{v['Severity']} {v['VulnerabilityID']} in {v['PkgName']} {v['InstalledVersion']}"
                f" (fixed in {v.get('FixedVersion', '?')}), {result['Target']}"
            )
            theirs = result.get("Type") == "gobinary" and v["Severity"] != "CRITICAL"
            (fail if ours and not theirs else warn).append(line)
    return fail, warn


def scan(image: str) -> dict:
    out = subprocess.run(
        ["trivy", "image", "--image-src", "remote", "--platform", "linux/amd64", "--scanners", "vuln",
         "--severity", "CRITICAL,HIGH", "--ignore-unfixed", "--ignorefile", str(ROOT / ".trivyignore.yaml"),
         "--no-progress", "--quiet", "--format", "json", image],
        check=True, stdout=subprocess.PIPE,
    ).stdout
    report = json.loads(out)
    # An image Trivy can't read a package list from must not pass as clean.
    if not any(r.get("Class") == "os-pkgs" for r in report.get("Results") or []):
        raise ValueError("no system packages found in the image")
    return report


def self_test() -> None:
    compose = (
        "    image: postgres:18.7-alpine\n"
        "    image: ${SOVREL_IMAGE:-ghcr.io/o/sovrel:v1.0.0@sha256:aa}\n"
        "    image: ${SOVREL_IMAGE:-ghcr.io/o/sovrel:v1.0.0@sha256:aa}\n"
        "    image: ghcr.io/o/sovrel-backup:v1.0.0@sha256:bb\n"
        "    image: ghcr.io/o/sovrel-cloudflared:v1.0.0@sha256:cc\n"
    )
    assert images(compose, "ghcr.io/o", "v1.0.0") == [
        "ghcr.io/o/sovrel-backup:v1.0.0@sha256:bb",
        "ghcr.io/o/sovrel-cloudflared:v1.0.0@sha256:cc",
        "ghcr.io/o/sovrel:v1.0.0@sha256:aa",
        "postgres:18.7-alpine",
        "ghcr.io/o/sovrel-installer:v1.0.0",
    ]

    def report(kind: str, severity: str) -> dict:
        v = {"Severity": severity, "VulnerabilityID": "CVE-1", "PkgName": "p", "InstalledVersion": "1"}
        return {"Results": [{"Target": "t", "Type": kind, "Vulnerabilities": [v]}, {"Target": "clean"}]}

    for kind, severity, ours, fails in (
        ("alpine", "HIGH", True, True),
        ("rustbinary", "HIGH", True, True),
        ("gobinary", "HIGH", True, False),
        ("gobinary", "CRITICAL", True, True),
        ("alpine", "CRITICAL", False, False),
    ):
        fail, warn = sort_findings(report(kind, severity), ours)
        assert (len(fail), len(warn)) == ((1, 0) if fails else (0, 1)), (kind, severity, ours)
    assert sort_findings({}, True) == ([], [])


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("release", nargs="?")
    parser.add_argument("--report-only", action="store_true")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    self_test()
    if args.self_test:
        print("scan_release_images self-test ok")
        return 0
    if not args.release or not TAG.match(args.release):
        parser.error("name a release, for example v0.7.0")

    repo = os.environ.get("GITHUB_REPOSITORY", "Thrainkrilleve/Sovrel")
    registry = "ghcr.io/" + repo.split("/")[0].lower()
    url = f"https://github.com/{repo}/releases/download/{args.release}/docker-compose.yml"
    with urllib.request.urlopen(url, timeout=60) as answer:
        compose = answer.read().decode()

    broken = to_fix = False
    lines = [f"## Images of {args.release}", ""]
    for image in images(compose, registry, args.release):
        name = image.split("@")[0]
        try:
            fail, warn = sort_findings(scan(image), image.startswith(f"{registry}/"))
        except (subprocess.CalledProcessError, ValueError) as error:
            print(f"::error::{name} could not be scanned: {error}")
            lines.append(f"- `{name}`: **could not be scanned**")
            broken = True
            continue
        print(f"{name}: {len(fail)} to fix, {len(warn)} waiting on another project")
        for line in fail:
            print(f"  FIX   {line}")
        for line in warn:
            print(f"  wait  {line}")
        lines.append(f"- `{name}`: {'**%d to fix**' % len(fail) if fail else 'nothing to fix'}"
                     + (f", {len(warn)} waiting on another project" if warn else ""))
        if fail:
            to_fix = True
            level = "warning" if args.report_only else "error"
            print(f"::{level}::{name} has {len(fail)} finding(s) to fix. See \"When the image scan "
                  "fails\" in docs/security/ci.md.")
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as out:
            out.write("\n".join(lines) + "\n")
    return 1 if broken or (to_fix and not args.report_only) else 0


if __name__ == "__main__":
    sys.exit(main())
