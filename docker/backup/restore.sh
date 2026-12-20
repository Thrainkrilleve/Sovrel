#!/bin/sh
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# Restores one backup: sovrel-backup restore <file> (crates/backup/src/restore.rs). This name
# stays for installers that call it: restore.sh /backups/<name>.
exec /usr/local/bin/sovrel-backup restore "$@"
