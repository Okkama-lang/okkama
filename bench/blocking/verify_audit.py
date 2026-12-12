#!/usr/bin/env python3
"""#1447 behaviour checks using only this lane's prebuilt release CLI."""
import json
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[2]
TARGET = Path(os.environ.get('CARGO_TARGET_DIR', '/Volumes/SamsungSSD/stuff/okkama-work/t-0710-1447'))
OUT = TARGET/'sqlite-audit'
SWITCHES = ['SPARROW_CORE_SQLITE_COMPACT_JOBS', 'SPARROW_CORE_SQLITE_INTEGER_WIDTH']


def run(name, cmd, settings, cwd=ROOT, allowed=(0,)):
    print(name, flush=True)
    with (OUT/(name+'.log')).open('w') as log:
        p = subprocess.run(list(map(str, cmd)), cwd=cwd, env=settings,
                           stdout=log, stderr=subprocess.STDOUT, timeout=900)
    if p.returncode not in allowed:
        raise RuntimeError((name, p.returncode, (OUT/(name+'.log')).read_text()[-5000:]))
    return p.returncode


def main():
    OUT.mkdir(exist_ok=True)
    config = json.loads((ROOT/'conformance/adapters/rust/adapter.json').read_text())
    config['name'] = 'okkama-rust-prebuilt-release-1447'
    config['command'] = ['python3', '-I', str(ROOT/'bench/blocking/ocs_release.py')]
    config['env']['OCS_RUST_IMPLEMENTATION_ROOT'] = str(ROOT/'okkama-rs')
    config['env']['OCS_RUST_TARGET_DIR'] = str(TARGET)
    path = OUT/'ocs-release.json'
    path.write_text(json.dumps(config, indent=2)+'\n')
    results = []
    for enabled in [0, 1]:
        for interpret in [0, 1]:
            name = f'{"all" if enabled else "base"}-{"interp" if interpret else "jit"}'
            settings = {**os.environ, 'CARGO_TARGET_DIR': str(TARGET),
                        'OKKAMA_STDLIB_DIR': str(ROOT/'std'), 'OKKAMA_DEV': 'off',
                        'SPARROW_CORE_COMPILE_THREADS': '0', 'SPARROW_CORE_INTERPRET': str(interpret),
                        **{k: str(enabled) for k in SWITCHES}}
            run('std-sqlite-'+name, [TARGET/'release/okkama', 'run', '-t', 'std/db/sqlite.ok'], settings)
            destination = OUT/('ocs-'+name)
            cmd = ['./ocs', 'run', '--adapter', path, '--profile', 'full-release', '--case', 'L11.sqlite',
                   '-j', '4', '--quiet', '--out', destination, '--stdlib-root', ROOT/'std']
            for key in ['CARGO_TARGET_DIR', 'SPARROW_CORE_INTERPRET', 'SPARROW_CORE_COMPILE_THREADS', *SWITCHES]:
                cmd.extend(['--adapter-env', key+'='+settings[key]])
            if interpret:
                cmd.extend(['--timeout-scale', '4'])
            status = run('ocs-'+name, cmd, settings, ROOT/'conformance', (0, 1))
            raw = [json.loads(line) for line in (destination/'results.jsonl').read_text().splitlines()]
            selected = [r for r in raw if r['id'].startswith('L11.sqlite')]
            assert len(selected) == 11, (name, len(selected))
            assert all(r['status'] == 'PASS' for r in selected), [(r['id'], r['status']) for r in selected]
            assert all(r['status'] == 'NOT_RUN' for r in raw if r not in selected)
            results.append({'setting': name, 'sqlite_pass': len(selected), 'ocs_exit': status,
                            'not_run': len(raw)-len(selected)})
    settings = {**os.environ, 'CARGO_TARGET_DIR': str(TARGET), 'OKKAMA_STDLIB_DIR': str(ROOT/'std'),
                'OKKAMA_DEV': 'off', **{k: '1' for k in SWITCHES}}
    run('t-suite', ['python3', '-B', 'tools/t/run.py', '--configs', 'sparrow,sparrow-interp',
                    '--okkama', TARGET/'release/okkama', '--jobs', '4'], settings)
    run('counter-boundaries', ['python3', '-B', 'bench/blocking/test_counters.py'],
        {**settings, 'OKKAMA_BLOCKING_OUT': str(OUT)})
    (OUT/'verification.json').write_text(json.dumps(results, indent=2)+'\n')
    print(json.dumps(results, indent=2))


if __name__ == '__main__':
    main()
