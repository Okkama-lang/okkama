#!/bin/bash
# #1201 (branch experiment/1201-baseline only, never merged).
# #1201 control measurement, run inside okkama-dev-ab: one server per (round, mode), ab -k against it.
#   bench.sh SPARROW SPB OUT ROUNDS N C MODES...
set -u
SPARROW=$1; SPB=$2; OUT=$3; ROUNDS=$4; N=$5; C=$6; shift 6; MODES=("$@")
mkdir -p "$OUT"
k=${#MODES[@]}
for ((r = 1; r <= ROUNDS; r++)); do
    for ((i = 0; i < k; i++)); do
        # Rotate the order each round, and reverse it every other round.
        j=$(( (i + r) % k )); (( r % 2 == 0 )) && j=$(( k - 1 - j ))
        mode=${MODES[$j]}
        "$SPARROW" "$SPB" "$mode" 2>/dev/null &
        pid=$!
        for t in $(seq 1 100); do curl -s -o /dev/null http://127.0.0.1:8080/ && break; sleep 0.05; done
        ab -k -n 2000 -c "$C" http://127.0.0.1:8080/ >/dev/null 2>&1
        ab -k -n "$N" -c "$C" -e "$OUT/r$r-$mode.csv" http://127.0.0.1:8080/ >"$OUT/r$r-$mode.txt" 2>&1
        rss=$(awk '/VmHWM/ {print $2}' /proc/$pid/status)
        echo "round=$r mode=$mode rss_hwm_kb=$rss" >>"$OUT/rss.txt"
        kill $pid; wait $pid 2>/dev/null
    done
done
