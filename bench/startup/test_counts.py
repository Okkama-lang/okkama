"""Tests of attribution accounting and rejected measurements; no timing or native build."""
import importlib.util
import json
from pathlib import Path
import subprocess
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location("startup_counts", Path(__file__).with_name("counts.py"))
COUNTS = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(COUNTS)


class Attribution(unittest.TestCase):
    def events(self):
        events = [{"name": "instruction boundary", "phase": "main entry", "instructions": "100"},
                  {"name": "instruction boundary", "phase": "before devtrace finish", "instructions": "1100"}]
        for phase, count in {"read SPB": 10, "decode and verify SPB": 100, "runtime construction": 100,
                             "execute inclusive": 600, "first-call compilation inclusive": 400, "runtime drop": 50, "emit f": 100,
                             "codegen f": 200, "install f": 100}.items():
            events.append({"name": "instruction interval", "phase": phase, "instructions": str(count)})
        return events

    def test_nested_compile_work_is_subtracted_once(self):
        table = COUNTS.phase_table(self.events(), 1200)
        self.assertEqual(table["application and VM execution (excl compilation)"], 200)
        self.assertEqual(table["host/launcher and instrumentation gaps"], 140)
        self.assertEqual(table["devtrace reporting and process exit"], 100)
        self.assertEqual(sum(table.values()), 1200)

    def test_missing_unavailable_and_overlapping_phases_fail(self):
        for events in [self.events()[1:], self.events()[:-5],
                       self.events() + [{"name": "instruction counter unavailable"}],
                       self.events() + [{"name": "instruction interval", "phase": "emit f", "instructions": "9000"}]]:
            with self.subTest(events=events), self.assertRaises((ValueError, KeyError)):
                COUNTS.phase_table(events, 1200)

    def test_counter_output_must_be_unique_nonzero_and_semantically_correct(self):
        valid = COUNTS.PREFIX + json.dumps({"instructions": 42}).encode() + b"\n"
        for stdout, stderr in [(b"wrong", valid), (b"ok", b""), (b"ok", valid * 2),
                               (b"ok", COUNTS.PREFIX + b'{"instructions":0}\n')]:
            with self.subTest(stdout=stdout, stderr=stderr), patch.object(COUNTS, "checked", return_value=
                    subprocess.CompletedProcess([], 0, stdout, stderr)), self.assertRaises(ValueError):
                COUNTS.sample("counter", ["program"], {}, ".", b"ok")

    def test_closure_units_and_logical_inline_entries_are_distinguished(self):
        units = [{"name": "unit emitted", "function": str(f), "closure": "true"} for f in (1, 2)]
        events = units + [{"name": "unit speculated", "function": str(f)} for f in (1, 2, 3)]
        table = COUNTS.function_table(events, {"jit-calls.entry 1": 1, "jit-calls.closure 3": 2})
        self.assertEqual(table["called_at_least_once"], 2)
        self.assertEqual(table["called_exactly_once"], 1)
        self.assertEqual(table["compiled_functions_called_at_least_once"], 1)
        self.assertEqual(table["compiled_functions_called_exactly_once"], 1)
        self.assertEqual(table["speculated_functions_never_entered"], [2])
        self.assertEqual(table["closure_units_for_functions_never_entered"], [units[1]])
        requests = [{"name": "closure entry requested", "source": "9", "function": "2", "captures": str(n)} for n in (0, 1)]
        table = COUNTS.function_table(events + requests, {})
        self.assertEqual(table["compiled_closure_requests_from_unentered_sources"], [requests[0]])


if __name__ == "__main__":
    unittest.main()
