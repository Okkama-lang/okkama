"""Dry checks of the startup measurement protocol; no macOS or compiler required."""
import importlib.util
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location("macos_startup", Path(__file__).with_name("macos-startup.py"))
STARTUP = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(STARTUP)


class StartupMeasurements(unittest.TestCase):
    def test_a_real_counter_is_required(self):
        for stderr in [b"", b"OKKAMA_STARTUP_COUNT {\"instructions\":0}\n",
                       b"OKKAMA_STARTUP_COUNT {\"instructions\":1}\n" * 2]:
            with self.subTest(stderr=stderr), patch.object(STARTUP.subprocess, "run", return_value=
                    subprocess.CompletedProcess([], 0, b"", stderr)):
                with self.assertRaisesRegex(RuntimeError, "missing instruction count"):
                    STARTUP.sample(Path("counter"), Path("binary"), [])

    def test_child_output_and_status_are_preserved(self):
        stderr = b"diagnostic\nOKKAMA_STARTUP_COUNT {\"instructions\":123}\n"
        with patch.object(STARTUP.subprocess, "run", return_value=subprocess.CompletedProcess([], 7, b"output", stderr)):
            count, output = STARTUP.sample(Path("counter"), Path("binary"), ["--version"])
        self.assertEqual(count, {"instructions": 123})
        self.assertEqual(output, (7, b"output", b"diagnostic\n"))

    def test_only_equivalent_successful_commands_are_compared(self):
        with tempfile.TemporaryDirectory() as directory:
            binaries = {"base": Path(directory) / "base", "new": Path(directory) / "new"}
            for binary in binaries.values():
                binary.write_bytes(b"binary")
            for first, second in [((1, b"", b"failed"), (0, b"", b"")),
                                  ((0, b"a", b""), (0, b"b", b"")),
                                  ((0, b"", b"a"), (0, b"", b"b"))]:
                with self.subTest(first=first, second=second), patch.object(STARTUP, "sample",
                        side_effect=[({"instructions": 1}, first), ({"instructions": 1}, second)]
                        + [({"instructions": 1}, first)] * 6):
                    with self.assertRaises(RuntimeError):
                        STARTUP.measure(Path("counter"), binaries, [], 3, 1173)

    def test_each_binary_has_samples_and_a_median_without_warmup(self):
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / "binary"
            binary.write_bytes(b"binary")
            output = (0, b"version\n", b"")
            values = [999, 30, 10, 20]
            with patch.object(STARTUP, "sample", side_effect=[({"instructions": v}, output) for v in values]):
                report = STARTUP.measure(Path("counter"), {"base": binary}, ["--version"], 3, 1173)
            data = json.loads(json.dumps(report))["binaries"]["base"]
            self.assertEqual(data["median_instructions"], 20)
            self.assertEqual([s["instructions"] for s in data["samples"]], [30, 10, 20])
            self.assertEqual(data["arguments"], ["--version"])
            self.assertEqual(len(data["sha256"]), 64)

    def test_a_command_cannot_change_after_warmup(self):
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / "binary"
            binary.write_bytes(b"binary")
            with patch.object(STARTUP, "sample", side_effect=[
                    ({"instructions": 1}, (0, b"a", b"")), ({"instructions": 1}, (0, b"b", b""))]):
                with self.assertRaisesRegex(RuntimeError, "output changed"):
                    STARTUP.measure(Path("counter"), {"base": binary}, [], 3, 1173)


if __name__ == "__main__":
    unittest.main()
