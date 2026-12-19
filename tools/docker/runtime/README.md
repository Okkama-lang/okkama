# Okkama CLI image

`ghcr.io/okkama-lang/okkama:<version>` runs Okkama without installing it on the host (#1237). It is the published
Linux release archive of that version for the image's architecture, unchanged, installed with its own `install.sh`
into `/opt/okkama` on `debian:trixie-slim` (pinned by digest), plus the system CA roots for TLS. The archive's LICENSE
and README are in `/usr/share/doc/okkama`, the CA bundle's copyright notice in `/usr/share/doc/ca-certificates`.

**Published tags:** `0.7.3` and every release since `0.7.6`. There is no `latest`; name the version (or its digest).

**Architectures:** `linux/amd64` and `linux/arm64` under one tag; Docker takes the one of the host, so a Mac with Apple
silicon runs the image natively. Tags up to `0.10.0` are `linux/amd64` only, because those releases have no Linux arm64
archive (#1558): an arm64 host needs `--platform linux/amd64` and runs them under emulation, where every start takes
much longer.

## Run

```sh
docker run --rm -v "$PWD:/work" ghcr.io/okkama-lang/okkama:0.7.3 run hello.ok
docker run --rm ghcr.io/okkama-lang/okkama:0.7.3 --version
```

The entrypoint is `okkama`, the working directory `/work`, the user `okkama` (uid and gid 10001). A program that
writes files needs `/work` writable by uid 10001 (`--user "$(id -u):$(id -g)"` maps it to yours).

## Build and check

```sh
docker build --platform linux/amd64 -t okkama:0.7.3 tools/docker/runtime
tools/docker/runtime/smoke.sh okkama:0.7.3 0.7.3 [sample.so]
```

For arm64: `--platform linux/arm64` with `--build-arg OKKAMA_SHA256_ARM64=…`, and `PLATFORM=linux/arm64` for the smoke.

The Dockerfile pins one release: `OKKAMA_VERSION`, the checksums of its archives (`OKKAMA_SHA256` for amd64,
`OKKAMA_SHA256_ARM64`, empty for a release without that archive) and `OKKAMA_REVISION`, the commit of its tag. The
build verifies the archive against its pinned checksum before extracting it and requires the release's own `.sha256`
asset to match it; a missing asset or a mismatch fails the build. The smoke checks the platform, the non-root user and
the labels, `okkama --version`, the license, a mounted hello and a std example, the JIT (the stats of `smoke/jit.ok`
show machine code for its hot action), TLS to a public site, and, given the CLI tests' C sample built for the same
platform, native extension loading with `--ext`.

## Publication

The `Image` workflow builds and smokes the image on every push and pull request that touches it, read-only, each
architecture on a runner of its own kind. A manual run on `main` with `publish` set adds the `publish` job, the only one
with `packages: write` (the repository's `GITHUB_TOKEN`): it asks the registry whether the version's tag exists. If it
does, nothing is pushed and the job reports its digest. Otherwise it pushes the images that were smoked as one index
under the version tag. Then `verify` pulls the exact digest on each architecture, without a login, checks its labels
against the pin and smokes it. The digest is in the run's summary.

```sh
gh workflow run image.yml --ref main -f version=0.7.6 -f publish=true
```

`version` names the published release to build; empty, the Dockerfile's pin is used. For a named version the archives'
checksums are the release's own `.sha256` assets and the revision is the commit its tag points to, so a release is
published right after it is cut, without a pull request to pin it first. The pin stays the version the read-only
builds check. A published tag is never moved.

## Why not Alpine (yet)

The release archive is built against glibc; copying it into Alpine (musl) is not supported. A native musl build was
checked for 0.6.11 (#1237): the same source builds for `x86_64-unknown-linux-musl` with no code change, linked
dynamically (`-C target-feature=-crt-static`; a static musl binary cannot `dlopen`), and in a clean `alpine:3.22` as
uid 10001 it passed the smoke above, compiled hot functions with the JIT, loaded the C sample through `--ext` and ICU
76.1 for collation. It needs `libgcc` (and `libstdc++` for ICU). What it lacks is an official package: the release
publishes no musl archive (`tools/package.sh` knows no musl platform), and this image only repackages published
archives. An Alpine variant therefore waits for a musl archive in the release, which is a release-process decision.
