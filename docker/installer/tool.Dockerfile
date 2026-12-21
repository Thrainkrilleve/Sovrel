# syntax=docker/dockerfile:1
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# The installer program (crates/installer), built on Alpine so it links against musl and runs
# in the Alpine-based installer image. The release workflow builds this once per platform on a
# native runner, like the Sovrel image, and docker/installer/Dockerfile copies the binary out.
#
#   docker build -f docker/installer/tool.Dockerfile -t sovrel-installer-tool .

FROM rust:1.100-alpine@sha256:2f8c15e04967a212aa08ed42123f793030e0db65b3d5da840b54cc48ef4bd51b AS build
RUN apk add --no-cache musl-dev
ARG TARGETPLATFORM
# CI turns this on for the update test (a local registry signed with a test key).
ARG INSTALLER_FEATURES=""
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
    --mount=type=cache,target=/src/target,id=sovrel-installer-target-$TARGETPLATFORM \
    cargo auditable build --release --locked -p sovrel-installer ${INSTALLER_FEATURES:+--features $INSTALLER_FEATURES} \
 && cp target/release/sovrel-installer /sovrel-installer

FROM scratch
COPY --from=build /sovrel-installer /sovrel-installer
