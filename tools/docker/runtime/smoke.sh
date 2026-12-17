#!/usr/bin/env bash
# Smoke of the runtime image (#1237), through its own entrypoint and with a public program mounted read-only:
#
#     [PLATFORM=linux/arm64] tools/docker/runtime/smoke.sh IMAGE VERSION [EXTENSION]
#
# IMAGE is a local tag or a pulled reference (repository@sha256:…) for PLATFORM, linux/amd64 by default. Checks the platform, the non-root user,
# `okkama --version`, hello and a std-heavy example from the repository, the JIT (machine code for a hot action), the
# license in the image, and TLS to a public site against the image's CA roots. EXTENSION, a build for PLATFORM of the
# CLI tests' C sample (okkama-rs/crates/okkama-cli/tests/extensions/c/sample.c with -DSAMPLE_ABI=1), also checks
# native extension loading with `--ext`. Exits non-zero on the first failure.
set -euo pipefail
IMAGE="${1:?image}"
VERSION="${2:?version}"
PLATFORM="${PLATFORM:-linux/amd64}"
case "$PLATFORM" in
    linux/amd64) MACHINE=x86_64 ;;
    linux/arm64) MACHINE=aarch64 ;;
    *) echo "unknown platform '$PLATFORM'" >&2; exit 2 ;;
esac
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
run() { docker run --rm --platform "$PLATFORM" "$@"; }
check() { # NAME EXPECTED ACTUAL
    if [[ "$2" == "$3" ]]; then echo "ok   $1: $3"; else echo "FAIL $1: expected '$2', got '$3'" >&2; exit 1; fi
}

# By the program in the container: for a tag of several architectures `docker image inspect` describes the host's.
check machine "$MACHINE" "$(run --entrypoint uname "$IMAGE" -m)"
check uid "10001:10001" "$(run --entrypoint sh "$IMAGE" -c 'echo "$(id -u):$(id -g)"')"
check user "10001:10001" "$(docker image inspect "$IMAGE" --format '{{.Config.User}}')"
check entrypoint "[okkama]" "$(docker image inspect "$IMAGE" --format '{{.Config.Entrypoint}}')"
check label-version "$VERSION" \
    "$(docker image inspect "$IMAGE" --format '{{index .Config.Labels "org.opencontainers.image.version"}}')"
# The first line of --version is the same in every release; -v is only in 0.10.0 and later (#1500).
check version "okkama $VERSION" "$(run "$IMAGE" --version | sed -n 1p)"
check license "GNU GENERAL PUBLIC LICENSE" \
    "$(run --entrypoint sh "$IMAGE" -c 'head -1 /usr/share/doc/okkama/LICENSE | sed "s/^ *//"')"
examples="$ROOT/okkama-rs/examples"
smoke="$ROOT/tools/docker/runtime/smoke"
check hello "Hello, Okkama!" "$(run --network none -v "$examples:/work:ro" "$IMAGE" run hello.ok)"
check stdlib "56036 hi" "$(run --network none -v "$examples:/work:ro" "$IMAGE" run collections.ok | paste -sd" " -)"
stats="$(mktemp)" # the stats go to stderr, the answer to stdout: kept apart, their interleaving is not fixed
check jit "75025" "$(run --network none -e SPARROW_CORE_STATS=1 -v "$smoke:/work:ro" "$IMAGE" run jit.ok 2>"$stats")"
code="$(awk '/machine code Fibonacci\.at, bytes/ { print $1 }' "$stats")"
if [[ "${code:-0}" -gt 0 ]]; then echo "ok   jit machine code: Fibonacci.at $code bytes"; else
    echo "FAIL jit: no machine code for Fibonacci.at" >&2; cat "$stats" >&2; exit 1; fi
rm -f "$stats"
check tls "200" "$(run -v "$smoke:/work:ro" "$IMAGE" run tls.ok https://example.com/)"
if [[ -n "${3:-}" ]]; then
    sample="$(mktemp -d)"
    cp "$3" "$sample/sample.so"
    cp "$ROOT/okkama-rs/crates/okkama-cli/tests/extensions/c/"{prog.ok,sample.ok} "$sample/"
    chmod -R a+rX "$sample"
    check extension "46 true hello 🐦 42 ASYNC BIRD" \
        "$(run --network none -v "$sample:/work:ro" "$IMAGE" run --ext /work/sample.so prog.ok 2>/dev/null | paste -sd" " -)"
    rm -rf "$sample"
fi
echo "image $(docker image inspect "$IMAGE" --format '{{.Id}}') size $(docker image inspect "$IMAGE" --format '{{.Size}}') bytes"
