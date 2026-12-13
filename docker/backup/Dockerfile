# syntax=docker/dockerfile:1
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# Daily backups. The Postgres client tools must be the same major as the database
# service: pg_dump refuses a server newer than itself. Keep this tag identical to
# `postgres` in docker-compose.yml (Dependabot does not bump this file; see
# .github/dependabot.yml).
#
# age encrypts each dump to a public recipient. The AWS CLI uploads the encrypted
# file to an S3-compatible store (Cloudflare R2 uses region "auto"). Both come from
# the Alpine packages of this image. Compose also mounts the scripts from the
# checkout, so a pull updates them without a rebuild; a new package needs
# `docker compose up -d --build backup`.

FROM postgres:18.7-alpine

RUN apk add --no-cache age aws-cli curl ca-certificates

COPY backup.sh restore.sh /usr/local/bin/
RUN chmod 755 /usr/local/bin/backup.sh /usr/local/bin/restore.sh

ENTRYPOINT ["/bin/sh", "/usr/local/bin/backup.sh"]
