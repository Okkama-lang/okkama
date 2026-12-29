"""Independent output/protocol checks; no Okkama or Docker needed."""
import importlib.util
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location('template2_bench', Path(__file__).with_name('run.py'))
bench = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bench)


class HarnessTests(unittest.TestCase):
    def test_exact_output_oracle_and_odd_iteration(self):
        self.assertEqual(bench.EXPECTED, ('<h1>Ada&lt;&amp;</h1>\n<p>Hello &amp; bye</p>\n', '<h1>Bob</h1>\n<p>Welcome</p>\n'))
        sample = bench.parse(f'micro-v2 3 0 100 {len(bench.EXPECTED[0]) * 2 + len(bench.EXPECTED[1])} 0', 3, 0)
        self.assertEqual(sample['elapsed_ns'], 100)

    def test_bad_results_are_rejected(self):
        for output in ('', 'micro-v2 1 0 1 0 0', 'micro-v2 1 0 0 42 0', 'micro-v2 2 0 1 42 0'):
            with self.subTest(output=output), self.assertRaises(ValueError):
                bench.parse(output, 1, 0)

    def test_prepare_real_catalog_and_no_overwrite(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / 'catalog'
            bench.prepare(root, 4)
            self.assertEqual(len(list((root / 'views').glob('*.tok'))), 4)
            self.assertIn('render(=> "page0000"', (root / 'keyed.ok').read_text())
            self.assertFalse((root / 'target').exists())
            with self.assertRaises(FileExistsError):
                bench.prepare(root, 4)

    def test_noise_is_not_success(self):
        self.assertEqual(bench.summarize([{'ns_per_render': n, 'elapsed_ns': 20000000} for n in (100, 140, 100)])['status'], 'INCONCLUSIVE')


if __name__ == '__main__':
    unittest.main()
