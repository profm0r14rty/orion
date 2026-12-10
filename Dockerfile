# syntax=docker/dockerfile:1

# Orion container image.
#
# Build with the two Linux musl release archives in the build context. buildx
# sets TARGETARCH for each platform (amd64/arm64) and this file picks the
# matching archive:
#
#   docker buildx build --platform linux/amd64 -t orion .
#
# A plain `docker build` also works: BuildKit fills TARGETARCH from the host
# platform, so only the archive for that architecture has to be present.
#
# The final image is FROM scratch. It contains only the statically linked
# /orion binary, an empty world-writable /tmp (mode 1777, needed because
# `orion demo` extracts its bundled sample into a temporary directory), and
# an empty /src working directory for a mounted repository.
#
# There is deliberately no git, no shell, no package manager and no CA
# certificate bundle in this image. URL scans (`orion scan https://...`) need
# git and therefore do not work inside the container; clone on the host and
# mount the checkout instead:
#
#   docker run --rm -v "$PWD:/src:ro" ghcr.io/profm0r14rty/orion:latest \
#     scan /src --format json
#
# The dashboard (`orion tui`) needs an interactive terminal. Allocate a TTY
# and tell it which terminal to draw for, otherwise it exits because stdin or
# stdout is not a terminal:
#
#   docker run -it --rm -e TERM=xterm-256color \
#     -v "$PWD:/src:ro" ghcr.io/profm0r14rty/orion:latest tui /src

# Prep stage: unpack the archive selected by TARGETARCH and create /tmp with
# the sticky world-writable mode. It runs on the build platform because
# unpacking an archive needs no emulation, while TARGETARCH still selects the
# target payload. Alpine is build-time only and never reaches the final image.
FROM --platform=$BUILDPLATFORM alpine:3.22 AS prep

ARG TARGETARCH

COPY orion-scan-*.tar.xz /archives/

RUN set -eu; \
    case "$TARGETARCH" in \
        amd64) target=x86_64-unknown-linux-musl ;; \
        arm64) target=aarch64-unknown-linux-musl ;; \
        *) echo "unsupported TARGETARCH: $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    archive="/archives/orion-scan-${target}.tar.xz"; \
    test -f "$archive"; \
    mkdir -p /out; \
    tar -xJf "$archive" -C /out --strip-components=1; \
    test -x /out/orion; \
    mkdir -p /rootfs/tmp; \
    chmod 1777 /rootfs/tmp

# Final stage: no distro, no shell, no git, no CA certificates.
FROM scratch

# Copy the prepared rootfs (just /tmp) into place. Copying the parent
# directory preserves the child's sticky bit; COPY --chmod masks it, and
# copying /tmp directly would create the destination with mode 0755.
COPY --from=prep /rootfs /
COPY --from=prep /out/orion /orion

# Fixed numeric non-root user (65532:65532) so no /etc/passwd is required.
USER 65532:65532

WORKDIR /src

ENTRYPOINT ["/orion"]
