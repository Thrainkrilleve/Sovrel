#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only
"""Keep docker-compose.yml's inline init_app_role config equal to docker/postgres/init-app-role.sh.

The release's compose file is used without a checkout, so the Postgres role script lives
inside it as a Compose `configs:` entry. Compose interpolates `$` there, so each `$` in the
script is written `$$`.

    python3 scripts/compose_inline.py           # exit 1 when they differ
    python3 scripts/compose_inline.py --write   # rewrite the block from the script
"""
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
COMPOSE = ROOT / "docker-compose.yml"
SCRIPT = ROOT / "docker/postgres/init-app-role.sh"
MARKER = "  init_app_role:\n"
INDENT = "      "


def block(script: str) -> str:
    lines = script.replace("$", "$$").splitlines(True)
    return "".join(INDENT + line if line.strip() else "\n" for line in lines)


def split(compose: str) -> tuple[str, str, str]:
    start = compose.index(MARKER)
    content = compose.index("    content: |\n", start) + len("    content: |\n")
    end = content
    lines = compose[content:].splitlines(True)
    for line in lines:
        if line.strip() and not line.startswith(INDENT):
            break
        end += len(line)
    return compose[:content], compose[content:end], compose[end:]


def main() -> int:
    compose = COMPOSE.read_text()
    head, current, tail = split(compose)
    wanted = block(SCRIPT.read_text())
    if current.rstrip("\n") == wanted.rstrip("\n"):
        return 0
    if "--write" in sys.argv[1:]:
        COMPOSE.write_text(head + wanted + tail)
        print("docker-compose.yml: init_app_role rewritten from the script")
        return 0
    print(
        "docker-compose.yml's init_app_role config differs from docker/postgres/init-app-role.sh.\n"
        "Run: python3 scripts/compose_inline.py --write",
        file=sys.stderr,
    )
    return 1


if __name__ == "__main__":
    sys.exit(main())
