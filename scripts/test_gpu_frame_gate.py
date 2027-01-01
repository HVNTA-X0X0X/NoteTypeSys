import csv
import tempfile
import unittest
from pathlib import Path
from gpu_frame_gate import evaluate


class FrameGate(unittest.TestCase):
    def run_capture(self, gpu, displayed, *, process="notesys.exe", extra_chain=False, hz=120):
        with tempfile.TemporaryDirectory() as directory:
            file = Path(directory) / "frames.csv"
            with file.open("w", newline="") as f:
                w = csv.writer(f)
                w.writerow(["Application", "ProcessID", "SwapChainAddress", "MsGPUTime", "DisplayedTime"])
                for i, (g, d) in enumerate(zip(gpu, displayed)):
                    w.writerow([process, 42, 2 if extra_chain and i == 0 else 1, g, d])
            return evaluate(file, hz, minimum_frames=100)

    def test_pass_both_rates(self):
        self.assertTrue(self.run_capture([4]*100, [8.34]*100)["passed"])
        self.assertTrue(self.run_capture([10]*100, [16.67]*100, hz=60)["passed"])

    def test_tail_stutter_and_drops_fail(self):
        self.assertFalse(self.run_capture([4]*98+[20]*2, [8.34]*100)["passed"])
        self.assertFalse(self.run_capture([4]*100, [8.34]*98+[16.67]*2)["passed"])
        self.assertFalse(self.run_capture([4]*100, [8.34]*98+["NA"]*2)["passed"])

    def test_truncated_capture_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            file = Path(directory) / "frames.csv"
            file.write_text("Application,ProcessID,SwapChainAddress,MsGPUTime,DisplayedTime\n", encoding="utf-8")
            self.assertFalse(evaluate(file, 60)["passed"])
            file.write_text("ProcessID,Application,SwapChainAddress,MsGPUTime,DisplayedTime\n42\n", encoding="utf-8")
            with self.assertRaises(ValueError):
                evaluate(file, 60)

    def test_missing_or_misleading_data_fail(self):
        for gpu, display in [([0]*100, [8.34]*100), (["NA"]*100, [8.34]*100),
                             ([4]*10, [8.34]*10), ([4]*100, [16.67]*100)]:
            self.assertFalse(self.run_capture(gpu, display)["passed"])
        self.assertFalse(self.run_capture([4]*100, [8.34]*100, extra_chain=True)["passed"])
        with self.assertRaises(ValueError):
            self.run_capture([4]*100, [8.34]*100, process="other.exe")
        with self.assertRaises(ValueError):
            self.run_capture(["NaN"]*100, [8.34]*100)


if __name__ == "__main__":
    unittest.main()
