#!/bin/sh
# frame-check.sh BINARY: fail when `ops::rt_exec`, which runs every generic instruction, allocates a stack frame of
# more than 1 KiB or probes its stack (0.7.3 micro regression: an inlined `worker::spawn` put a whole `Runtime` on
# that frame, and the runtime's size became the cost of every call; docs/map/decisions.md). Runs where GNU objdump
# and nm are (the okkama-dev image; toolchain.sh calls it there). aarch64 and x86_64.
set -eu
binary=$1
# v0 mangling ends in `3ops7rt_exec`, legacy mangling in `3ops7rt_exec17h<hash>E`.
symbol=$(nm "$binary" | awk '$2 ~ /^[tT]$/ && $3 ~ /3ops7rt_exec(17h[0-9a-f]+E)?$/ { print $3; exit }')
[ -n "$symbol" ] || { echo "frame-check: error: no ops::rt_exec symbol in $binary" >&2; exit 2; }
objdump -d --no-show-raw-insn --disassemble="$symbol" "$binary" | head -n 60 | awk -v limit=1024 '
  function number(text,   n, i, c) {  # a decimal or 0x hexadecimal immediate (mawk has no strtonum)
    if (text !~ /^0x/) return text + 0
    n = 0
    for (i = 3; i <= length(text); i++) { c = index("0123456789abcdef", substr(text, i, 1)); if (!c) break; n = n * 16 + c - 1 }
    return n
  }
  /str[ \t]+xzr, \[sp\]|or[lq]?[ \t]+\$0x0,\(%rsp\)|probestack/ { probe = 1 }
  /sub[ \t]+sp, sp, #/ { match($0, /#(0x[0-9a-f]+|[0-9]+)/); size += number(substr($0, RSTART + 1, RLENGTH - 1)) * ($0 ~ /lsl #12/ ? 4096 : 1) }
  /sub[ \t]+\$0x[0-9a-f]+,%rsp/ { match($0, /\$0x[0-9a-f]+/); size += number(substr($0, RSTART + 1, RLENGTH - 1)) }
  END {
    if (probe || size > limit) { printf "frame-check: rt_exec allocates %d bytes%s (limit %d)\n", size, probe ? " with stack probes" : "", limit > "/dev/stderr"; exit 1 }
    printf "frame-check: rt_exec frame %d bytes, no stack probe\n", size
  }'
