# Template2 render comparison

Run this after freezing a Linux release installation and its matching std. The
runner uses the bounded Docker runner from `bench/micro`: one CPU, 2 GiB memory,
no network, read-only installation/source and root filesystem. It never falls
back to host execution. Do not run concurrently with builds or other benchmarks.

```sh
python3 bench/template2/run.py --image okkama-dev \
  --toolchain /absolute/path/to/frozen-linux-install \
  --stdlib /absolute/path/to/matching/std \
  --revision COMMIT --build-profile 'release fat-LTO' \
  --n 10000 --warmup 10000 --runs 9 --catalogs 4 1000 \
  --output /tmp/template2-campaign-01.json
```

The Linux installation must provide `bin/okkama` and `bin/blade`. `--okkama` and
`--blade` can override their container paths. The image must contain Python,
`sha256sum`, and the runtime dependencies. `--timeout` bounds each command,
including large-catalog generation/build (default 300 seconds).

For each catalog, Blade normally generates all `.tok` files and its registry.
The runner compiles three programs before sampling:

- `Template2().render(=> "page0000", title: ..., body: ...).write(buffer)`;
- direct `page0000.Rendering(title: ..., body: ...).write(buffer)`;
- Mustache `template/html.HtmlTemplate(...).string(data)`.

All produce the same complete string. Inputs alternate between two prebuilt
fixtures, including `<` and `&`. Each process verifies both byte-exact outputs
before warming/timing. The independent Python checksum checks every warmup and
measured batch; N=17/31 probes precede timed series. Input parsing, fixture setup,
source generation, compilation, startup, verification and printing are outside
the internal micro-v2 timer. Loop/checksum work, rendering, allocation, GC and any
remaining tier transitions are inside. Input JSON and the Mustache template are
constructed once outside timing; this measures repeated rendering, not parsing
or per-request data conversion.

Series rotate the first implementation and reverse every other series. The
report preserves order, raw samples, N, warmup, tool versions, binary/std/source
hashes, Docker image/host, declared revision and build flags, median, range, MAD
and full-range spread. Batches under 10 ms or spread above 10% are INCONCLUSIVE.
Repeat with W/2W/4W and N/2N/4N before interpreting short/noisy campaigns. The
keyed/direct difference should be assessed against their spread; a historical
2.5x Mustache ratio is a target to reproduce, not an expected result or automatic
pass. No old-generator baseline is included because the removed dynamic API
cannot compile these keyed call sites; measure an explicitly compatible old
workload separately. Do not commit result files or generated projects.

To inspect generated benchmark sources without executing a program:

```sh
python3 bench/template2/run.py --prepare-only /tmp/template2-sources --catalogs 4 1000
python3 -m unittest discover -s bench/template2 -p 'test_*.py'
```

The preparation directory must not already contain the selected catalog
subdirectories; existing projects and output reports are never overwritten.
