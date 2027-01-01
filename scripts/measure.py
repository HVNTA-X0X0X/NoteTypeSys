#!/usr/bin/env python3
"""Repeat a direct executable with CPU, peak RSS and benchmark metrics. No dependencies."""
import argparse
import ctypes
import hashlib
import json
import math
import os
import platform
import statistics
import subprocess
import sys
import time
from pathlib import Path


def windows_metrics(proc):
    from ctypes import wintypes as w

    class Counters(ctypes.Structure):
        _fields_ = [("cb", w.DWORD), ("faults", w.DWORD)] + [
            (name, ctypes.c_size_t) for name in (
                "peak_working", "working", "peak_paged", "paged",
                "peak_nonpaged", "nonpaged", "pagefile", "peak_pagefile"
            )
        ]
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    p = ctypes.WinDLL("psapi", use_last_error=True)
    k.GetProcessTimes.argtypes = [w.HANDLE] + [ctypes.POINTER(w.FILETIME)] * 4
    k.GetProcessTimes.restype = w.BOOL
    p.GetProcessMemoryInfo.argtypes = [w.HANDLE, ctypes.POINTER(Counters), w.DWORD]
    p.GetProcessMemoryInfo.restype = w.BOOL
    handle = w.HANDLE(int(proc._handle))
    created, exited, kernel, user = (w.FILETIME() for _ in range(4))
    cpu = None
    if k.GetProcessTimes(handle, ctypes.byref(created), ctypes.byref(exited),
                         ctypes.byref(kernel), ctypes.byref(user)):
        cpu = sum((v.dwHighDateTime << 32) | v.dwLowDateTime for v in (kernel, user)) / 1e7
    counters = Counters()
    counters.cb = ctypes.sizeof(counters)
    peak = counters.peak_working if p.GetProcessMemoryInfo(
        handle, ctypes.byref(counters), counters.cb) else None
    return cpu, peak


def run_once(command, log, timeout):
    expired = False
    with log.open("wb") as output:
        start = time.perf_counter()
        proc = subprocess.Popen(command, stdout=output, stderr=subprocess.STDOUT)
        deadline = start + timeout
        if os.name == "posix":
            while True:
                pid, status, use = os.wait4(proc.pid, os.WNOHANG)
                if pid:
                    break
                if time.perf_counter() >= deadline:
                    expired = True
                    try:
                        os.kill(proc.pid, 9)
                    except ProcessLookupError:
                        pass
                    _, status, use = os.wait4(proc.pid, 0)
                    break
                time.sleep(min(0.002, max(0, deadline - time.perf_counter())))
            proc.returncode = os.waitstatus_to_exitcode(status)
            cpu = use.ru_utime + use.ru_stime
            peak = use.ru_maxrss * (1 if sys.platform == "darwin" else 1024)
        elif os.name == "nt":
            peak = None
            while proc.poll() is None:
                _, sample = windows_metrics(proc)
                if sample:
                    peak = max(peak or 0, sample)
                if time.perf_counter() >= deadline:
                    expired = True
                    proc.kill()
                    proc.wait()
                    break
                time.sleep(0.002)
            cpu, final_peak = windows_metrics(proc)
            if final_peak:
                peak = max(peak or 0, final_peak)
        else:
            raise RuntimeError("Unsupported OS for process metrics")
        wall = time.perf_counter() - start
    return dict(exit_code=proc.returncode, timed_out=expired, wall_seconds=wall,
                process_cpu_seconds=cpu, peak_rss_bytes=peak, log=str(log))


def metrics_from(log):
    """NTS_METRIC<TAB>name<TAB>unit<TAB>value (lower is better)."""
    metrics = {}
    with log.open(encoding="utf-8", errors="replace") as stream:
        for line in stream:
            if not line.startswith("NTS_METRIC\t"):
                continue
            _, name, unit, amount = line.strip().split("\t")
            value = float(amount)
            if not name or not unit or name in metrics or not math.isfinite(value) or value < 0:
                raise ValueError(f"Invalid metric {line.strip()}")
            metrics[name] = dict(unit=unit, value=value)
    return metrics


