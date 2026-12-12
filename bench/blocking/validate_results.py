#!/usr/bin/env python3
"""Validate the recorded workload checksums independently of execution mode."""
import hashlib
import json
from pathlib import Path
OUT=Path('/Volumes/SamsungSSD/stuff/okkama-work/t-0710-7/blocking')
records=json.loads((OUT/'counts.json').read_text())
assert len(records)==47*2*14
keys={(r['case'],r['run'],r['n']) for r in records}
assert len(keys)==len(records)
native_checks={}
for r in records:
    name=r['case']
    if name.startswith('native/'):
        key=(name.rsplit('/',1)[0],r['n'])
        assert native_checks.setdefault(key,r['stdout'])==r['stdout'],key
        continue
    op=name.split('/')[1]
    words=r['stdout'].split()
    assert words[0]=='micro-v2',name
    checksum=int(words[4])
    m=(r['n']+2)*r['repeats']
    if op in ['prepared','unprepared']:
        expected=sum(i%1000+1 for i in range(m))
    elif op in ['insert','first-row']:
        expected=m
    elif op=='batch100':
        expected=m*100
    elif op=='scan1000':
        expected=m*1000
    elif op.startswith('fs-'):
        expected=1024
    elif op=='sha256':
        expected=sum(hashlib.sha256(bytes([i%256,1,2,3,4,5,6,7])).digest()[0]%7 for i in range(r['n']*128))
    elif op=='zstd-round-trip':
        expected=sum((i%256+8)%7 for i in range(r['n']*128))
    elif op=='compression-native-write':
        expected=sum(i%23+1+255+1 for i in range(r['n']*128))
    else:
        raise AssertionError(op)
    assert checksum==expected,(name,r['n'],checksum,expected)
assert len(json.loads((OUT/'allocations.json').read_text()))==47*2*7
assert len(json.loads((OUT/'traces.json').read_text()))==6*2*7
print('1,316 instruction samples: unique keys, VM checksum oracles and native mode agreement OK; 658 allocations, 84 traces')
