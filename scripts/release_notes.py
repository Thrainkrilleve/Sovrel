#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only
"""The top of a GitHub release's notes, taken from CHANGELOG.md.

    release_notes.py v0.7.0       print what the release is and "Before you update"
    release_notes.py --self-test

Exits 1 when a full release has no section in the changelog. A test release (v0.7.0-rc.1) has
none of its own, so nothing is printed for it.
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
REPO = "https://github.com/Thrainkrilleve/Sovrel"
BEFORE = "### Before you update"


def notes(changelog: str, tag: str) -> str | None:
    """The section's opening and "Before you update", or None when there is no section."""
    lines = changelog.splitlines()
    heading = f"## [{tag.removeprefix('v')}] - "
    start = next((i for i, line in enumerate(lines) if line.startswith(heading)), None)
    if start is None:
        return None
    out: list[str] = []
    for line in lines[start + 1 :]:
        if line.startswith("## ") or (line.startswith("### ") and line != BEFORE):
            break
        # GitHub shows every line break in release notes, so wrapped lines are joined.
        if line and out and out[-1] and not re.match(r"\s*- |#", line) and not out[-1].startswith("#"):
            out[-1] += " " + line.strip()
        else:
            out.append(line)
    # Links in the changelog are relative to the repository.
    text = re.sub(r"\]\((?!https?://|#)", f"]({REPO}/blob/{tag}/", "\n".join(out).strip())
    everything = f"Everything that changed: [CHANGELOG.md]({REPO}/blob/{tag}/CHANGELOG.md)."
    return f"{text}\n\n{everything}".strip()


def self_test() -> None:
    log = (
        "# Changelog\n\n## [1.2.0] - 2026-01-01\n\nOne\ntwo.\n\n### Before you update\n\n"
        "- **A** b\n  c ([guide](docs/x.md#y)).\n- d\n\n### Added\n\n- hidden\n\n"
        "## [1.1.0] - 2025-01-01\n\n### Fixed\n\n- old\n"
    )
    got = notes(log, "v1.2.0")
    assert got == (
        f"One two.\n\n### Before you update\n\n- **A** b c ([guide]({REPO}/blob/v1.2.0/docs/x.md#y)).\n- d\n\n"
        f"Everything that changed: [CHANGELOG.md]({REPO}/blob/v1.2.0/CHANGELOG.md)."
    ), got
    assert notes(log, "v1.1.0").startswith("Everything that changed")
    assert notes(log, "v1.2") is None
    assert notes(log, "v1.3.0") is None
    print("release_notes self-test ok")


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    if sys.argv[1] == "--self-test":
        self_test()
        return 0
    tag = sys.argv[1]
    if "-" in tag:
        return 0
    text = notes((ROOT / "CHANGELOG.md").read_text(encoding="utf-8"), tag)
    if text is None:
        print(f"::error::CHANGELOG.md has no '## [{tag.removeprefix('v')}] - <date>' section.", file=sys.stderr)
        return 1
    sys.stdout.buffer.write((text + "\n").encode())
    return 0


if __name__ == "__main__":
    sys.exit(main())
