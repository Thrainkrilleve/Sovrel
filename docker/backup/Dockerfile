# syntax=docker/dockerfile:1
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# Daily backups: the sovrel-backup program (crates/backup) with the PostgreSQL client tools and
# age. Built from the repository root, so the program comes from the workspace:
#
#   docker build -f docker/backup/Dockerfile -t sovrel-backup .
#
# The Postgres client tools must be the same major as the database service: pg_dump refuses a
# server newer than itself. The digest is the multi-arch index for postgres:18.7-alpine. When
# that service's tag in docker-compose.yml moves, update this digest with it (Dependabot does
# not bump this file; see .github/dependabot.yml).
#
# age encrypts each dump to a public recipient; it comes from this Alpine release's packages.
# The S3-compatible copy is done by the program itself, so there is no AWS CLI.

FROM rust:1.100-alpine@sha256:2f8c15e04967a212aa08ed42123f793030e0db65b3d5da840b54cc48ef4bd51b AS build
RUN apk add --no-cache musl-dev
ARG TARGETPLATFORM
# cargo-auditable writes the crate list into the binary (a `.dep-v0` section), so image scanners
# (Trivy, Syft, Grype) can match the shipped Rust crates against advisories. Pinned version,
# built from crates.io with its own lockfile.
ARG CARGO_AUDITABLE_VERSION=0.7.8
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    cargo install --locked cargo-auditable --version "$CARGO_AUDITABLE_VERSION"
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,id=sovrel-backup-target-$TARGETPLATFORM \
    cargo auditable build --release --locked -p sovrel-backup \
 && cp target/release/sovrel-backup /sovrel-backup

FROM postgres:18.7-alpine@sha256:8b91ad9fee480dd9c050dd82285299bd6922db2a7cf19afb00fdb936ec561ce5

# The base image lags Alpine's own fixes, so upgrade first. gosu is the PostgreSQL image's way to
# start the server as another user; nothing here runs it, and it is built with an old Go.
RUN apk upgrade --no-cache \
 && apk add --no-cache age \
 && rm -f /usr/local/bin/gosu

COPY --from=build /sovrel-backup /usr/local/bin/sovrel-backup
# backup.sh and restore.sh call the program, for installers and compose files that name them.
COPY --chmod=755 docker/backup/backup.sh docker/backup/restore.sh /usr/local/bin/

ENTRYPOINT ["/usr/local/bin/sovrel-backup"]
