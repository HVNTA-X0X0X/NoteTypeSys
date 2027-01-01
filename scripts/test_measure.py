import sys
import tempfile
import unittest
from pathlib import Path
from measure import compare, metrics_from, run_once, summarize


class MeasureTests(unittest.TestCase):
    def test_cpu_rss_and_status(self):
        with tempfile.TemporaryDirectory() as d:
            log = Path(d) / "out.log"
            run = run_once([sys.executable, "-c", "print('synthetic')"], log, 10)
            self.assertEqual(run["exit_code"], 0)
            self.assertFalse(run["timed_out"])
            self.assertIn("synthetic", log.read_text())
            self.assertGreaterEqual(run["process_cpu_seconds"], 0)
            self.assertGreater(run["peak_rss_bytes"], 0)
            self.assertGreater(summarize([run], 10)["operations_per_second"], 0)

    def test_nonzero_and_timeout(self):
        with tempfile.TemporaryDirectory() as d:
            log = Path(d) / "out.log"
            self.assertEqual(run_once([sys.executable, "-c", "raise SystemExit(3)"], log, 10)["exit_code"], 3)
            run = run_once([sys.executable, "-c", "import time; time.sleep(30)"], log, 0.1)
            self.assertTrue(run["timed_out"])
            self.assertNotEqual(run["exit_code"], 0)

    def test_machine_readable_metrics(self):
        with tempfile.TemporaryDirectory() as d:
            log = Path(d) / "out.log"
            log.write_text("NTS_METRIC\tlatency\tus\t5.5\n")
            self.assertEqual(metrics_from(log)["latency"]["value"], 5.5)
            log.write_text("NTS_METRIC\tlatency\tus\tNaN\n")
            with self.assertRaises(ValueError):
                metrics_from(log)

    def test_regression_and_comparability(self):
        common = dict(schema=1, workload="test-v1", host={"machine": "test"}, operations=5,
                      command_args=[], passed=True)
        summary = dict(median_wall_seconds=1, median_cpu_seconds=2, median_peak_rss_bytes=3)
        baseline = dict(common, summary=summary)
        self.assertEqual(compare(baseline, baseline, 0.1), [])
        newer = dict(common, summary=dict(summary, median_wall_seconds=1.2))
        self.assertEqual(len(compare(newer, baseline, 0.1)), 1)
        with self.assertRaises(ValueError):
            compare(dict(newer, workload="test-v2"), baseline, 0.1)
        original = dict(baseline, summary=dict(summary, metrics={"a": {"unit": "us", "median": 10}}))
        regressed = dict(baseline, summary=dict(summary, metrics={"a": {"unit": "us", "median": 12}}))
        self.assertEqual(len(compare(regressed, original, 0.1)), 1)


if __name__ == "__main__":
    unittest.main()
