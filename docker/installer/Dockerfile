# syntax=docker/dockerfile:1
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# The installer: `init` for a new install, `upgrade` to move one to this release
# (docker/installer/sovrel-install.sh). Built last by the release workflow, from the
# release's own docker-compose.yml, which pins the other three images by digest.
#
# It only copies files, so both platforms build without emulation. age-keygen comes from the
# signed backup image of the same release and is linked against Alpine's libraries, so the
# base is the same Alpine release as that image (postgres:18.7-alpine is Alpine 3.25).
#
# Build context: the repository root, after scripts/release_compose.py has written
# docker/installer/release-compose.yml. The backup image comes in as a named build context,
# so every FROM stays pinned by digest:
#
#   docker buildx build --build-context backup=docker-image://ghcr.io/<owner>/sovrel-backup@sha256:… \
#     -f docker/installer/Dockerfile .

FROM alpine:3.25@sha256:69447917796609cfd4bc55d0e4989e311549510ca3c5ee4eb768e25dce5f78bc
COPY --from=backup /usr/bin/age-keygen /usr/bin/age-keygen
COPY --chmod=755 docker/installer/sovrel-install.sh /usr/local/bin/sovrel-install
COPY --chmod=644 docker/installer/release-compose.yml /opt/sovrel/docker-compose.yml
COPY --chmod=644 .env.example /opt/sovrel/.env.example
WORKDIR /work
ENTRYPOINT ["/bin/sh", "/usr/local/bin/sovrel-install"]
CMD ["help"]
