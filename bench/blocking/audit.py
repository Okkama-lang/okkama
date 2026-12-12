#!/usr/bin/env python3
"""#1447 single-binary A/B. Run prepare/counts/allocations under bench.lock."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import re
import shutil
import statistics
import subprocess

ROOT = Path(__file__).resolve().parents[2]
TARGET = Path(os.environ.get('CARGO_TARGET_DIR', '/Volumes/SamsungSSD/stuff/okkama-work/t-0710-1447'))
OUT = TARGET / 'sqlite-audit'
DB = ['prepared', 'unprepared', 'first-row', 'insert', 'batch100', 'scan1000']
SWITCHES = ['SPARROW_CORE_SQLITE_COMPACT_JOBS', 'SPARROW_CORE_SQLITE_INTEGER_WIDTH']
VARIANTS = {'base': (0, 0), 'base2': (0, 0), 'jobs': (1, 0),
            'width': (0, 1), 'all': (1, 1)}
STAGES = ['outside stages', 'parameters', 'packaging', 'operation box', 'job box',
          'oneshot', 'receiver Rc', 'cancel hook', 'native future', 'worker service',
          'reply publication', 'reply readers', 'driver', 'output box', 'reply send']


def env(variant='base', audit=False):
    return {**os.environ, 'CARGO_TARGET_DIR': str(TARGET), 'OKKAMA_STDLIB_DIR': str(ROOT/'std'),
            'SPARROW_CORE_COMPILE_THREADS': '0', 'OKKAMA_DEV': 'off', 'SPARROW_CORE_STATS': '0',
            'OKKAMA_SQLITE_AUDIT': str(int(audit)),
            **{k: str(v) for k, v in zip(SWITCHES, VARIANTS[variant])}}


def invoke(cmd, settings=None):
    p = subprocess.run(list(map(str, cmd)), env=settings or env(), cwd=ROOT,
                       capture_output=True, text=True, timeout=240)
    if p.returncode:
        raise RuntimeError(f'{cmd}: {p.returncode}\n{p.stdout}\n{p.stderr}')
    return p


def fields(stderr):
    result = {}
    for tag, key in [('OKKAMA_STARTUP_COUNT', None), ('allocation_stats', 'allocations'),
                     ('sqlite_stages', 'stages')]:
        match = re.search(r'^'+tag+r' (.+)$', stderr, re.M)
        if match:
            value = json.loads(match[1])
            if key:
                result[key] = value
            else:
                result.update(value)
    return result


def prepare(ladder):
    OUT.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(TARGET/'release/sparrow', OUT/'sparrow-instructions')
    (OUT/'sparrow-instructions').chmod(0o755)
    cases = []
    for name in DB:
        source = ROOT/'bench/blocking'/f'{name}.ok'
        cases.append((name, source, 4 if name in ['batch100', 'scan1000'] else 128))
    for source in sorted(ladder.glob('[0-1][0-9]-*/main.ok')):
        cases.append((source.parent.name, source, 1))
    assert len(cases) == 18, 'six SQLite fixtures plus the twelve ladder programs'
    manifest = []
    for name, source, repeats in cases:
        invoke([TARGET/'release/okkama', 'build', source, '-o', OUT/f'{name}.spb'])
        manifest.append({'case': name, 'source': str(source), 'repeats': repeats,
                         'source_sha256': hashlib.sha256(source.read_bytes()).hexdigest(),
                         'spb_sha256': hashlib.sha256((OUT/f'{name}.spb').read_bytes()).hexdigest()})
    (OUT/'fixtures.json').write_text(json.dumps(manifest, indent=2)+'\n')


def campaign(kind):
    fixtures = json.loads((OUT/'fixtures.json').read_text())
    if kind == 'allocations':
        fixtures = [f for f in fixtures if f['case'] in DB]
    if kind == 'allocations':
        shutil.copyfile(TARGET/'release/sparrow', OUT/'sparrow-allocations')
        (OUT/'sparrow-allocations').chmod(0o755)
    binary = OUT/('sparrow-instructions' if kind == 'counts' else 'sparrow-allocations')
    helper = OUT/'macos-count'
    records = []
    # First invocation of every fixture/variant is excluded after each build.
    for fixture in fixtures:
        for variant in VARIANTS:
            invoke([binary, OUT/(fixture['case']+'.spb'), 4, 2], env(variant, kind == 'allocations'))
    rng = random.Random(1447)
    for run in range(7):
        jobs = [(f, v, n) for f in fixtures for v in VARIANTS for n in [4, 12]]
        rng.shuffle(jobs)
        for fixture, variant, n in jobs:
            command = [binary, OUT/(fixture['case']+'.spb'), n, 2]
            if kind == 'counts':
                command.insert(0, helper)
            p = invoke(command, env(variant, kind == 'allocations'))
            data = fields(p.stderr)
            if kind == 'counts':
                assert data.get('instructions', 0) > 0
                assert 'allocations' not in data
            else:
                assert len(data['stages']) == 15
                for col in range(5):
                    assert sum(s[col] for s in data['stages']) == data['allocations'][col]
                assert data['stages'][1][5] > 0, 'macOS thread instruction counter missing'
            # Measurement's clock fields can vary; the checksum/operation count cannot.
            tokens = p.stdout.strip().splitlines()[-1].split()
            checksum = tokens[4:] if tokens[0] == 'micro-v2' else tokens
            if fixture['case'] in DB:
                m = (n+2)*fixture['repeats']
                expected = (sum(i % 1000 + 1 for i in range(m)) if fixture['case'] in ['prepared', 'unprepared']
                            else m*100 if fixture['case'] == 'batch100'
                            else m*1000 if fixture['case'] == 'scan1000' else m)
                assert checksum == [str(expected), '0'], (fixture['case'], n, checksum)
            peers = [r for r in records if r['case'] == fixture['case'] and r['n'] == n]
            assert all(r['checksum'] == checksum for r in peers), (fixture['case'], variant, n, checksum)
            records.append({'case': fixture['case'], 'variant': variant, 'run': run, 'n': n,
                            'repeats': fixture['repeats'], 'stdout': p.stdout, 'checksum': checksum,
                            **data})
        (OUT/(kind+'.json')).write_text(json.dumps(records, indent=2)+'\n')
        print(f'{kind} {run+1}/7', flush=True)
    (OUT/(kind+'-manifest.json')).write_text(json.dumps({
        'binary': str(binary), 'sha256': hashlib.sha256(binary.read_bytes()).hexdigest(),
        'switches': SWITCHES, 'variants': VARIANTS, 'rounds': 7}, indent=2)+'\n')


def steady(records, getter):
    return (statistics.median(getter(r) for r in records if r['n'] == 12)
            - statistics.median(getter(r) for r in records if r['n'] == 4))/(8*records[0]['repeats'])


def report():
    result = {}
    for kind in ['counts', 'allocations']:
        records = json.loads((OUT/(kind+'.json')).read_text())
        result[kind] = {}
        for case in sorted({r['case'] for r in records}):
            row = {}
            for variant in VARIANTS:
                rs = [r for r in records if r['case'] == case and r['variant'] == variant]
                assert len(rs) == 14
                if kind == 'counts':
                    row[variant] = (statistics.median(r['instructions'] for r in rs if r['n'] == 4)
                                    if case == '00-hello' else steady(rs, lambda r: r['instructions']))
                else:
                    row[variant] = {'requests': steady(rs, lambda r: r['allocations'][0]+r['allocations'][2]),
                                    'bytes': steady(rs, lambda r: r['allocations'][1]+r['allocations'][3]),
                                    'stages': [[steady(rs, lambda r, i=i, j=j: r['stages'][i][j])
                                                for j in range(7)] for i in range(15)]}
            result[kind][case] = row
    prepared = result['allocations']['prepared']
    # Mechanism assertions: remove only the measured intermediate storage.
    assert prepared['base']['stages'][3][0] == 3
    assert prepared['jobs']['stages'][3][0] == 0
    assert prepared['width']['stages'][1][0] < prepared['base']['stages'][1][0]
    assert prepared['all']['requests'] < prepared['base']['requests']
    (OUT/'summary.json').write_text(json.dumps(result, indent=2)+'\n')
    lines = ['| stage / query | allocations before | after | requested bytes before | after | diagnostic instructions before | after |',
             '|---|---:|---:|---:|---:|---:|---:|']
    for i, stage in enumerate(STAGES):
        a, b = [prepared[v]['stages'][i] for v in ['base', 'all']]
        instr = f'{a[5]:.0f} | {b[5]:.0f}' if i else '— | —'
        lines.append(f'| {stage} | {a[0]+a[2]:.3f} | {b[0]+b[2]:.3f} | {a[1]+a[3]:.1f} | {b[1]+b[3]:.1f} | {instr} |')
    (OUT/'stages.md').write_text('\n'.join(lines)+'\n')
    lines = ['| case | base instructions | A/A % | jobs % | width % | all % |',
             '|---|---:|---:|---:|---:|---:|']
    for case, row in result['counts'].items():
        changes = [100*(row[v]/row['base']-1) for v in ['base2', 'jobs', 'width', 'all']]
        lines.append(f'| {case} | {row["base"]:.0f} | '+ ' | '.join(f'{v:+.2f}' for v in changes)+' |')
    (OUT/'instructions.md').write_text('\n'.join(lines)+'\n')
    print((OUT/'stages.md').read_text())
    print((OUT/'instructions.md').read_text())


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('phase', choices=['prepare', 'counts', 'allocations', 'report'])
    parser.add_argument('--ladder', type=Path, default=Path('/Volumes/SamsungSSD/stuff/okkama-docs/benchmarks'))
    args = parser.parse_args()
    if args.phase == 'prepare':
        prepare(args.ladder)
    elif args.phase == 'report':
        report()
    else:
        campaign(args.phase)