def summarize(runs, operations):
    def median(key):
        v = [r[key] for r in runs]
        return statistics.median(v) if all(x is not None for x in v) else None
    wall = median("wall_seconds")
    metrics = {}
    names = set(runs[0].get("metrics", {}))
    for run in runs:
        if set(run.get("metrics", {})) != names:
            raise ValueError("Metric sets differ across runs")
    for name in sorted(names):
        values = [r["metrics"][name] for r in runs]
        if len({v["unit"] for v in values}) != 1:
            raise ValueError(f"Metric units differ: {name}")
        metrics[name] = dict(unit=values[0]["unit"], median=statistics.median(v["value"] for v in values))
    return dict(median_wall_seconds=wall, median_cpu_seconds=median("process_cpu_seconds"),
                median_peak_rss_bytes=median("peak_rss_bytes"),
                max_peak_rss_bytes=max((r["peak_rss_bytes"] for r in runs
                                        if r["peak_rss_bytes"] is not None), default=None),
                operations_per_second=operations / wall if operations else None, metrics=metrics)


def compare(report, baseline, max_regression):
    for key in ("schema", "workload", "host", "operations", "command_args"):
        if baseline.get(key) != report[key]:
            raise ValueError(f"Baseline is not comparable: {key}")
    if not baseline.get("passed"):
        raise ValueError("Baseline did not pass")
    failures = []
    for key in ("median_wall_seconds", "median_cpu_seconds", "median_peak_rss_bytes"):
        old, new = baseline["summary"].get(key), report["summary"][key]
        if old is None or new is None:
            failures.append(f"{key}: measurement unavailable")
        elif new > old * (1 + max_regression):
            failures.append(f"{key}: {new:.6g} > baseline {old:.6g} + {max_regression:.1%}")
    old_metrics, new_metrics = baseline["summary"].get("metrics", {}), report["summary"].get("metrics", {})
    if old_metrics.keys() != new_metrics.keys():
        failures.append("Benchmark metric names differ from baseline")
    for name in old_metrics.keys() & new_metrics.keys():
        old, new = old_metrics[name], new_metrics[name]
        if old["unit"] != new["unit"]:
            failures.append(f"{name}: unit changed")
        elif new["median"] > old["median"] * (1 + max_regression):
            failures.append(f"{name}: {new['median']:.6g} > baseline {old['median']:.6g} + {max_regression:.1%}")
    return failures


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--workload", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--timeout", type=float, default=600)
    parser.add_argument("--operations", type=int)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--max-regression", type=float, default=0.10)
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    command = args.command[1:] if args.command[:1] == ["--"] else args.command
    if not command or args.repeat < 3 or not math.isfinite(args.timeout) or args.timeout <= 0 or not math.isfinite(args.max_regression) or args.max_regression < 0:
        parser.error("Provide a command, >=3 repeats, positive timeout and nonnegative regression tolerance")
    if args.operations is not None and args.operations <= 0:
        parser.error("operations must be positive")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    if args.output.exists() or any(args.output.parent.glob(args.output.stem + ".run-*.log")):
        parser.error("Output or raw run logs already exist; choose a new output filename")
    runs = []
    for i in range(args.repeat):
        log = args.output.with_name(f"{args.output.stem}.run-{i+1}.log")
        result = run_once(command, log, args.timeout)
        try:
            result["metrics"] = metrics_from(log)
        except ValueError as error:
            result["metric_error"] = str(error)
        runs.append(result)
        print(f"{i+1}: { {k:v for k,v in result.items() if k != 'metrics'} }", flush=True)
        if result["exit_code"] or result["timed_out"] or "metric_error" in result:
            break
    host = dict(system=platform.system(), release=platform.release(), machine=platform.machine(),
                processor=platform.processor(), logical_cpus=os.cpu_count())
    failures = ["Workload failed, timed out or produced invalid metrics"] if len(runs) != args.repeat or any(
        r["exit_code"] or r["timed_out"] or "metric_error" in r for r in runs) else []
    try:
        summary = summarize(runs, args.operations)
    except ValueError as error:
        summary = {}
        failures.append(str(error))
    executable = Path(command[0])
    sha = None
    if executable.is_file():
        with executable.open("rb") as source:
            sha = hashlib.file_digest(source, "sha256").hexdigest()
    report = dict(schema=1, workload=args.workload, host=host, operations=args.operations,
                  executable_sha256=sha, command_args=command[1:], runs=runs, summary=summary)
    if any(r["process_cpu_seconds"] is None or r["peak_rss_bytes"] is None for r in runs):
        failures.append("Process CPU or peak RSS unavailable")
    if args.baseline and not failures:
        try:
            failures.extend(compare(report, json.loads(args.baseline.read_text()), args.max_regression))
        except (ValueError, KeyError) as error:
            failures.append(str(error))
    report.update(passed=not failures, failures=failures)
    tmp = args.output.with_suffix(args.output.suffix + ".tmp")
    tmp.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    os.replace(tmp, args.output)
    print(json.dumps(report["summary"], indent=2))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
