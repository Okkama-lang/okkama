#!/bin/bash
# #1201 A/B (experiment branch only, never merged): one server per (round, mode), ab -k against it.
#   bench.sh SPARROW SPB OUT ROUNDS N C SINK WORK MODES...
# SINK: null (stderr to /dev/null) | file (an ordinary file, no fsync) | pipe (a cat reader into a file).
# WORK: hello | item (item asks the upstream, started here on CPU 3). Server on CPUs 0-1, ab on CPU 2, upstream and
# the pipe reader on CPU 3. Per run: ab text and percentiles, server CPU ticks around the measured ab, lines written.
set -u
SPARROW=$1; SPB=$2; OUT=$3; ROUNDS=$4; N=$5; C=$6; SINK=$7; WORK=$8; shift 8; MODES=("$@")
mkdir -p "$OUT"
TCK=$(getconf CLK_TCK)
URL=http://127.0.0.1:8080/; [[ $WORK == item ]] && URL=http://127.0.0.1:8080/item/42
ticks() { awk '{print $14 + $15}' /proc/$1/stat; }
up=""
if [[ $WORK == item ]]; then
    taskset -c 3 "$SPARROW" "$SPB" upstream 2>/dev/null & up=$!
    for t in $(seq 1 100); do curl -s -o /dev/null http://127.0.0.1:8081/item/1 && break; sleep 0.05; done
fi
k=${#MODES[@]}
for ((r = 1; r <= ROUNDS; r++)); do
    for ((i = 0; i < k; i++)); do
        j=$(( (i + r) % k )); (( r % 2 == 0 )) && j=$(( k - 1 - j ))
        mode=${MODES[$j]}
        log="$OUT/r$r-$mode.log"; rm -f "$log"
        case $SINK in
            null) taskset -c 0,1 "$SPARROW" "$SPB" "$mode" "$WORK" 2>/dev/null & ;;
            file) taskset -c 0,1 "$SPARROW" "$SPB" "$mode" "$WORK" 2>"$log" & ;;
            pipe) taskset -c 0,1 "$SPARROW" "$SPB" "$mode" "$WORK" 2> >(taskset -c 3 cat >"$log") & ;;
        esac
        pid=$!
        probes=0
        for t in $(seq 1 100); do curl -s -o /dev/null "$URL" && { probes=1; break; }; sleep 0.05; done
        taskset -c 2 ab -k -n 2000 -c "$C" "$URL" >/dev/null 2>&1
        before=$(ticks $pid)
        taskset -c 2 ab -k -n "$N" -c "$C" -e "$OUT/r$r-$mode.csv" "$URL" >"$OUT/r$r-$mode.txt" 2>&1
        after=$(ticks $pid)
        rss=$(awk '/VmHWM/ {print $2}' /proc/$pid/status)
        kill -TERM $pid; wait $pid 2>/dev/null; sleep 0.2
        lines=0; [[ -f $log ]] && lines=$(wc -l <"$log")
        expected=0; [[ $mode != none && $SINK != null ]] && expected=$((probes + 2000 + N))
        echo "round=$r mode=$mode rss_hwm_kb=$rss cpu_s=$(echo "($after - $before) / $TCK" | bc -l) lines=$lines expected=$expected" >>"$OUT/runs.txt"
        [[ $SINK == null || $mode == none ]] || [[ $r -gt 1 ]] || cp "$log" "$OUT/sample-$mode.log"
        rm -f "$log"
    done
done
[[ -n $up ]] && { kill $up; wait $up 2>/dev/null; }
