# Loops, branches and calls against Go (#1524)

`loops.ok` and `main.go` hold the same kernels: loops over a range and an array, `map`/`filter`/`reduce`, a two-pointer
search, branches, recursion, role dispatch and small objects. `compare.py` builds both, runs every engine in turn,
refuses unequal results and prints the best time of a step.

```sh
OKKAMA_STDLIB_DIR=std python3 bench/loops/compare.py --okkama okkama-rs/target/release/okkama \
    before=../base/sparrow after=okkama-rs/target/release/sparrow --json result.json
```

It needs Go and a quiet machine; never in CI.

## Results, 2026-12-16

Apple M2 Max, macOS 27.2.1, Go 1.26.1, plain release builds, nanoseconds per step, best of 15. *before* is the tier branch
(`19852753e`), *after* adds #1525 and #1526.

| Kernel | Go | before | after | after / Go | instructions: Go, before, after |
|---|---:|---:|---:|---:|---|
| `for` over a range (`for-range`) | 0.29 | 1.38 | 0.41 | 1.4× | 4.2, 40.0, 8.7 |
| `loop` (`loop`) | 0.29 | 0.58 | 0.41 | 1.4× | 4.2, 13.0, 8.7 |
| `for` over an array (`for-array`) | 0.30 | 2.02 | 0.60 | 2.0× | 5.4, 60.0, 17.4 |
| array by index (`array-index`) | 0.33 | 2.04 | 0.60 | 1.8× | 5.4, 60.0, 17.4 |
| `reduce` (`reduce`) | 0.31 | 2.16 | 0.60 | 1.9× | 5.4, 63.9, 17.4 |
| `map` (`map`) | 0.71 | 2.56 | 2.53 | 3.6× | 12.2, 74.4, 72.8 |
| `filter` (`filter`) | 1.72 | 2.66 | 2.62 | 1.5× | 28.0, 77.3, 75.7 |
| map → filter → reduce (`chain`) | 2.76 | 7.16 | 7.25 | 2.6× | 43.0, 164.9, 162.0 |
| two-pointer search (`search`) | 0.79 | 3.16 | 1.44 | 1.8× | 14.4, 91.2, 39.1 |
| `for`, constant step (`plain`) | 0.29 | 1.27 | 0.40 | 1.4× | 4.2, 37.0, 8.7 |
| `for` + comparison (`branch`) | 0.58 | 2.01 | 0.87 | 1.5× | 7.2, 51.5, 15.2 |
| `for` + `i % 3` (`rem`) | 0.65 | 1.78 | 0.67 | 1.0× | 10.2, 51.0, 17.7 |
| `for` + `if i % 3 == 0` (`divisible`) | 0.58 | 1.91 | 0.82 | 1.4× | 10.2, 54.3, 20.3 |
| `for` + a chain of `if` (`branches`) | 1.20 | 2.48 | 1.61 | 1.3× | 17.0, 72.1, 31.1 |
| recursive calls (`fib`) | 0.93 | 1.35 | 1.35 | 1.5× | 16.1, 40.0, 39.2 |
| role call (`role`) | 1.60 | 4.62 | 4.58 | 2.9× | 23.4, 127.0, 125.4 |
| 1M small objects (`alloc`) | 20.76 | 8.06 | 8.01 | 0.4× | 930.7, 217.6, 210.3 |

### After #1528 and #1527

#1528 inlines short role methods in loops. #1527 keeps ints bare in loops that fill arrays, make objects or call short methods.
The same machine, best of 15, measured together. The other kernels are as above.

| Kernel | Go | #1528 | #1527 | #1527 / Go | instructions: Go, #1528, #1527 |
|---|---:|---:|---:|---:|---|
| `map` (`map`) | 0.69 | 2.48 | 1.20 | 1.7× | 12.3, 72.8, 36.3 |
| `filter` (`filter`) | 1.60 | 2.58 | 1.34 | 0.8× | 27.9, 75.7, 37.2 |
| map → filter → reduce (`chain`) | 2.53 | 7.07 | 2.91 | 1.2× | 43.2, 162.0, 79.9 |
| role call (`role`) | 1.57 | 3.39 | 1.83 | 1.2× | 23.4, 98.3, 50.3 |
| 1M small objects (`alloc`) | 20.02 | 7.86 | 6.26 | 0.3× | 932.3, 210.4, 143.4 |

### Recursion (#1527, #1532)

A function calls its own code directly, and a frame moves the stack pointer once. `fib`: 1.34 → 1.20 ns, 38.4 → 34.2 instructions
(Go 0.93, 16.1). The other kernels do not change.

### Early sealing by default (#1529)

`map` 1.22 → 1.10 ns (Go 0.70), `filter` 1.40 → 1.27 (Go 1.67), map → filter → reduce 2.99 → 2.81 (Go 2.67). The other kernels stay
within 4%.

The instruction counts take in process start, spread over all steps. Go's ints wrap silently at 64 bits; Okkama's grow, so one
check per new number stays.

### Read `alloc` with care (#1545)

`alloc` takes 32 bytes a step, and the collector's threshold doubles, so its last collection falls on the very end of the
array. A few bytes decide whether everything is alive then or nothing: the steady time is 6.5 or 11.5 ns a step, by the count
of objects alone, with the tier and without it (#1559). The first calls of a tiered run look like a warm-up for the same
reason. With objects of 1, 3, 4 or 5 ints the first ten calls take the same time in both modes. Compare `alloc` over several
counts, or not at all.
