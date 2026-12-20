# syntax=docker/dockerfile:1
# SPDX-FileCopyrightText: 2026 Thrainkrilleve
# SPDX-License-Identifier: AGPL-3.0-only

# The installer image: a page in the browser, menus in the terminal, and plain commands to
# install, update and back up Sovrel (crates/installer, docs/design/installer.md). `init` and
# `upgrade` are docker/installer/sovrel-install.sh. Built last by the release workflow, from the
# release's own docker-compose.yml, which pins the other three images by digest.
#
#   docker run --rm -it -p 127.0.0.1:9000:9000 -v "${PWD}:/work" \
#     -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/thrainkrilleve/sovrel-installer:latest
#
# It only copies files, so both platforms build without emulation:
# - the installer program, from the `tool` context (docker/installer/tool.Dockerfile, built per
#   platform on a native runner);
# - age and age-keygen from the signed backup image of the same release, linked against
#   Alpine's libraries, so the base is the same Alpine release as that image
#   (postgres:18.7-alpine is Alpine 3.25);
# - the Docker CLI and Compose plugin from Docker's official image, and cosign from Sigstore's,
#   all statically linked and pinned by digest.
#
# Build context: the repository root, after scripts/release_compose.py has written
# docker/installer/release-compose.yml. The backup image and the program come in as named
# build contexts, so every FROM stays pinned by digest:
#
#   docker buildx build --build-context backup=docker-image://ghcr.io/<owner>/sovrel-backup@sha256:… \
#     --build-context tool=docker-image://ghcr.io/<owner>/sovrel-installer-tool@sha256:… \
#     -f docker/installer/Dockerfile .

FROM docker:29.10.2-cli@sha256:cc8dfc3346c62e18fef4a763004e6a4a09edbe23c2796b5a531bc416fea27439 AS dockercli
FROM ghcr.io/sigstore/cosign/cosign:v3.1.7@sha256:14c59b6bf8c81a92558aef3628978860e0ca4997797cff8d1bb363d61266134d AS cosign

FROM alpine:3.25@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e
COPY --from=backup /usr/bin/age /usr/bin/age
COPY --from=backup /usr/bin/age-keygen /usr/bin/age-keygen
COPY --from=dockercli /usr/local/bin/docker /usr/local/bin/docker
COPY --from=dockercli /usr/local/libexec/docker/cli-plugins/docker-compose /usr/local/libexec/docker/cli-plugins/docker-compose
COPY --from=cosign /ko-app/cosign /usr/local/bin/cosign
COPY --from=tool /sovrel-installer /usr/local/bin/sovrel-installer
COPY --chmod=755 docker/installer/sovrel-install.sh /usr/local/bin/sovrel-install
COPY --chmod=644 docker/installer/release-compose.yml /opt/sovrel/docker-compose.yml
COPY --chmod=644 docker/installer/manual-step.txt /opt/sovrel/manual-step.txt
COPY --chmod=644 .env.example /opt/sovrel/.env.example
WORKDIR /work
EXPOSE 9000
ENTRYPOINT ["/usr/local/bin/sovrel-installer"]
