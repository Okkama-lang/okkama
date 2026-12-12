#!/usr/bin/env python3
"""#7 count campaign. Run this WHOLE script under the release bench.lock.
Raw counts are process-wide; devtrace and allocations are separate diagnostic passes.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import re
import statistics as st
import subprocess
import shutil
import time

ROOT = Path(__file__).resolve().parents[2]
TARGET = Path('/Volumes/SamsungSSD/stuff/okkama-work/t-0710-7')
OUT = TARGET / 'blocking'
ENV = {**os.environ, 'OKKAMA_STDLIB_DIR': str(ROOT/'std'),
       'SPARROW_CORE_COMPILE_THREADS': '0', 'SPARROW_CORE_STATS': '0', 'OKKAMA_DEV': 'off'}
DB = ['prepared', 'unprepared', 'first-row', 'insert', 'batch100', 'scan1000']
VM = DB + ['fs-write', 'fs-sync', 'sha256', 'zstd-round-trip', 'compression-native-write']


def invoke(command, env=None):
    start = time.monotonic()
    p = subprocess.run(list(map(str, command)), cwd=ROOT, env=env or ENV,
                       capture_output=True, text=True, timeout=120)
    if p.returncode:
        raise RuntimeError(f'{command}: {p.returncode}\n{p.stdout}\n{p.stderr}')
    return p, time.monotonic()-start


def fields(stderr):
    result = {}
    for tag in ['OKKAMA_STARTUP_COUNT', 'OKKAMA_USAGE', 'OKKAMA_SWITCHES', 'PROBE']:
        found = re.search(r'^'+tag+r' (\{.*\})$', stderr, re.M)
        if found:
            result.update(json.loads(found[1]))
    if 'voluntary' in result:
        result['context_switches']=result['voluntary']+result['involuntary']
    allocs = re.search(r'^allocation_stats (\[.*\])$', stderr, re.M)
    if allocs:
        result['allocation_stats'] = json.loads(allocs[1])
    return result


def snapshot():
    OUT.mkdir(exist_ok=True)
    for source,name in [(TARGET/'release/sparrow','sparrow-instructions'),
                        (TARGET/'release/okkama','okkama-instructions'),
                        (TARGET/'release/examples/blocking_counts','native-instructions')]:
        shutil.copyfile(source,OUT/name)
        (OUT/name).chmod(0o755)


def prepare():
    OUT.mkdir(exist_ok=True)
    for name in VM:
        source = ROOT/'bench/blocking'/f'{name}.ok'
        if not source.exists():
            source = ROOT/'bench/micro/std'/f'{name}.ok'
        p, _ = invoke([TARGET/'release/okkama', 'build', source, '-o', OUT/f'{name}.spb'])
        (OUT/f'build-{name}.log').write_text(p.stdout+p.stderr)


def cases():
    result = []
    for name in VM:
        repeats = 4 if name in ['batch100','scan1000'] else 128 if name in DB else 8 if name.startswith('fs-') else 128
        result.append((f'vm/{name}', repeats, [OUT/'sparrow-instructions', OUT/f'{name}.spb'], ['256' if name not in DB and not name.startswith('fs-') else '2']))
    for op,size,repeats in [('noop',8,128), ('prepared',8,128), ('unprepared',8,128),
                            ('insert',8,128),('batch100',8,4),('scan1000',8,4),
                            ('sha256',8,128),('sha256',1048576,4),('zlib',8,128),
                            ('zlib',1048576,4),('fs-write',1024,8),('fs-sync',1024,8)]:
        for mode in ['inline','spin','sleep']:
            result.append((f'native/{op}/{size}/{mode}', repeats,
                           [OUT/'native-instructions', mode, op], [str(size),str(repeats)]))
    return result


def command_for(name,cmd,n,tail):
    if name.startswith('vm/') and name.split('/')[1] not in DB and not name.startswith('vm/fs-'):
        n *= 128
    return [*cmd,n,*tail]


def campaign(rounds, vm_only=False, fs_only=False):
    records = [r for r in json.loads((OUT/'counts-with-stats.json').read_text()) if r['case'].startswith('native/')] if vm_only else []
    selected = [c for c in cases() if c[0].startswith('vm/')] if vm_only else cases()
    if fs_only:
        records=[r for r in json.loads((OUT/'counts-before-fs-alignment.json').read_text()) if not r['case'].startswith('native/fs-')]
        selected=[c for c in cases() if c[0].startswith('native/fs-')]
    manifest = {name: hashlib.sha256(path.read_bytes()).hexdigest() for name,path in
                [('sparrow',OUT/'sparrow-instructions'),('okkama',OUT/'okkama-instructions'),
                 ('probe',OUT/'native-instructions'),('helper',OUT/'macos-count')]}
    (OUT/'manifest.json').write_text(json.dumps(manifest,indent=2))
    for name,_,cmd,tail in selected:
        invoke([OUT/'macos-count',*command_for(name,cmd,4,tail)],{**ENV,'TMPDIR':str(OUT)} if name.startswith('native/fs-') else ENV) # discard warm-up after build
    rng = random.Random(7)
    for run in range(rounds):
        work = [(case,n) for case in selected for n in [4,12]]
        rng.shuffle(work)
        for (name,repeats,cmd,tail),n in work:
            p,wall = invoke([OUT/'macos-count',*command_for(name,cmd,n,tail)],{**ENV,'TMPDIR':str(OUT)} if name.startswith('native/fs-') else ENV)
            record = {'case':name,'run':run,'n':n,'repeats':repeats,'wall_s':wall,
                      'stdout':p.stdout, 'stderr':p.stderr, **fields(p.stderr)}
            assert record.get('instructions',0)>0
            records.append(record)
        checks = {}
        for record in records:
            if record['run'] != run or not record['case'].startswith('native/'):
                continue
            key = (record['case'].rsplit('/',1)[0],record['n'])
            assert checks.setdefault(key,record['stdout']) == record['stdout'], key
        (OUT/'counts.json').write_text(json.dumps(records,indent=2))
        print(f'counts round {run+1}/{rounds}',flush=True)


def traces(rounds):
    records = []
    for run in range(rounds):
        for name in DB:
            for n in [4,12]:
                directory = OUT/'trace'/name/f'{run}-{n}'
                p,_ = invoke([TARGET/'release/sparrow', '--stats',OUT/f'{name}.spb',n,2],
                             {**ENV,'OKKAMA_DEV':'runtime','OKKAMA_DEV_OUT':str(directory)})
                counters = json.loads((directory/'counters.json').read_text())
                records.append({'case':name,'run':run,'n':n,'counters':counters,**fields(p.stderr)})
    (OUT/'traces.json').write_text(json.dumps(records,indent=2))


def allocations(fs_only=False):
    records=[r for r in json.loads((OUT/'allocations-before-fs-alignment.json').read_text()) if not r['case'].startswith('native/fs-')] if fs_only else []
    selected=[c for c in cases() if c[0].startswith('native/fs-')] if fs_only else cases()
    for run in range(7):
        for case,repeats,cmd,tail in selected:
            for n in [4,12]:
                # The VM pass is run after a separate allocation-stats release build.
                if case.startswith('vm/'):
                    cmd=[TARGET/'release/sparrow',*cmd[1:]]
                p,_=invoke(command_for(case,cmd,n,tail),{**ENV,'PROBE_ALLOCS':'1',**({'TMPDIR':str(OUT)} if case.startswith('native/fs-') else {})})
                values=fields(p.stderr)
                if case.startswith('vm/'):
                    assert 'allocation_stats' in values, 'build the allocation-stats binary first'
                records.append({'case':case,'run':run,'n':n,'repeats':repeats,**values})
        (OUT/'allocations.json').write_text(json.dumps(records,indent=2))
        print(f'allocations round {run+1}/7',flush=True)
    (OUT/'allocation-manifest.json').write_text(json.dumps({
        'sparrow':hashlib.sha256((TARGET/'release/sparrow').read_bytes()).hexdigest(),
        'probe':hashlib.sha256((OUT/'native-instructions').read_bytes()).hexdigest()},indent=2))


def report():
    data=json.loads((OUT/'counts.json').read_text())
    rows=[]
    for case in sorted({r['case'] for r in data}):
        rs=[{**r,'context_switches':r['voluntary']+r['involuntary']} for r in data if r['case']==case]
        factor=rs[0]['repeats']
        def steady(key,subset):
            vals={n:st.median([r[key] for r in subset if r['n']==n]) for n in [4,12]}
            return (vals[12]-vals[4])/(8*factor)
        half=len({r['run'] for r in rs})//2
        group_a=[r for r in rs if r['run']<half]
        group_b=[r for r in rs if r['run']>=half]
        row={'case':case,'repeats':factor}
        for key in ['instructions','voluntary','involuntary','context_switches','interrupt_wakeups','package_idle_wakeups','footprint','wall_s']:
            row[key]=steady(key,group_a)
        row['group_a']=steady('instructions',group_a)
        row['group_b']=steady('instructions',group_b)
        row['base_spread_pct']=100*(row['group_b']-row['group_a'])/row['instructions']
        row['footprint_peak']=st.median([r['footprint'] for r in group_a if r['n']==12])
        rows.append(row)
    (OUT/'summary.json').write_text(json.dumps(rows,indent=2))
    lines=['| case | instructions/op | base/base % | CS/op (nv+ni) | interrupt wakeups/op | footprint N12 |',
           '|---|---:|---:|---:|---:|---:|']
    for r in rows:
        lines.append(f"| {r['case']} | {r['instructions']:.0f} | {r['base_spread_pct']:+.2f} | {r['context_switches']:.3f} | {r['interrupt_wakeups']:.3f} | {r['footprint_peak']:.0f} |")
    (OUT/'table.md').write_text('\n'.join(lines)+'\n')
    print('\n'.join(lines))


if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('phase',choices=['fs-aligned','all','snapshot','prepare','counts','counts-vm','trace','allocations','report'])
    parser.add_argument('--rounds',type=int,default=14)
    args=parser.parse_args()
    def all_phases():
        prepare()
        subprocess.run(['python3',str(ROOT/'bench/blocking/test_counters.py')],env=ENV,check=True)
        campaign(args.rounds)
        traces(7)
        report()
    def fs_aligned():
        campaign(args.rounds,fs_only=True)
        allocations(fs_only=True)
        report()
    {'fs-aligned':fs_aligned,'all':all_phases,'snapshot':snapshot,'prepare':prepare,'counts':lambda:campaign(args.rounds),'counts-vm':lambda:campaign(args.rounds,True),'trace':lambda:traces(args.rounds),
     'allocations':allocations,'report':report}[args.phase]()
