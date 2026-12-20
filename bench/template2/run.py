#!/usr/bin/env python3
"""Template2 keyed/direct/Mustache comparison; internal micro-v2 timing in Docker."""
import argparse
import hashlib
import html
import json
from pathlib import Path
import shutil
import statistics
import sys
import tempfile

MICRO = Path(__file__).resolve().parents[1] / 'micro'
sys.path.insert(0, str(MICRO))
from run import Docker, bounded, digest  # noqa: E402

KINDS = ('keyed', 'direct', 'mustache')
INPUTS = (('Ada<&', 'Hello & bye'), ('Bob', 'Welcome'))
TOK = '% params (title, body is string);\n<h1><%= title %></h1>\n<p><%= body %></p>\n'
MUSTACHE = '<h1>{{title}}</h1>\n<p>{{body}}</p>\n'
EXPECTED = tuple(f'<h1>{html.escape(t)}</h1>\n<p>{html.escape(b)}</p>\n' for t, b in INPUTS)


def literal(value):
    return json.dumps(value, ensure_ascii=False)


def source(kind):
    expression = {
        'keyed': 'let out = TextBuffer();\n        templates.render(=> "page0000", title: titles[j], body: bodies[j]).write(out);\n        out.string();',
        'direct': 'let out = TextBuffer();\n        page.Rendering(title: titles[j], body: bodies[j]).write(out);\n        out.string();',
        'mustache': 'mustache.string(data[j]);',
    }[kind]
    return '''module bench/template2;
import "support/harness" take Measurement;
import "template2" take Template2;
import "views/page0000" as page;
import "template/html" take HtmlTemplate;
import "json" take Json, JsonField;
import "strings/buffer" take TextBuffer;

object Bench {
    has templates is Template2;
    has mustache is HtmlTemplate;
    has titles, bodies is @string;
    has data is @Json;
    Bench() {
        templates = Template2();
        mustache = HtmlTemplate(''' + literal(MUSTACHE) + ''');
        titles = [''' + ', '.join(literal(t) for t, _ in INPUTS) + '''];
        bodies = [''' + ', '.join(literal(b) for _, b in INPUTS) + '''];
        data = [''' + ', '.join(f'Json(JsonField("title", {literal(t)}), JsonField("body", {literal(b)}))' for t, b in INPUTS) + '''];
    }
    rendered(j is int) is string {
        ''' + expression + '''
    }
    verify() is void {
        confirm self.rendered(0) == ''' + literal(EXPECTED[0]) + ''' else panic "wrong HTML for input 0";
        confirm self.rendered(1) == ''' + literal(EXPECTED[1]) + ''' else panic "wrong HTML for input 1";
    }
    run(i, n, acc is int) is int {
        if i == n { return acc; }
        let rendered = self.rendered(i % 2);
        self.run(i + 1, n, acc + rendered.length());
    }
}
main() is int {
    let measure = Measurement();
    let bench = Bench();
    bench.verify();
    let warm = bench.run(0, measure.warmup(), 0);
    let before = measure.start();
    let checksum = bench.run(0, measure.n(), 0);
    measure.finish(before, checksum, warm);
    0;
}
'''


def prepare(root, size):
    root.mkdir(parents=True, exist_ok=False)
    (root / 'views').mkdir()
    (root / 'support').mkdir()
    (root / 'support/harness.ok').write_text((MICRO / 'support/harness.ok').read_text().replace(' v1.0.0;', ';', 1))
    (root / 'blade.toml').write_text('''[module]
name = "template2_bench"
version = "1.0.0"
[build]
entry = "main.ok"
[[generate]]
inputs = ["views/**/*.tok"]
generator = "std:template2/generate"
''')
    for index in range(size):
        (root / 'views' / f'page{index:04}.tok').write_text(TOK)
    for kind in KINDS:
        (root / f'{kind}.ok').write_text(source(kind))
    shutil.copyfile(root / 'keyed.ok', root / 'main.ok')


