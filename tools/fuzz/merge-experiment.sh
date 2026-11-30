#!/usr/bin/env bash
# #1214 experiment of 0.6.10 (branch experiment/1214-merge only; not for release/0610 or main): does minimizing the
# `exec` corpus with libFuzzer's -merge=1 leave more of the 600 s window for new inputs, with the same coverage and
# the pinned regression inputs kept?
#
#     tools/fuzz/merge-experiment.sh ACCUMULATED OUT [SECONDS]
#
# ACCUMULATED is a nightly's corpus/exec (an artifact copy); it is copied and never written. Everything happens in
# OUT/work; logs, listings and the summary go to OUT. One build, one runner, the options of run.sh for exec
# (ASAN compress_stack_depot=2, -rss_limit_mb=2048, -timeout=30, -max_len=65536):
#   base  — the accumulated corpus plus what run.sh adds before a run (seeds, regressions), fuzzed as today;
#   merge1 — the same input minimized into an empty directory, the regressions copied back (pinned);
#   cold  — the minimized corpus fuzzed (the first run after minimizing);
#   merge2 — cold's output plus seeds and regressions minimized again (the next nightly);
#   warm  — that corpus fuzzed.
# Each libFuzzer line gets a wall-clock stamp, so the time to INITED (the seed pass) is measured, not inferred.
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
bytes() { du -sk "$1" | cut -f1; }

# What run.sh adds to corpus/exec before every run.
seed() {
    find "$ROOT/std" "$ROOT/conformance/cases" "$ROOT/okkama-rs/examples" "$FUZZ/seeds" -name '*.ok' -print0 |
        while IFS= read -r -d '' file; do
            cp -n "$file" "$1/$(cksum <"$file" | cut -d' ' -f1).ok"
        done
    cp -n "$FUZZ/regressions/exec/"* "$1/"
}

# Every pinned regression input is in the directory, byte for byte (by content, whatever the file name).
pinned() {
    local missing=0
    for file in "$FUZZ/regressions/exec/"*; do
        local sum
        sum="$(sha1sum <"$file" | cut -d' ' -f1)"
        if ! find "$1" -type f -exec sha1sum {} + | cut -d' ' -f1 | grep -qx "$sum"; then
            echo "missing $(basename "$file")"
            missing=1
        fi
    done
    [[ $missing -eq 0 ]] && echo "all $(ls "$FUZZ/regressions/exec" | wc -l | tr -d ' ') pinned inputs present"
}

fuzz() { # NAME DIR
    find "$2" -type f -exec sha1sum {} + | sort >"$OUT/$1-before.sha1"
    local start end
    start="$(now)"
    ASAN_OPTIONS="$OPTIONS" cargo +nightly fuzz run --target "$HOST" exec "$2" -- \
        -max_total_time="$TIME" "${LIMITS[@]}" -print_final_stats=1 2>&1 | stamp >"$OUT/$1.log"
    local status=${PIPESTATUS[0]}
    end="$(now)"
    echo "$1: rc=$status start=$start end=$end files_before=$(wc -l <"$OUT/$1-before.sha1") files_after=$(count "$2")" >>"$SUMMARY"
}

merge() { # NAME FROM TO
    mkdir -p "$3"
    local start end
    start="$(now)"
    ASAN_OPTIONS="$OPTIONS" cargo +nightly fuzz run --target "$HOST" exec "$3" "$2" -- \
        -merge=1 "${LIMITS[@]}" 2>&1 | stamp >"$OUT/$1.log"
    local status=${PIPESTATUS[0]}
    end="$(now)"
    local merged
    merged="$(count "$3")"
    cp -n "$FUZZ/regressions/exec/"* "$3/"
    echo "$1: rc=$status start=$start end=$end in=$(count "$2") ($(bytes "$2") KB) merged=$merged out=$(count "$3") ($(bytes "$3") KB) pinned: $(pinned "$3")" >>"$SUMMARY"
}

mkdir -p "$WORK"
cp -R "$SOURCE" "$WORK/full"
echo "accumulated: $(count "$SOURCE") files" >>"$SUMMARY"
seed "$WORK/full"
echo "full (accumulated + seeds + regressions): $(count "$WORK/full") files ($(bytes "$WORK/full") KB); pinned: $(pinned "$WORK/full")" >>"$SUMMARY"

cp -R "$WORK/full" "$WORK/base"
fuzz base "$WORK/base"
merge merge1 "$WORK/full" "$WORK/min1"
fuzz cold "$WORK/min1"
cp -R "$WORK/min1" "$WORK/full2"
seed "$WORK/full2"
merge merge2 "$WORK/full2" "$WORK/min2"
fuzz warm "$WORK/min2"

for name in base cold warm; do
    echo "== $name" >>"$SUMMARY"
    grep -aE "INFO: seed corpus|INITED|^[0-9.]+ Done|stat::|StackDepot" "$OUT/$name.log" >>"$SUMMARY"
done
for name in merge1 merge2; do
    echo "== $name" >>"$SUMMARY"
    grep -aE "MERGE-OUTER|MERGE-INNER: [0-9]+ total|INFO: Seed|==[0-9]+==" "$OUT/$name.log" | head -20 >>"$SUMMARY"
done
ls "$FUZZ/artifacts/exec" 2>/dev/null | sed 's/^/finding: /' >>"$SUMMARY"
cat "$SUMMARY"
# The minimized corpora, for checking (an isolated copy; nothing here is cached).
tar -C "$WORK" -czf "$OUT/corpora.tgz" min1 min2
rm -rf "$WORK"
