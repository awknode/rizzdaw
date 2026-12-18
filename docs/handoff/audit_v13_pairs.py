"""Audit release clock pairs; never pool independent workloads or substitute CPU for elapsed."""
import argparse
import hashlib
import json
from pathlib import Path

DEADLINE = 10_000_000  # 480 frames at 48 kHz, in ns
TRIALS, BLOCKS = 20, 600


def summarize(rows):
    if len(rows) != TRIALS * BLOCKS:
        raise ValueError(f"expected {TRIALS * BLOCKS} pairs, received {len(rows)}")
    late = []
    peak_run = run = 0
    for index, (offset, elapsed, cpu) in enumerate(rows):
        if offset != index % BLOCKS or min(elapsed, cpu) <= 0:
            raise ValueError(f"invalid offset or clock at pair {index}")
        if offset == 0 or elapsed < DEADLINE:
            run = 0
        if elapsed >= DEADLINE:
            late.append((elapsed, cpu))
            run += 1
            peak_run = max(peak_run, run)
    return {
        "pairs": len(rows),
        "elapsed_misses": len(late),
        "longest_elapsed_run": peak_run,
        "also_cpu_misses": sum(cpu >= DEADLINE for _, cpu in late),
        "late_with_cpu_below_7ms": sum(cpu < 7_000_000 for _, cpu in late),
        "late_with_clock_gap_ge_period": sum(w - t >= DEADLINE for w, t in late),
        "elapsed_excess_ns": sum(w - DEADLINE for w, _ in late),
        "max_elapsed_ns": max(w for _, w, _ in rows),
    }


def audit(data, expected):
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError("measurement SHA-256 mismatch")
    cases = {name: [] for name in ("J1", "heavy", "dry")}
    for line in data.splitlines():
        if line.startswith(b"clock "):
            _, case, offset, elapsed, cpu = line.split()
            name = case.decode("ascii")
            if name not in cases:
                raise ValueError(f"unexpected workload {name!r}")
            cases[name].append((int(offset), int(elapsed), int(cpu)))
    return {key: summarize(rows) for key, rows in cases.items()}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("--expected-sha256", required=True)
    args = parser.parse_args()
    print(json.dumps(audit(args.log.read_bytes(), args.expected_sha256), indent=2))
