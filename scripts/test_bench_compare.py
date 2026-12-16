import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from bench_compare import read_sample, run_order, summarize


REPORT = """Bench 80x24 | mode=Unicode | flush=false
globe-mixed-4000   wall  1844.0 us (  542 fps) | draw  1271.3 us | flush 0.0 us | cpu 1839.5 us | 142 B
  frame tails (us): p50 3013.1 | p95 5164.3 | p99 6491.0 | max 7215.4 | over 33.3 ms budget (30 fps): 0/150
"""


class BenchCompareTests(unittest.TestCase):
    def test_exact_case_and_tails(self):
        row = read_sample(REPORT, "globe-mixed-4000")
        self.assertEqual(row["wall"], 1844.0)
        self.assertEqual(row["p95"], 5164.3)
        self.assertEqual(row["bytes"], 142)
        with self.assertRaises(ValueError):
            read_sample(REPORT, "globe")
        with self.assertRaises(ValueError):
            read_sample(REPORT * 2, "globe-mixed-4000")

    def test_abba_and_median(self):
        row = read_sample(REPORT, "globe-mixed-4000")
        self.assertEqual(run_order(1), ("base", "new", "new", "base"))
        self.assertEqual(summarize([row, {**row, "wall": 2000.0}])["wall"], 1922.0)
        with self.assertRaises(ValueError):
            summarize([])


if __name__ == "__main__":
    unittest.main()
