#!/usr/bin/env python3
"""The #457 chain: one object with N methods, each calling the next; `main` calls the first.

Run with `SPARROW_CORE_NO_INLINE='*'` so that every method is compiled on its own.
"""

import sys


def chain(n):
    lines = [f"module chain{n} v1.0.0;", "", "object Chain {", "    Chain() {}"]
    for i in range(n):
        body = f"self.m{i + 1}(x + 1);" if i + 1 < n else "x;"
        lines.append(f"    m{i}(x is int) is int {{ {body} }}")
    lines += ["}", "", "main() is int {", "    let c = Chain();", f"    c.m0(0) - {n - 1};", "}"]
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    sys.stdout.write(chain(int(sys.argv[1]) if len(sys.argv) > 1 else 400))
