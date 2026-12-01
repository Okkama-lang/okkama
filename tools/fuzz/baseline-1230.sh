#!/usr/bin/env bash
# #1230 baseline (branch experiment/1230-baseline only, never merged): how much of exec's window is useful, on a
# fixed snapshot of the accumulated corpus against the seeds alone.
#
#     tools/fuzz/baseline-1230.sh SNAPSHOT OUT [SECONDS] [ORDER...]
#
# SNAPSHOT is an accumulated corpus/exec (an artifact copy); it is copied and never written. One build on one runner,
# the target exactly as run.sh runs it: ASAN_OPTIONS compress_stack_depot=2:atexit=1 (full-depth stacks,
# malloc_context_size untouched), libFuzzer's leak detection as its default, -rss_limit_mb=2048 -timeout=30
# -max_len=65536, the window SECONDS (default 1800, exec's nightly window). Arms, each from a fresh copy:
#   acc   — SNAPSHOT + the seeds + the pinned regressions (what run.sh fuzzes on a corpus cache hit);
#   seeds — the seeds + the pinned regressions (a cold nightly).
# ORDER (default: acc seeds seeds acc) repeats them on the same build. Each phase is timed apart: the fuzz build, the
# coverage build, the coverage replay of each starting corpus and of each run's final corpus, and every run (time to
# INITED from a wall-clock stamp on each libFuzzer line, then the mutation time). Nothing here touches the nightly's
# corpus or caches: the workflow restores no cache and saves none.
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
FUZZ="$ROOT/okkama-rs/fuzz"
SNAPSHOT="$(cd "$1" && pwd)"
mkdir -p "$2"
OUT="$(cd "$2" && pwd)"
TIME="${3:-1800}"
shift 3 2>/dev/null || shift $#
ORDER=("$@")
[[ ${#ORDER[@]} -eq 0 ]] && ORDER=(acc seeds seeds acc)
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
RUNS="$OUT/runs.tsv"
cd "$FUZZ"

stamp() { perl -MTime::HiRes=time -ne 'BEGIN { $| = 1 } printf "%.1f %s", time, $_'; }
now() { perl -MTime::HiRes=time -e 'printf "%.1f", time'; }
count() { find "$1" -type f | wc -l | tr -d ' '; }
# A corpus's identity: the sorted content hashes of its files (names do not matter to libFuzzer).
hashes() { find "$1" -type f -exec sha256sum {} + | cut -d' ' -f1 | sort; }
identity() { hashes "$1" | sha256sum | cut -c1-16; }
note() { echo "$*" | tee -a "$SUMMARY"; }

# What run.sh adds to corpus/exec before every run.
seed() {
    find "$ROOT/std" "$ROOT/conformance/cases" "$ROOT/okkama-rs/examples" "$FUZZ/seeds" -name '*.ok' -print0 |
        while IFS= read -r -d '' file; do
            cp -n "$file" "$1/$(cksum <"$file" | cut -d' ' -f1).ok"
        done
    cp -n "$FUZZ/regressions/exec/"* "$1/"
}

# Every pinned regression input is in the directory by content.
pinned() {
    local listing missing=0
    listing="$(hashes "$1")"
    for file in "$FUZZ/regressions/exec/"*; do
        if ! grep -x "$(sha256sum <"$file" | cut -d' ' -f1)" <<<"$listing" >/dev/null; then
            echo -n "missing $(basename "$file"); "
            missing=1
        fi
    done
    [[ $missing -eq 0 ]] && echo -n "all $(ls "$FUZZ/regressions/exec" | wc -l | tr -d ' ') pinned present"
}

# Coverage replay of a corpus as run.sh's --coverage does (coverage.sh on corpus/exec); its time and TOTAL line.
replay() { # NAME DIR
    local start end
    rm -rf corpus/exec coverage/exec coverage/exec.txt
    mkdir -p corpus/exec
    cp -R "$2/." corpus/exec/
    start="$(now)"
    "$ROOT/tools/fuzz/coverage.sh" "$HOST" exec >/dev/null 2>&1
    local status=$?
    end="$(now)"
    cp logs/exec-coverage.log "$OUT/replay-$1.log" 2>/dev/null
    cp coverage/exec.txt "$OUT/coverage-$1.txt" 2>/dev/null
    note "replay $1: rc=$status seconds=$(perl -e "printf '%.1f', $end - $start") files=$(count "$2") $(grep -h '^TOTAL' coverage/exec.txt 2>/dev/null | tr -s ' ')"
    rm -rf corpus/exec coverage/exec
}

note "== #1230 baseline $(date -u +%FT%TZ)"
note "revision $(git -C "$ROOT" rev-parse HEAD) runner ${RUNNER_NAME:-local} image ${ImageOS:-?} ${ImageVersion:-?}"
note "cpu $(nproc) x $(lscpu 2>/dev/null | sed -n 's/^Model name: *//p' | head -1); memory $(free -m 2>/dev/null | awk '/^Mem:/ {print $2}') MB"
note "$(rustc +nightly -V); $(cargo fuzz --version 2>/dev/null)"
note "ASAN_OPTIONS=$OPTIONS (leak detection: libFuzzer's default); libFuzzer ${LIMITS[*]} -max_total_time=$TIME; order ${ORDER[*]}"

start="$(now)"
if ! CARGO_BUILD_JOBS=2 cargo +nightly fuzz build --target "$HOST" exec >"$OUT/build.log" 2>&1 &&
    ! CARGO_BUILD_JOBS=1 cargo +nightly fuzz build --target "$HOST" exec >>"$OUT/build.log" 2>&1; then
    note "BUILD FAILED"
    exit 2
fi
note "fuzz build: $(perl -e "printf '%.1f', $(now) - $start") s"

mkdir -p "$WORK/seeds" "$WORK/acc" "$WORK/one"
seed "$WORK/seeds"
cp -R "$SNAPSHOT/." "$WORK/acc/"
seed "$WORK/acc"
note "snapshot: $(count "$SNAPSHOT") files, identity $(identity "$SNAPSHOT")"
note "seeds arm: $(count "$WORK/seeds") files, identity $(identity "$WORK/seeds"); $(pinned "$WORK/seeds")"
note "acc arm: $(count "$WORK/acc") files, identity $(identity "$WORK/acc"); $(pinned "$WORK/acc")"
hashes "$WORK/seeds" >"$OUT/hashes-seeds.txt"
hashes "$WORK/acc" >"$OUT/hashes-acc.txt"
note "acc ∩ seeds by content: $(comm -12 "$OUT/hashes-seeds.txt" "$OUT/hashes-acc.txt" | wc -l | tr -d ' ')"

# The coverage build alone: a replay of one small input.
cp "$(ls "$FUZZ/regressions/exec/"* | head -1)" "$WORK/one/"
replay build-one "$WORK/one"

replay start-seeds "$WORK/seeds"
replay start-acc "$WORK/acc"

printf 'run\tarm\tfiles_before\tfiles_after\tinited_s\tmutation_s\ttotal_s\texecs\tnew_units\tnew_after_inited\tcov_inited\tft_inited\tcov_end\tft_end\tpeak_rss_mb\tstackdepot\tseed\trc\n' >"$RUNS"
index=0
for arm in "${ORDER[@]}"; do
    index=$((index + 1))
    name="$index-$arm"
    dir="$WORK/run-$name"
    cp -R "$WORK/$arm" "$dir"
    before="$(count "$dir")"
    log="$OUT/run-$name.log"
    begin="$(now)"
    ASAN_OPTIONS="$OPTIONS" cargo +nightly fuzz run --target "$HOST" exec "$dir" -- \
        -max_total_time="$TIME" "${LIMITS[@]}" -print_final_stats=1 2>&1 | stamp >"$log"
    status=${PIPESTATUS[0]}
    end="$(now)"
    inited_at="$(grep -a 'INITED' "$log" | head -1 | cut -d' ' -f1)"
    done_at="$(grep -aE '^[0-9.]+ Done ' "$log" | head -1 | cut -d' ' -f1)"
    inited_line="$(grep -a 'INITED' "$log" | head -1)"
    end_line="$(grep -aP '\t(DONE|NEW|REDUCE|pulse) ' "$log" | tail -1)"
    field() { sed -nE "s/.* $1: ([0-9]+).*/\1/p" <<<"$2"; }
    stat() { sed -nE "s/.*stat::$1: *([0-9]+).*/\1/p" "$log" | head -1; }
    from="${inited_at:-$end}"
    new_after="$(awk -v at="${inited_at:-0}" '$1 >= at' "$log" | grep -acP '\tNEW ')"
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$name" "$arm" "$before" "$(count "$dir")" \
        "$(perl -e "printf '%.1f', $from - $begin")" "$(perl -e "printf '%.1f', ${done_at:-$end} - $from")" \
        "$(perl -e "printf '%.1f', $end - $begin")" "$(stat number_of_executed_units)" "$(stat new_units_added)" "$new_after" \
        "$(field cov "$inited_line")" "$(field ft "$inited_line")" "$(field cov "$end_line")" "$(field ft "$end_line")" \
        "$(stat peak_rss_mb)" "$(grep -aoE 'StackDepot: [0-9]+ ids; [0-9]+M allocated' "$log" | head -1)" \
        "$(grep -aoE 'INFO: Seed: [0-9]+' "$log" | head -1 | cut -d' ' -f3)" "$status" >>"$RUNS"
    note "run $name: rc=$status $(tail -1 "$RUNS" | cut -f3-)"
    note "  after: $(pinned "$dir")"
    hashes "$dir" >"$OUT/hashes-run-$name.txt"
    replay "end-$name" "$dir"
    rm -rf "$dir"
done
ls "$FUZZ/artifacts/exec" 2>/dev/null | sed 's/^/artifact: /' | tee -a "$SUMMARY"
column -t -s $'\t' "$RUNS" | tee -a "$SUMMARY"
rm -rf "$WORK"
