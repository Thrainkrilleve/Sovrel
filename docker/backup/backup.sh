#!/bin/sh
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# The backup job is the sovrel-backup program (crates/backup). This name stays for installers
# and compose files that call it: backup.sh [now | prune | fetch <name> | health | ...].
exec /usr/local/bin/sovrel-backup "$@"
