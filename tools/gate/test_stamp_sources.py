#!/usr/bin/env python3
"""Seal invalidation for both Cargo output layouts (#1172)."""
import os
from pathlib import Path
import tempfile
import unittest

from stamp_sources import newest_output


class OutputLayoutTests(unittest.TestCase):
    def test_existing_artifact_changes_are_seen(self):
        for relative in (
            'debug/deps/libexample.rlib',
            'debug/.fingerprint/example-hash/lib-example.json',
            'debug/build/example/hash/fingerprint/lib-example.json',
            'debug/build/example/hash/out/libexample.rlib',
            'debug/build/example/hash/out/nested/generated.rs',
            'wasm32-unknown-unknown/debug/build/example/hash/fingerprint/lib-example.json',
            'wasm32-unknown-unknown/debug/build/example/hash/out/libexample.rlib',
        ):
            with self.subTest(relative=relative), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                output = root / relative
                output.parent.mkdir(parents=True)
                output.write_text('built')
                # No sleeps: deterministic timestamps, with only the selected output marker newer than the seal.
                for path in sorted(root.rglob('*'), reverse=True):
                    os.utime(path, (10, 10))
                os.utime(root, (10, 10))
                # For the old layout the deps/fingerprint directory is Cargo's update marker.
                marker = output if '/build/' in relative else root.joinpath(*Path(relative).parts[:2])
                os.utime(marker, (30, 30))
                self.assertGreater(newest_output([str(root)], set()), 20)

    def test_manifest_is_excluded_and_symlinks_are_not_followed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / '.gate-sources.json').write_text('{}')
            (root / 'link').symlink_to(root, target_is_directory=True)
            os.utime(root / 'link', (10, 10), follow_symlinks=False)
            self.assertEqual(newest_output([str(root)], {'.gate-sources.json'}), 10)

    def test_missing_output_is_empty(self):
        self.assertEqual(newest_output(['/nonexistent/okkama-1172'], set()), 0)


if __name__ == '__main__':
    unittest.main()
