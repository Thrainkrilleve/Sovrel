# syntax=docker/dockerfile:1
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# Sovrel: one static-ish binary with the web UI embedded.
#   docker build -t sovrel:dev .   (releases: .github/workflows/release.yml builds and signs it)

# 1. Web UI (embedded into the binary by rust-embed, so it must exist before step 2).
#    The output is plain JS and CSS, so build it once on the build machine's platform
#    instead of once per target platform under emulation.
FROM --platform=$BUILDPLATFORM node:26-bookworm-slim@sha256:91800df00693b328158b9ed5ed77eb28d63afdba500fed37789eed57dc17e214 AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./
RUN npm run build

# 2. Server. Migrations are compiled in, too.
FROM rust:1.100-slim-bookworm@sha256:47145dcd375f5f2a29b245a79009b5a341c6001cf42e9bff5f5e5ab9f4abf16a AS server
# One target cache per platform, so amd64 and arm64 builds never share build output.
ARG TARGETPLATFORM
# What the IT page shows as this build: the commit it came from, and `release` for the signed
# release image (the release workflow sets both). A build on the host is `local`.
ARG SOVREL_COMMIT=""
ARG SOVREL_BUILD=local
# Retired. Detection rules are data, built under Admin → Background Checks → Rules.
# If this is still set, the build prints a warning and does not compile the file in.
ARG SOVREL_REPORTER_CHECKS=""
# cargo-auditable writes the crate list into the binary (a `.dep-v0` section), so image scanners
# (Trivy, Syft, Grype) can match the shipped Rust crates against advisories. Pinned version,
# built from crates.io with its own lockfile.
ARG CARGO_AUDITABLE_VERSION=0.7.8
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    cargo install --locked cargo-auditable --version "$CARGO_AUDITABLE_VERSION"
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY migrations migrations
COPY --from=web /src/web/dist web/dist
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,id=sovrel-target-$TARGETPLATFORM \
    cargo auditable build --release --locked -p core-api \
 && cp target/release/core-api /usr/local/bin/core-api

# 3. Runtime: CA certificates for HTTPS to CCP, Discord and Cloudflare. Nothing else: TLS and
#    the passkey crypto are pure Rust (rustls, RustCrypto), so no OpenSSL.
#    bookworm-slim lags the security archive, so upgrade before installing anything.
#    That picks up the fixed libpam, zlib, and zstd packages.
FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
RUN apt-get update \
 && apt-get upgrade -y --no-install-recommends \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --no-create-home sovrel
COPY --from=server /usr/local/bin/core-api /usr/local/bin/core-api
USER sovrel
ENV BIND_ADDR=0.0.0.0:8080
# Which commands the IT page shows (crates/core-api/src/install.rs).
ENV SOVREL_INSTALL=docker
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=40s --retries=3 \
  CMD ["/usr/local/bin/core-api", "--health"]
CMD ["core-api"]
