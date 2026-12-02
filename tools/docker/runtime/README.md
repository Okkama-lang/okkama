# Okkama CLI image

`ghcr.io/okkama-lang/okkama:<version>` runs Okkama without installing it on the host (#1237). It is the published
Linux x86_64 release archive of that version, unchanged, installed with its own `install.sh` into `/opt/okkama` on
`debian:trixie-slim` (pinned by digest), plus the system CA roots for TLS. The license and README of the archive are in
`/opt/okkama/share/doc/okkama`.

**Architectures:** `linux/amd64` only. There is no Linux arm64 release package yet; on an arm64 host Docker runs the
image under emulation (`--platform linux/amd64`).

## Run

```sh
docker run --rm -v "$PWD:/work" ghcr.io/okkama-lang/okkama:0.6.11 run hello.ok
docker run --rm ghcr.io/okkama-lang/okkama:0.6.11 --version
```

The entrypoint is `okkama`, the working directory `/work`, the user `okkama` (uid and gid 10001). A program that
writes files needs `/work` writable by uid 10001 (`--user "$(id -u):$(id -g)"` maps it to yours).

## Build and check

```sh
docker build --platform linux/amd64 -t okkama:0.6.11 tools/docker/runtime
tools/docker/runtime/smoke.sh okkama:0.6.11 0.6.11
```

`OKKAMA_VERSION` and `OKKAMA_SHA256` select another published release. The build verifies the archive against the
pinned checksum before extracting it and requires the release's own `.sha256` asset to match it; a missing asset or a
mismatch fails the build. The smoke checks the platform, the non-root user, `okkama --version`, a mounted hello and a
std example, and TLS to a public site. The `Image` workflow runs both, build-only: it pushes nothing.

## Why not Alpine (yet)

The release archive is built against glibc; copying it into Alpine (musl) is not supported. A native musl build was
checked for 0.6.11 (#1237): the same source builds for `x86_64-unknown-linux-musl` with no code change, linked
dynamically (`-C target-feature=-crt-static`; a static musl binary cannot `dlopen`), and in a clean `alpine:3.22` as
uid 10001 it passed the smoke above, compiled hot functions with the JIT, loaded the C sample through `--ext` and ICU
76.1 for collation. It needs `libgcc` (and `libstdc++` for ICU). What it lacks is an official package: the release
publishes no musl archive (`tools/package.sh` knows no musl platform), and this image only repackages published
archives. An Alpine variant therefore waits for a musl archive in the release, which is a release-process decision.
