#!/usr/bin/env bash
# #1214 experiment of 0.6.10 (branch experiment/1214-warm only; not for release/0610 or main): does filling the exec
# target's std cache before the first input (OKKAMA_FUZZ_WARM_STD=1, `linking::warm_std`) shorten the seed pass?
#
#     tools/fuzz/warm-experiment.sh ACCUMULATED OUT [SECONDS]
#
# ACCUMULATED is a nightly's corpus/exec (an artifact copy); it is copied and never written. One build, one runner,
# the same corpus copied twice, run.sh's options for exec (ASAN compress_stack_depot=2, -rss_limit_mb=2048,
# -timeout=30, -max_len=65536; leak detection as libFuzzer's default):
#   lazy — the target as on release/0610 (the cache fills while the seed pass runs);
#   warm — the same build with OKKAMA_FUZZ_WARM_STD=1.
# Each libFuzzer line gets a wall-clock stamp, so the time to INITED is measured.
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
FUZZ="$ROOT/okkama-rs/fuzz"
SOURCE="$(cd "$1" && pwd)"
mkdir -p "$2"
OUT="$(cd "$2" && pwd)"
TIME="${3:-600}"
WORK="$OUT/work"
export OKKAMA_FUZZ_CARGO="$(command -v cargo)"
export PATH="$ROOT/tools/fuzz/locked-cargo:$PATH"
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-C force-frame-pointers=yes"
HOST="$(rustc +nightly -vV | sed -n 's/^host: //p')"
if [[ -z "${ASAN_SYMBOLIZER_PATH:-}" ]]; then
    candidate="$(rustc +nightly --print sysroot)/lib/rustlib/$HOST/bin/llvm-symbolizer"
    [[ -x "$candidate" ]] && export ASAN_SYMBOLIZER_PATH="$candidate"
fi
OPTIONS="compress_stack_depot=2:atexit=1"
LIMITS=(-rss_limit_mb=2048 -timeout=30 -max_len=65536)
SUMMARY="$OUT/summary.txt"
cd "$FUZZ"

if ! CARGO_BUILD_JOBS=2 cargo +nightly fuzz build --target "$HOST" exec >"$OUT/build.log" 2>&1 &&
    ! CARGO_BUILD_JOBS=1 cargo +nightly fuzz build --target "$HOST" exec >>"$OUT/build.log" 2>&1; then
    echo "BUILD FAILED"
    exit 2
fi

stamp() { perl -MTime::HiRes=time -ne 'BEGIN { $| = 1 } printf "%.1f %s", time, $_'; }
now() { perl -MTime::HiRes=time -e 'printf "%.1f", time'; }
count() { find "$1" -type f | wc -l | tr -d ' '; }

# What run.sh adds to corpus/exec before every run.
seed() {
    find "$ROOT/std" "$ROOT/conformance/cases" "$ROOT/okkama-rs/examples" "$FUZZ/seeds" -name '*.ok' -print0 |
        while IFS= read -r -d '' file; do
            cp -n "$file" "$1/$(cksum <"$file" | cut -d' ' -f1).ok"
        done
    cp -n "$FUZZ/regressions/exec/"* "$1/"
}

# Every pinned regression input is in the directory by content. The listing is taken first: no `grep -q` in a
# pipeline under pipefail (the merge experiment's check reported a present input as missing that way).
pinned() {
    local listing missing=0
    listing="$(find "$1" -type f -exec sha1sum {} + | cut -d' ' -f1 | sort -u)"
    for file in "$FUZZ/regressions/exec/"*; do
        local sum
        sum="$(sha1sum <"$file" | cut -d' ' -f1)"
        if ! grep -x "$sum" <<<"$listing" >/dev/null; then
            echo "missing $(basename "$file")"
            missing=1
        fi
    done
    [[ $missing -eq 0 ]] && echo "all $(ls "$FUZZ/regressions/exec" | wc -l | tr -d ' ') pinned inputs present"
}

fuzz() { # NAME DIR [WARM]
    local start end status before
    before="$(count "$2")"
    start="$(now)"
    OKKAMA_FUZZ_WARM_STD="${3:-0}" ASAN_OPTIONS="$OPTIONS" cargo +nightly fuzz run --target "$HOST" exec "$2" -- \
        -max_total_time="$TIME" "${LIMITS[@]}" -print_final_stats=1 2>&1 | stamp >"$OUT/$1.log"
    status=${PIPESTATUS[0]}
    end="$(now)"
    echo "$1: rc=$status start=$start end=$end files_before=$before files_after=$(count "$2")" >>"$SUMMARY"
}

mkdir -p "$WORK"
cp -R "$SOURCE" "$WORK/full"
echo "accumulated: $(count "$SOURCE") files" >>"$SUMMARY"
seed "$WORK/full"
echo "full (accumulated + seeds + regressions): $(count "$WORK/full") files; pinned: $(pinned "$WORK/full")" >>"$SUMMARY"
cp -R "$WORK/full" "$WORK/lazy"
cp -R "$WORK/full" "$WORK/warm"

fuzz lazy "$WORK/lazy" 0
fuzz warm "$WORK/warm" 1
echo "pinned after lazy: $(pinned "$WORK/lazy"); after warm: $(pinned "$WORK/warm")" >>"$SUMMARY"

for name in lazy warm; do
    echo "== $name" >>"$SUMMARY"
    grep -aE "std modules parsed|INFO: seed corpus|pulse|INITED|RELOAD|^[0-9.]+ Done|stat::|StackDepot|Slowest unit|Stats:" \
        "$OUT/$name.log" >>"$SUMMARY"
    # The last status line before Done: coverage at the end of the window.
    grep -aE "^[0-9.]+ #[0-9]+[[:space:]]+(NEW|REDUCE|pulse)" "$OUT/$name.log" | tail -1 | sed 's/^/last: /' >>"$SUMMARY"
done
ls "$FUZZ/artifacts/exec" 2>/dev/null | sed 's/^/artifact: /' >>"$SUMMARY"
cat "$SUMMARY"
rm -rf "$WORK"
