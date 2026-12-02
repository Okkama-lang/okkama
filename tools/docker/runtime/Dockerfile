# syntax=docker/dockerfile:1.10
# The official Okkama CLI image (#1237): the published Linux x86_64 release archive on a slim glibc base, run as
# a non-root user. tools/docker/Dockerfile stays the contributor/test image; this one only repackages a release:
#
#     docker build --platform linux/amd64 -t okkama:0.6.11 tools/docker/runtime
#     docker run --rm -v "$PWD:/work" okkama:0.6.11 run hello.ok
#
# OKKAMA_VERSION and OKKAMA_SHA256 name one published archive. Its checksum is pinned here and must also equal the
# release's own .sha256 asset; a missing asset or any mismatch fails the build before anything is extracted.
# Linux amd64 only: the release has no Linux arm64 package yet.
ARG BASE=debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0

FROM ${BASE} AS unpack
ARG OKKAMA_VERSION=0.6.11
ARG OKKAMA_SHA256=68412b4059c0520718052a389d1d4416359c6ab828ef9068a44eb42956a8f1c9
ARG RELEASE=https://github.com/Okkama-lang/okkama/releases/download/v${OKKAMA_VERSION}
ADD --checksum=sha256:${OKKAMA_SHA256} ${RELEASE}/okkama-${OKKAMA_VERSION}-linux-x86_64.tar.gz /tmp/okkama.tar.gz
ADD ${RELEASE}/okkama-${OKKAMA_VERSION}-linux-x86_64.tar.gz.sha256 /tmp/okkama.tar.gz.sha256
# The CA roots for TLS (the runtime reads /etc/ssl/certs/ca-certificates.crt); only the bundle reaches the image.
RUN set -eu; \
    published="$(cut -d' ' -f1 /tmp/okkama.tar.gz.sha256)"; \
    [ "$published" = "$OKKAMA_SHA256" ] || { echo "release checksum $published, pinned $OKKAMA_SHA256" >&2; exit 1; }; \
    echo "$OKKAMA_SHA256  /tmp/okkama.tar.gz" | sha256sum -c -; \
    mkdir /tmp/okkama; \
    tar -xzf /tmp/okkama.tar.gz -C /tmp/okkama --strip-components=1; \
    [ "$(cat /tmp/okkama/lib/okkama/VERSION)" = "$OKKAMA_VERSION" ]; \
    bash /tmp/okkama/install.sh --prefix /opt/okkama; \
    mkdir -p /opt/okkama/share/doc/okkama; \
    cp /tmp/okkama/LICENSE /tmp/okkama/README.md /opt/okkama/share/doc/okkama/; \
    apt-get update; \
    apt-get install -y --no-install-recommends ca-certificates; \
    rm -rf /var/lib/apt/lists/*

FROM ${BASE}
ARG OKKAMA_VERSION=0.6.11
ARG REVISION
LABEL org.opencontainers.image.title="Okkama" \
      org.opencontainers.image.description="The Okkama language CLI (okkama, sparrow, blade) with its standard library" \
      org.opencontainers.image.source="https://github.com/Okkama-lang/okkama" \
      org.opencontainers.image.url="https://okkama-lang.github.io" \
      org.opencontainers.image.licenses="GPL-3.0-only" \
      org.opencontainers.image.version="${OKKAMA_VERSION}" \
      org.opencontainers.image.revision="${REVISION}" \
      org.opencontainers.image.base.name="docker.io/library/debian:trixie-slim"
COPY --from=unpack /opt/okkama /opt/okkama
COPY --from=unpack /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
RUN useradd --uid 10001 --user-group --create-home --shell /usr/sbin/nologin okkama \
 && install -d -o okkama -g okkama /work
ENV PATH=/opt/okkama/bin:$PATH
USER 10001:10001
WORKDIR /work
ENTRYPOINT ["okkama"]
CMD ["--help"]
