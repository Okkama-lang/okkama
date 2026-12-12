#!/usr/bin/env python3
"""Render diagnostic counters without conflating them with OS instructions."""
import json
from pathlib import Path
import statistics as st
OUT=Path('/Volumes/SamsungSSD/stuff/okkama-work/t-0710-7/blocking')

def difference(rs,key,component=None,factor=1):
    def read(r):
        v=r[key]
        return v if component is None else v[component]
    return (st.median(read(r) for r in rs if r['n']==12)-st.median(read(r) for r in rs if r['n']==4))/(8*factor)

if (OUT/'traces.json').exists():
    data=json.loads((OUT/'traces.json').read_text())
    lines=['| VM operation | awaited requests/replies | maintenance | perform jobs | ready poll | spin hit | recv job | pending polls |',
           '|---|---:|---:|---:|---:|---:|---:|---:|']
    details=[]
    for name in sorted({r['case'] for r in data}):
        rows=[]
        for r in data:
            if r['case']!=name: continue
            rows.append({**r, **{k.removeprefix('runtime.'):v for k,v in r['counters']['counters'].items()}})
        factor=4 if name in ['scan1000','batch100'] else 128
        keys=set().union(*(r.keys() for r in rows))
        interesting=[k for k in keys if k.startswith('sqlite ')]
        for r in rows:
            for k in interesting: r.setdefault(k,0)
        metrics={k:difference(rows,k,factor=factor) for k in interesting}
        request=sum(v for k,v in metrics.items() if k.startswith('sqlite request '))
        values=[request]+[metrics.get('sqlite '+k,0) for k in ['maintenance queued','jobs performed','queue ready','spin hit','recv job','reply pending polls']]
        lines.append('| '+name+' | '+' | '.join(f'{v:.3f}' for v in values)+' |')
        details.append({'case':name,**metrics})
    (OUT/'trace-summary.json').write_text(json.dumps(details,indent=2))
    (OUT/'trace-table.md').write_text('\n'.join(lines)+'\n')
    print('\n'.join(lines))

if (OUT/'allocations.json').exists():
    data=json.loads((OUT/'allocations.json').read_text())
    lines=['| case | Rust allocation/realloc requests (caller / worker for native) | requested bytes |', '|---|---:|---:|']
    details=[]
    for case in sorted({r['case'] for r in data}):
        rows=[r for r in data if r['case']==case]
        factor=rows[0]['repeats']
        if case.startswith('vm/'):
            alloc=difference(rows,'allocation_stats',0,factor)+difference(rows,'allocation_stats',2,factor)
            size=difference(rows,'allocation_stats',1,factor)+difference(rows,'allocation_stats',3,factor)
            text=f'{alloc:.2f}'
        else:
            alloc=[difference(rows,'allocs',j,factor) for j in [0,1]]
            size=[difference(rows,'bytes',j,factor) for j in [0,1]]
            text=' / '.join(f'{x:.2f}' for x in alloc)
        sizes=' / '.join(f'{x:.2f}' for x in size) if isinstance(size,list) else f'{size:.2f}'
        lines.append(f'| {case} | {text} | {sizes} |')
        details.append({'case':case,'allocations':alloc,'bytes':size})
    (OUT/'allocation-summary.json').write_text(json.dumps(details,indent=2))
    (OUT/'allocation-table.md').write_text('\n'.join(lines)+'\n')
    print('\n'.join(lines))

if (OUT/'counts-with-stats.json').exists():
    import re
    data=json.loads((OUT/'counts-with-stats.json').read_text())
    lines=['| VM operation (--stats diagnostic) | heap requested bytes/op | async frames/op | collections/op |', '|---|---:|---:|---:|']
    for case in sorted({r['case'] for r in data if r['case'].startswith('vm/')}):
        rows=[]
        for r in data:
            if r['case']!=case or r['run']>=7: continue
            counts={m[2]:int(m[1]) for m in re.finditer(r'^\s*(\d+) (.+)$',r['stderr'],re.M)}
            rows.append({**r,**counts})
        keys=['heap bytes allocated','alloc runtime async frame, count','collections']
        for r in rows:
            for key in keys: r.setdefault(key,0)
        values=[difference(rows,k,factor=rows[0]['repeats']) for k in keys]
        lines.append('| '+case+' | '+' | '.join(f'{v:.3f}' for v in values)+' |')
    (OUT/'heap-table.md').write_text('\n'.join(lines)+'\n')
    print('\n'.join(lines))
