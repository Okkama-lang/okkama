#!/usr/bin/env bash
# #1231 stage 1 (branch experiment/1231-prune only, never merged): does one offline -merge=1 pass over a copy of the
# #1230 snapshot keep every covered region and function and the pinned regressions, and how much load time does it
# save? No mutation series: the libFuzzer runs here stop after loading (-runs=0).
#
#     tools/fuzz/prune-1231.sh SNAPSHOT OUT
#
# SNAPSHOT (an artifact copy of corpus/exec) is copied and never written. The target runs exactly as run.sh runs it:
# ASAN_OPTIONS compress_stack_depot=2:atexit=1 (full stacks, malloc_context_size untouched), libFuzzer's leak
# detection as its default, -rss_limit_mb=2048 -timeout=30 -max_len=65536. Copies:
#   full   — SNAPSHOT + the seeds + the pinned regressions (what run.sh fuzzes on a cache hit; #1230's acc);
#   merged — full minimized with -merge=1 into an empty directory (the offline prune);
#   pruned — merged + the seeds + the pinned regressions (what run.sh would fuzz after the prune).
# Measured on one build: the merge (time, control file), the coverage replay of full and pruned as exact sets of
# covered regions and functions (llvm-cov export), and load-only runs in the order full pruned pruned full (time to
# INITED, libFuzzer cov/ft at load, units kept at load, peak RSS). Both copies are kept as archives.
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
FUZZ="$ROOT/okkama-rs/fuzz"
SNAPSHOT="$(cd "$1" && pwd)"
mkdir -p "$2"
OUT="$(cd "$2" && pwd)"
WORK="$OUT/work"
export OKKAMA_FUZZ_CARGO="$(command -v cargo)"
export PATH="$ROOT/tools/fuzz/locked-cargo:$PATH"
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-C force-frame-pointers=yes"
HOST="$(rustc +nightly -vV | sed -n 's/^host: //p')"
LLVM="$(rustc +nightly --print sysroot)/lib/rustlib/$HOST/bin"
if [[ -z "${ASAN_SYMBOLIZER_PATH:-}" ]]; then
    [[ -x "$LLVM/llvm-symbolizer" ]] && export ASAN_SYMBOLIZER_PATH="$LLVM/llvm-symbolizer"
fi
OPTIONS="compress_stack_depot=2:atexit=1"
LIMITS=(-rss_limit_mb=2048 -timeout=30 -max_len=65536)
SUMMARY="$OUT/summary.txt"
LOADS="$OUT/loads.tsv"
cd "$FUZZ"

stamp() { perl -MTime::HiRes=time -ne 'BEGIN { $| = 1 } printf "%.1f %s", time, $_'; }
now() { perl -MTime::HiRes=time -e 'printf "%.1f", time'; }
since() { perl -e "printf '%.1f', $(now) - $1"; }
count() { find "$1" -type f | wc -l | tr -d ' '; }
hashes() { find "$1" -type f -exec sha256sum {} + | cut -d' ' -f1 | sort; }
identity() { hashes "$1" | sha256sum | cut -c1-16; }
note() { echo "$*" | tee -a "$SUMMARY"; }

seed() {
    find "$ROOT/std" "$ROOT/conformance/cases" "$ROOT/okkama-rs/examples" "$FUZZ/seeds" -name '*.ok' -print0 |
        while IFS= read -r -d '' file; do
            cp -n "$file" "$1/$(cksum <"$file" | cut -d' ' -f1).ok"
        done
    cp -n "$FUZZ/regressions/exec/"* "$1/"
}

pinned() {
    local listing missing=0
    listing="$(hashes "$1")"
    for file in "$FUZZ/regressions/exec/"*; do
        if ! grep -x "$(sha256sum <"$file" | cut -d' ' -f1)" <<<"$listing" >/dev/null; then
            echo -n "missing $(basename "$file")=$(sha256sum <"$file" | cut -c1-16); "
            missing=1
        fi
    done
    [[ $missing -eq 0 ]] && echo -n "all $(ls "$FUZZ/regressions/exec" | wc -l | tr -d ' ') pinned present by sha256"
}

