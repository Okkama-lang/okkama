# syntax=docker/dockerfile:1.10
# The official Okkama CLI image (#1237): the published Linux release archive on a slim glibc base, run as a
# non-root user. tools/docker/Dockerfile stays the contributor/test image; this one only repackages a release:
#
#     docker build --platform linux/amd64 -t okkama:0.7.3 tools/docker/runtime
#     docker run --rm -v "$PWD:/work" okkama:0.7.3 run hello.ok
#
# OKKAMA_VERSION, OKKAMA_SHA256, OKKAMA_SHA256_ARM64 and OKKAMA_REVISION name one published release: the SHA-256 of its
# Linux x86_64 and Linux aarch64 archives and the commit its tag points to. A checksum is pinned here and must also
# equal the release's own .sha256 asset; a missing asset or any mismatch fails the build before anything is extracted.
# The Image workflow reads these lines and checks the revision against the tag. Releases up to 0.10.0 have no Linux
# aarch64 archive (#1558): their arm64 checksum is empty, and they build for linux/amd64 only.
ARG BASE=debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
ARG OKKAMA_VERSION=0.7.3
ARG OKKAMA_SHA256=e93a96fcbafbd64d27b8c395f6ef08b4f6982c7e247bde56ff6e24586627b612
ARG OKKAMA_SHA256_ARM64=
ARG OKKAMA_REVISION=51678609fac523a6e5338afdcfdba50efe42125c

# One stage per architecture; only the one of the platform being built runs.
FROM ${BASE} AS archive-amd64
ARG OKKAMA_VERSION
ARG OKKAMA_SHA256
ARG RELEASE=https://github.com/Okkama-lang/okkama/releases/download/v${OKKAMA_VERSION}
ADD --checksum=sha256:${OKKAMA_SHA256} ${RELEASE}/okkama-${OKKAMA_VERSION}-linux-x86_64.tar.gz /tmp/okkama.tar.gz
ADD ${RELEASE}/okkama-${OKKAMA_VERSION}-linux-x86_64.tar.gz.sha256 /tmp/okkama.tar.gz.sha256
RUN echo "${OKKAMA_SHA256}" > /tmp/okkama.pinned

FROM ${BASE} AS archive-arm64
ARG OKKAMA_VERSION
ARG OKKAMA_SHA256_ARM64
ARG RELEASE=https://github.com/Okkama-lang/okkama/releases/download/v${OKKAMA_VERSION}
ADD --checksum=sha256:${OKKAMA_SHA256_ARM64} ${RELEASE}/okkama-${OKKAMA_VERSION}-linux-aarch64.tar.gz /tmp/okkama.tar.gz
ADD ${RELEASE}/okkama-${OKKAMA_VERSION}-linux-aarch64.tar.gz.sha256 /tmp/okkama.tar.gz.sha256
RUN echo "${OKKAMA_SHA256_ARM64}" > /tmp/okkama.pinned

FROM archive-${TARGETARCH} AS unpack
ARG OKKAMA_VERSION
# The CA roots for TLS (the runtime reads /etc/ssl/certs/ca-certificates.crt); only the bundle and its copyright
# notice reach the image. The archive's LICENSE and README go to /usr/share/doc/okkama (the archive has no
# third-party notice file).
RUN set -eu; \
    published="$(cut -d' ' -f1 /tmp/okkama.tar.gz.sha256)"; \
    pinned="$(cat /tmp/okkama.pinned)"; \
    [ "$published" = "$pinned" ] || { echo "release checksum $published, pinned $pinned" >&2; exit 1; }; \
    echo "$pinned  /tmp/okkama.tar.gz" | sha256sum -c -; \
    mkdir /tmp/okkama; \
    tar -xzf /tmp/okkama.tar.gz -C /tmp/okkama --strip-components=1; \
    [ "$(cat /tmp/okkama/lib/okkama/VERSION)" = "$OKKAMA_VERSION" ]; \
    bash /tmp/okkama/install.sh --prefix /opt/okkama; \
    mkdir -p /doc/okkama /doc/ca-certificates; \
    cp /tmp/okkama/LICENSE /tmp/okkama/README.md /doc/okkama/; \
    apt-get update; \
    apt-get install -y --no-install-recommends ca-certificates; \
    cp /usr/share/doc/ca-certificates/copyright /doc/ca-certificates/; \
    rm -rf /var/lib/apt/lists/*

FROM ${BASE}
ARG OKKAMA_VERSION
ARG OKKAMA_REVISION
ARG CREATED
LABEL org.opencontainers.image.title="Okkama" \
      org.opencontainers.image.description="The Okkama language CLI (okkama, sparrow, blade) with its standard library" \
      org.opencontainers.image.source="https://github.com/Okkama-lang/okkama" \
      org.opencontainers.image.url="https://okkama-lang.github.io" \
      org.opencontainers.image.documentation="https://github.com/Okkama-lang/okkama/blob/main/tools/docker/runtime/README.md" \
      org.opencontainers.image.licenses="GPL-3.0-only" \
      org.opencontainers.image.version="${OKKAMA_VERSION}" \
      org.opencontainers.image.revision="${OKKAMA_REVISION}" \
      org.opencontainers.image.created="${CREATED}" \
      org.opencontainers.image.base.name="docker.io/library/debian:trixie-slim" \
      org.opencontainers.image.base.digest="sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0"
COPY --from=unpack /opt/okkama /opt/okkama
COPY --from=unpack /doc/ /usr/share/doc/
COPY --from=unpack /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
RUN useradd --uid 10001 --user-group --create-home --shell /usr/sbin/nologin okkama \
 && install -d -o okkama -g okkama /work
ENV PATH=/opt/okkama/bin:$PATH
USER 10001:10001
WORKDIR /work
ENTRYPOINT ["okkama"]
CMD ["--help"]
