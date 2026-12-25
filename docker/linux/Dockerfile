# syntax=docker/dockerfile:1
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# The bare-metal Linux release (docs/design/bare-metal.md, slice 7): one tarball per platform,
# written to the output folder, not an image.
#
#   docker buildx build -f docker/linux/Dockerfile --build-arg SOVREL_VERSION=v0.7.0 \
#     --output type=local,dest=dist .
#
# The release workflow runs this once per platform on a native runner; CI runs the same build.
# Built on Debian bookworm, so the binaries need glibc 2.36 or newer (Debian 12/13, Ubuntu
# 24.04/26.04). The tarball holds:
#
#   sovrel           the server (crates/core-api), with the web UI and migrations built in
#   sovrel-backup    backups (crates/backup)
#   age, age-keygen  age v1.4.0, the official build, its Sigsum proof checked here
#   LICENSE, NOTICE, licenses/age-LICENSE, manual-step.txt, VERSION

# 1. Web UI, embedded into the server. Plain JS and CSS, so built once on the build platform.
FROM --platform=$BUILDPLATFORM node:26-bookworm-slim@sha256:91800df00693b328158b9ed5ed77eb28d63afdba500fed37789eed57dc17e214 AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./
RUN npm run build

# 2. The two programs, on the bookworm builder the Sovrel image uses.
FROM rust:1.100-slim-bookworm@sha256:47145dcd375f5f2a29b245a79009b5a341c6001cf42e9bff5f5e5ab9f4abf16a AS server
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
COPY migrations migrations
COPY --from=web /src/web/dist web/dist
# Test builds only (scripts/test-linux-update.sh): core-api/test-unsigned. Releases leave it empty.
ARG CARGO_FEATURES=
# The IT page's build line (crates/core-api/src/it.rs): the release workflow sets both.
ARG SOVREL_COMMIT=""
ARG SOVREL_BUILD=local
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,id=sovrel-linux-target-$TARGETPLATFORM \
    cargo auditable build --release --locked -p core-api -p sovrel-backup ${CARGO_FEATURES:+--features "$CARGO_FEATURES"} \
 && mkdir -p /out \
 && cp target/release/core-api /out/sovrel \
 && cp target/release/sovrel-backup /out/sovrel-backup

# 3. age v1.4.0, the official Linux build. The file must match the hash pinned here and its
#    Sigsum proof must verify against age's published keys (filippo.io/age, SIGSUM.md).
FROM golang:1.27-bookworm@sha256:d545147393d9f53226bb60624f0f53a6173493c9d3eb456ec800e15b9152036e AS age
ARG TARGETARCH
ARG AGE_VERSION=v1.4.0
ARG AGE_SHA256_AMD64=63d2f666efd5456eff86c956449ecb322f2b6eb6c5a5af4714ebb318650867cd
ARG AGE_SHA256_ARM64=2d6f8a8c3eb30f365103993601a71fce71e57eeccf6a4c43c42192f899eab436
WORKDIR /age
RUN set -eu; \
    case "$TARGETARCH" in \
        amd64) want=$AGE_SHA256_AMD64 ;; \
        arm64) want=$AGE_SHA256_ARM64 ;; \
        *) echo "no age build for $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    file="age-${AGE_VERSION}-linux-${TARGETARCH}.tar.gz"; \
    base="https://github.com/FiloSottile/age/releases/download/${AGE_VERSION}"; \
    curl -fsSLo "$file" "$base/$file"; \
    curl -fsSLo "$file.proof" "$base/$file.proof"; \
    echo "$want  $file" | sha256sum -c -; \
    printf '%s\n' \
        'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIM1WpnEswJLPzvXJDiswowy48U+G+G1kmgwUE2eaRHZG' \
        'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAz2WM5CyPLqiNjk7CLl4roDXwKhQ0QExXLebukZEZFS' \
        > age-sigsum-key.pub; \
    GOBIN=/age/bin go install sigsum.org/sigsum-go/cmd/sigsum-verify@v0.13.1; \
    /age/bin/sigsum-verify -k age-sigsum-key.pub -P sigsum-generic-2025-1 "$file.proof" < "$file"; \
    tar -xzf "$file"; \
    mkdir -p /out/licenses; \
    cp age/age age/age-keygen /out/; \
    cp age/LICENSE /out/licenses/age-LICENSE

# 4. The tarball: fixed owner, order and times, so two builds of one commit match.
FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e AS pack
ARG TARGETARCH
ARG SOVREL_VERSION=v0.0.0-dev
ARG SOURCE_DATE_EPOCH=0
WORKDIR /pack
COPY --from=server /out/ /stage/
COPY --from=age /out/ /stage/
COPY LICENSE NOTICE /stage/
COPY docker/installer/manual-step.txt /stage/manual-step.txt
RUN set -eu; \
    case "$SOVREL_VERSION" in v[0-9]*) ;; *) echo "SOVREL_VERSION must look like v0.7.0" >&2; exit 1 ;; esac; \
    name="sovrel-${SOVREL_VERSION}-linux-${TARGETARCH}"; \
    mv /stage "$name"; \
    printf '%s\n' "$SOVREL_VERSION" > "$name/VERSION"; \
    chmod 0755 "$name" "$name/licenses" "$name/sovrel" "$name/sovrel-backup" "$name/age" "$name/age-keygen"; \
    chmod 0644 "$name/LICENSE" "$name/NOTICE" "$name/manual-step.txt" "$name/VERSION" "$name/licenses/age-LICENSE"; \
    got=$("$name/sovrel" --version); \
    if [ "$got" != "sovrel ${SOVREL_VERSION#v}" ]; then \
        echo "SOVREL_VERSION is $SOVREL_VERSION, but the binary says: $got" >&2; exit 1; \
    fi; \
    "$name/age" --version; \
    mkdir /dist; \
    tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@${SOURCE_DATE_EPOCH}" \
        -cf - "$name" | gzip -n -9 > "/dist/${name}.tar.gz"

FROM scratch
COPY --from=pack /dist/ /