# Coverage replay as run.sh's --coverage does, then the exact covered sets from the same profile.
replay() { # NAME DIR
    rm -rf corpus/exec coverage/exec coverage/exec.txt
    mkdir -p corpus/exec
    cp -R "$2/." corpus/exec/
    local start status
    start="$(now)"
    "$ROOT/tools/fuzz/coverage.sh" "$HOST" exec >/dev/null 2>&1
    status=$?
    local seconds
    seconds="$(since "$start")"
    cp logs/exec-coverage.log "$OUT/replay-$1.log" 2>/dev/null
    cp coverage/exec.txt "$OUT/coverage-$1.txt" 2>/dev/null
    local sets=""
    if [[ $status -eq 0 ]]; then
        sets="$("$LLVM/llvm-cov" export -format=text -skip-expansions "target/coverage/$HOST/release/exec" \
            -instr-profile=coverage/exec/coverage.profdata -ignore-filename-regex='(\.cargo|rustc)/' 2>>"$OUT/replay-$1.log" |
            python3 "$ROOT/tools/fuzz/covsets-1231.py" "$OUT/sets-$1")"
    fi
    note "replay $1: rc=$status seconds=$seconds files=$(count "$2") $(grep -h '^TOTAL' coverage/exec.txt 2>/dev/null | tr -s ' ') | sets: $sets"
    rm -rf corpus/exec coverage/exec
}

# A load-only libFuzzer run: the seed pass, then exit before any mutation.
load() { # NAME DIR
    local dir="$WORK/load-$1" log="$OUT/load-$1.log" begin status
    rm -rf "$dir"
    cp -R "$2" "$dir"
    begin="$(now)"
    ASAN_OPTIONS="$OPTIONS" cargo +nightly fuzz run --target "$HOST" exec "$dir" -- \
        -runs=0 "${LIMITS[@]}" -print_final_stats=1 2>&1 | stamp >"$log"
    status=${PIPESTATUS[0]}
    local end inited_at line field
    end="$(now)"
    inited_at="$(grep -a 'INITED' "$log" | head -1 | cut -d' ' -f1)"
    line="$(grep -a 'INITED' "$log" | head -1)"
    field() { sed -nE "s/.* $1: ([0-9]+).*/\1/p" <<<"$line"; }
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$1" "$(count "$2")" \
        "$(perl -e "printf '%.1f', ${inited_at:-$end} - $begin")" "$(perl -e "printf '%.1f', $end - $begin")" \
        "$(field cov)" "$(field ft)" "$(sed -nE 's/.* corp: ([0-9]+)\/.*/\1/p' <<<"$line")" \
        "$(sed -nE 's/.*stat::peak_rss_mb: *([0-9]+).*/\1/p' "$log" | head -1)" \
        "$(grep -aoE 'StackDepot: [0-9]+ ids; [0-9]+M allocated' "$log" | head -1)" "$(count "$dir")" "$status" >>"$LOADS"
    note "load $1: $(tail -1 "$LOADS" | cut -f2-)"
    rm -rf "$dir"
}

note "== #1231 stage 1 $(date -u +%FT%TZ)"
note "revision $(git -C "$ROOT" rev-parse HEAD) runner ${RUNNER_NAME:-local} image ${ImageOS:-?} ${ImageVersion:-?}"
note "cpu $(nproc) x $(lscpu 2>/dev/null | sed -n 's/^Model name: *//p' | head -1); memory $(free -m 2>/dev/null | awk '/^Mem:/ {print $2}') MB"
note "$(rustc +nightly -V); $(cargo fuzz --version 2>/dev/null)"
note "ASAN_OPTIONS=$OPTIONS (leak detection: libFuzzer's default); libFuzzer ${LIMITS[*]}"

start="$(now)"
if ! CARGO_BUILD_JOBS=2 cargo +nightly fuzz build --target "$HOST" exec >"$OUT/build.log" 2>&1 &&
    ! CARGO_BUILD_JOBS=1 cargo +nightly fuzz build --target "$HOST" exec >>"$OUT/build.log" 2>&1; then
    note "BUILD FAILED"
    exit 2
