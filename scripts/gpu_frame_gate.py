#!/usr/bin/env python3
"""Validate a single active NoteTypeSys PresentMon capture; never invent GPU samples."""
import argparse
import csv
import hashlib
import json
import math
import statistics
from pathlib import Path


def percentile(samples, p):
    ordered = sorted(samples)
    return ordered[math.ceil(len(ordered) * p) - 1]


def describe(values, budget):
    return dict(samples=len(values), p50_ms=statistics.median(values),
                p95_ms=percentile(values, .95), p99_ms=percentile(values, .99),
                max_ms=max(values), over_budget_percent=100 * sum(v > budget for v in values) / len(values))


def evaluate(path, hz, minimum_frames=None):
    budget = 1000 / hz
    minimum_frames = minimum_frames if minimum_frames is not None else hz * 20
    # Allow up to 0.20 ms of display timestamp quantization; GPU execution uses the exact budget.
    display_budget = budget + .20
    failures = []
    with path.open(encoding="utf-8-sig", newline="") as source:
        rows = csv.DictReader(source)
        fields = set(rows.fieldnames or [])
        required = {"Application", "ProcessID", "SwapChainAddress", "DisplayedTime"}
        gpu_field = next((f for f in ("MsGPUTime", "GPUTime") if f in fields), None)
        if not required <= fields or gpu_field is None:
            raise ValueError("Missing process/swapchain, display, or GPU timing columns")
        gpu, displayed, processes, chains = [], [], set(), set()
        missing_gpu = dropped = frames = 0
        for row in rows:
            if (row["Application"] or "").lower() != "notesys.exe":
                raise ValueError("Capture contains a process other than notesys.exe")
            if not row["ProcessID"] or not row["SwapChainAddress"]:
                raise ValueError("Missing process or swapchain identity")
            processes.add(row["ProcessID"])
            chains.add(row["SwapChainAddress"])
            frames += 1
            raw_gpu = row[gpu_field]
            raw_display = row["DisplayedTime"]
            if raw_gpu is None or raw_gpu.strip().upper() in ("", "NA", "N/A"):
                missing_gpu += 1
            else:
                val = float(raw_gpu)
                if not math.isfinite(val) or val < 0:
                    raise ValueError("Invalid GPU duration")
                gpu.append(val)
            if raw_display is None or raw_display.strip().upper() in ("", "NA", "N/A"):
                dropped += 1
            else:
                val = float(raw_display)
                if not math.isfinite(val) or val <= 0:
                    raise ValueError("Invalid displayed duration")
                displayed.append(val)
    if len(processes) != 1 or len(chains) != 1:
        failures.append("Expected exactly one process and one active main-window swapchain")
    if frames < minimum_frames:
        failures.append(f"Insufficient active frames: {frames} < {minimum_frames}")
    if missing_gpu or not gpu or not any(gpu):
        failures.append("GPU samples missing or all zero (unsupported/untracked GPU)")
    if not displayed:
        failures.append("No displayed frames")
    if frames and dropped / frames > .01:
        failures.append("More than 1% of frames were not displayed")
    g = describe(gpu, budget) if gpu else None
    d = describe(displayed, display_budget) if displayed else None
    if g and g["p99_ms"] > budget:
        failures.append("GPU p99 exceeds exact refresh budget")
    if d and d["p99_ms"] > display_budget:
        failures.append("Displayed duration p99 exceeds refresh budget plus 0.20 ms timestamp tolerance")
    # A capture of fewer frames at a lower refresh rate cannot pass at 120 Hz.
    if d and d["p50_ms"] < budget * .8:
        failures.append("Displayed cadence does not match requested fixed refresh rate")
    return dict(passed=not failures, failures=failures, requested_hz=hz, exact_budget_ms=budget,
                displayed_tolerance_ms=.20, rows=frames, missing_gpu=missing_gpu,
                dropped=dropped, gpu=g, displayed=d, process_ids=sorted(processes),
                swapchains=sorted(chains))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("capture", type=Path)
    p.add_argument("--hz", type=int, choices=(60, 120), required=True)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--workload", required=True)
    args = p.parse_args()
    if args.output.exists():
        p.error("Choose a new report path")
    try:
        result = evaluate(args.capture, args.hz)
    except (ValueError, TypeError, OSError, csv.Error) as exc:
        result = dict(passed=False, failures=[str(exc)])
    if args.capture.is_file():
        with args.capture.open("rb") as f:
            result["capture_sha256"] = hashlib.file_digest(f, "sha256").hexdigest()
    result["workload"] = args.workload
    args.output.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result, indent=2))
    return 0 if result["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