def checksum(n):
    return (n // 2) * sum(map(len, EXPECTED)) + (n % 2) * len(EXPECTED[0])


def parse(output, n, warmup):
    fields = output.split()
    if len(fields) != 6 or fields[0] != 'micro-v2':
        raise ValueError(f'invalid micro-v2 output: {output!r}')
    got_n, got_w, elapsed, check, warm = map(int, fields[1:])
    if (got_n, got_w, check, warm) != (n, warmup, checksum(n), checksum(warmup)):
        raise ValueError('iteration count or independent checksum mismatch')
    if elapsed <= 0:
        raise ValueError('nonpositive elapsed time')
    return {'elapsed_ns': elapsed, 'ns_per_render': elapsed / n, 'checksum': check, 'warm_checksum': warm}


def summarize(samples):
    values = [s['ns_per_render'] for s in samples]
    median = statistics.median(values)
    spread = max(values) / min(values) - 1
    return {'median_ns': median, 'min_ns': min(values), 'max_ns': max(values),
            'spread': spread, 'mad_ns': statistics.median(abs(v - median) for v in values),
            'status': 'VALID' if spread <= .10 and min(s['elapsed_ns'] for s in samples) >= 10000000 else 'INCONCLUSIVE',
            'samples': samples}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--image', default='okkama-dev')
    parser.add_argument('--toolchain', help='frozen Linux installation, mounted at /toolchain')
    parser.add_argument('--stdlib', help='matching std directory')
    parser.add_argument('--okkama', default='/toolchain/bin/okkama')
    parser.add_argument('--blade', default='/toolchain/bin/blade')
    parser.add_argument('--n', type=int, default=10000)
    parser.add_argument('--warmup', type=int, default=10000)
    parser.add_argument('--runs', type=int, default=9)
    parser.add_argument('--catalogs', type=int, nargs='+', default=[4, 1000])
    parser.add_argument('--timeout', type=int, default=300)
    parser.add_argument('--revision')
    parser.add_argument('--build-profile')
    parser.add_argument('--output', type=Path, help='new JSON file outside the repository')
    parser.add_argument('--prepare-only', type=Path, help='write source projects only; execute nothing')
    args = parser.parse_args()
    if args.n <= 0 or args.warmup < 0 or args.runs < 3 or any(n < 1 for n in args.catalogs):
        parser.error('N/catalog sizes positive, warmup nonnegative, at least three series')
    if args.prepare_only:
        for size in args.catalogs:
            prepare(args.prepare_only.resolve() / f'catalog-{size}', size)
        return
    if not all((args.stdlib, args.toolchain, args.revision, args.build_profile, args.output)):
        parser.error('execution needs --toolchain --stdlib --revision --build-profile --output')
    if args.output.exists():
        parser.error('output exists; results are never overwritten')
    args.cpus, args.memory, args.output_bytes = 1, '2g', 1048576
    with tempfile.TemporaryDirectory(prefix='okkama-template2-bench-') as directory:
        work = Path(directory)
        docker = Docker(args, work)
        report = {'protocol': 'template2-micro-v2', 'configuration': vars(args).copy(),
                  'versions': {}, 'catalogs': {}, 'sample_order': []}
        report['configuration']['output'] = str(args.output)
        for name, binary in (('okkama', args.okkama), ('blade', args.blade)):
            report['versions'][name] = docker.run([binary, '--version'])[0].strip()
        report['image'] = json.loads(bounded(['docker', 'image', 'inspect', args.image])[0])[0]['Id']
        report['host'] = bounded(['docker', 'info', '--format', '{{.Name}}/{{.OSType}}/{{.Architecture}}/{{.KernelVersion}}'])[0].strip()
        report['binary_sha256'] = {name: docker.run(['sha256sum', binary])[0].split()[0]
                                   for name, binary in (('okkama', args.okkama), ('blade', args.blade))}
        report['stdlib_sha256'] = hashlib.sha256(''.join(str(p.relative_to(Path(args.stdlib).resolve())) + digest(p)
            for p in sorted(Path(args.stdlib).resolve().rglob('*.ok'))).encode()).hexdigest()
        for size in args.catalogs:
            root = work / f'catalog-{size}'
            prepare(root, size)
            # Blade owns the generated registry; never synthesize its source here.
            docker = Docker(args, root)
            docker.run([args.blade, 'generate'])
            samples = {kind: [] for kind in KINDS}
            for kind in KINDS:
                docker.run([args.okkama, 'build', f'/work/{kind}.ok', '-o', f'/work/{kind}.spb'])
                for count in (17, 31):
                    parse(docker.run([args.okkama, 'exec', f'/work/{kind}.spb', str(count), '3'])[0], count, 3)
            for series in range(args.runs):
                order = list(KINDS[series % 3:] + KINDS[:series % 3])
                if series % 2:
                    order.reverse()
                for kind in order:
                    report['sample_order'].append([size, series, kind])
                    result = parse(docker.run([args.okkama, 'exec', f'/work/{kind}.spb', str(args.n), str(args.warmup)])[0], args.n, args.warmup)
                    samples[kind].append(result)
            cells = {kind: summarize(values) for kind, values in samples.items()}
            cells['source_sha256'] = {str(p.relative_to(root)): digest(p) for p in sorted(root.rglob('*')) if p.is_file() and p.suffix in ('.ok', '.tok', '.toml')}
            report['catalogs'][str(size)] = cells
            for kind in KINDS:
                cell = cells[kind]
                print(f'{size:4} {kind:8} {cell["median_ns"]:.1f} ns/render  spread={cell["spread"]:.1%} {cell["status"]}')
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with args.output.open('x') as stream:
            json.dump(report, stream, indent=2)
            stream.write('\n')


if __name__ == '__main__':
    main()