fi
note "fuzz build: $(since "$start") s"

mkdir -p "$WORK/full" "$WORK/merged" "$WORK/one"
cp -R "$SNAPSHOT/." "$WORK/full/"
seed "$WORK/full"
snapshot_id="$(identity "$SNAPSHOT")"
full_id="$(identity "$WORK/full")"
note "snapshot: $(count "$SNAPSHOT") files, identity $snapshot_id"
note "full: $(count "$WORK/full") files ($(du -sk "$WORK/full" | cut -f1) KB), $(hashes "$WORK/full" | uniq | wc -l | tr -d ' ') unique, identity $full_id; $(pinned "$WORK/full")"
tar -C "$WORK" -czf "$OUT/archive-full.tgz" full
note "archive-full.tgz: sha256 $(sha256sum "$OUT/archive-full.tgz" | cut -c1-16)"

# The offline prune: one -merge=1 pass from full into an empty directory, on an isolated copy.
cp -R "$WORK/full" "$WORK/merge-input"
start="$(now)"
ASAN_OPTIONS="$OPTIONS" cargo +nightly fuzz run --target "$HOST" exec "$WORK/merged" "$WORK/merge-input" -- \
    -merge=1 -merge_control_file="$OUT/merge.control" "${LIMITS[@]}" 2>&1 | stamp >"$OUT/merge.log"
status=${PIPESTATUS[0]}
note "merge: rc=$status seconds=$(since "$start") in=$(count "$WORK/merge-input") out=$(count "$WORK/merged") ($(du -sk "$WORK/merged" | cut -f1) KB); merge input unchanged: $([[ "$(identity "$WORK/merge-input")" == "$full_id" ]] && echo yes || echo NO)"
note "merged alone: $(pinned "$WORK/merged")"
grep -aE 'MERGE-OUTER' "$OUT/merge.log" | cut -d' ' -f2- | tee -a "$SUMMARY"
rm -rf "$WORK/merge-input"
cp -R "$WORK/merged" "$WORK/pruned"
seed "$WORK/pruned"
note "pruned: $(count "$WORK/pruned") files ($(du -sk "$WORK/pruned" | cut -f1) KB), identity $(identity "$WORK/pruned"); $(pinned "$WORK/pruned")"
tar -C "$WORK" -czf "$OUT/archive-pruned.tgz" merged pruned

# The coverage build alone, then the two replays on it.
cp "$(ls "$FUZZ/regressions/exec/"* | head -1)" "$WORK/one/"
replay build-one "$WORK/one"
replay full "$WORK/full"
replay pruned "$WORK/pruned"
for kind in regions functions; do
    lost="$(comm -23 "$OUT/sets-full.$kind" "$OUT/sets-pruned.$kind" | tee "$OUT/lost-$kind.txt" | wc -l | tr -d ' ')"
    gained="$(comm -13 "$OUT/sets-full.$kind" "$OUT/sets-pruned.$kind" | tee "$OUT/gained-$kind.txt" | wc -l | tr -d ' ')"
    same_universe="$(cmp -s "$OUT/sets-full.$kind-all" "$OUT/sets-pruned.$kind-all" && echo same || echo DIFFERENT)"
    note "$kind covered: full $(wc -l <"$OUT/sets-full.$kind" | tr -d ' ') pruned $(wc -l <"$OUT/sets-pruned.$kind" | tr -d ' ') lost $lost gained $gained (universe $same_universe)"
done

printf 'load\tfiles\tinited_s\ttotal_s\tcov\tft\tcorp_kept\tpeak_rss_mb\tstackdepot\tfiles_after\trc\n' >"$LOADS"
index=0
for copy in full pruned pruned full; do
    index=$((index + 1))
    load "$index-$copy" "$WORK/$copy"
done
note "full identity after everything: $([[ "$(identity "$WORK/full")" == "$full_id" ]] && echo unchanged || echo CHANGED)"
ls "$FUZZ/artifacts/exec" 2>/dev/null | sed 's/^/artifact: /' | tee -a "$SUMMARY"
column -t -s $'\t' "$LOADS" | tee -a "$SUMMARY"
rm -rf "$WORK"
