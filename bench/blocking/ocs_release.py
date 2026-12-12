#!/usr/bin/env python3
"""Use the standard OCS Rust adapter with this lane's prebuilt release binary.
The stock adapter would run a forbidden unscoped debug cargo build. No fake test
results: all requests/capabilities go unchanged to the actual release CLI.
"""
import importlib.util
from pathlib import Path
import sys
import os
ROOT=Path(__file__).resolve().parents[2]
spec=importlib.util.spec_from_file_location('okkama_rust_adapter', ROOT/'conformance/adapters/rust/okkama_rust_adapter.py')
adapter=importlib.util.module_from_spec(spec)
spec.loader.exec_module(adapter)
adapter.ENGINES['sparrow']['profile']='release'
target=Path(os.environ.get('OCS_RUST_TARGET_DIR', os.environ.get('CARGO_TARGET_DIR', '/Volumes/SamsungSSD/stuff/okkama-work/t-0710-7')))
adapter.ENGINES['sparrow']['build']=[str(target/'release/okkama'),'--version']
raise SystemExit(adapter.main(sys.argv[1:]))
