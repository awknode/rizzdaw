"""Compare two runs: BASELINE_DIR_OR_MANIFEST BASELINE_CSV INDEXED_DIR INDEXED_CSV.

Use the same Rust example at both revisions. Report median elapsed time per
stereo frame over chunk sizes and unnormalized signal statistics per render.
"""
import csv
import hashlib
import itertools
import json
import math
from pathlib import Path
import statistics
import sys

import numpy as np


CASES = list(itertools.product(
    (44100, 48000, 88200, 96000), (1, 4, 8, 16, 32), (1, 5),
    ("legacy", "quarter", "dense"),
))
CHUNKS = (32, 64, 127, 256, 511, 1024, 2048)


def timings(path):
    rows = {}
    with open(path, newline="", encoding="utf-8") as stream:
        for row in csv.DictReader(stream):
            key = (int(row["rate"]), int(row["voices"]), int(row["lanes"]),
                   row["mode"], int(row["chunk"]))
            value = float(row["ns_per_frame"])
            if key in rows or not math.isfinite(value) or value <= 0:
                raise ValueError(f"invalid timing for {key} in {path}")
            rows[key] = value
    if rows.keys() != {(*case, chunk) for case in CASES for chunk in CHUNKS}:
        raise ValueError(f"incomplete or unexpected timings: {path}")
    return rows


def analyze(baseline, before_csv, after_dir, after_csv):
    before, after = map(timings, (before_csv, after_csv))
    baseline = Path(baseline)
    check_manifest = baseline.is_file()
    rows, hashes, comparisons = [], [], []
    levels = {}
    for case in CASES:
        rate, voices, lanes, mode = case
        name = f"{rate}-{voices}-{lanes}-{mode}.f32"
        raw = (Path(after_dir) / name).read_bytes()
        if len(raw) != (rate // 8) * 8 or (
            not check_manifest and raw != (baseline / name).read_bytes()
        ):
            raise ValueError(f"PCM mismatch or incorrect length: {name}")
        hashes.append(f"{hashlib.sha256(raw).hexdigest()}  {name}\n")
        x = np.frombuffer(raw, dtype="<f4").reshape(-1, 2).astype(np.float64)
        if not np.isfinite(x).all() or not np.any(x):
            raise ValueError(f"invalid PCM: {name}")
        ac = x - x.mean(axis=0)
        rms = np.sqrt(np.mean(x * x))
        ac_rms = np.sqrt(np.mean(ac * ac))
        if ac_rms == 0:
            raise ValueError(f"constant PCM: {name}")
        levels[mode] = (rms, ac_rms, ac / ac_rms)
        if mode == "dense":
            for reference in ("legacy", "quarter"):
                raw_level, level, matched = levels[reference]
                comparisons.append(dict(
                    rate=rate, voices=voices, lanes=lanes, reference=reference,
                    dense_raw_db=20 * math.log10(rms / raw_level),
                    dense_ac_db=20 * math.log10(ac_rms / level),
                    matched_difference_rms=np.sqrt(np.mean((ac / ac_rms - matched) ** 2)),
                ))
            levels.clear()
        old, new = [[run[(*case, c)] for c in CHUNKS] for run in (before, after)]
        ns = statistics.median(new)
        rows.append(dict(
            rate=rate, voices=voices, lanes=lanes, mode=mode,
            before_ns=statistics.median(old), after_ns=ns,
            median_ratio=statistics.median(b / a for a, b in zip(old, new)),
            fraction_of_frame_time=ns * rate / 1e9,
            peak=np.abs(x).max(), rms=rms,
            channel_mean=x.mean(axis=0).tolist(),
            peak_step=np.abs(np.diff(x, axis=0)).max(),
        ))
    manifest = "".join(sorted(hashes, key=lambda line: line.split()[1])).encode()
    if check_manifest and baseline.read_bytes() != manifest:
        raise ValueError("PCM manifest mismatch")
    return dict(manifest_sha256=hashlib.sha256(manifest).hexdigest(), cases=rows,
                comparisons=comparisons)


def rotation(directory):
    """Summarize six orders of three executables, e.g. search-0.csv to split-5.csv."""
    names = ("search", "inline", "split")
    runs = {name: [timings(Path(directory) / f"{name}-{i}.csv") for i in range(6)]
            for name in names}
    cases = []
    for case in CASES:
        ns = {name: [statistics.median(run[(*case, c)] for run in runs[name])
                     for c in CHUNKS] for name in names}
        rate, voices, lanes, mode = case
        cases.append(dict(rate=rate, voices=voices, lanes=lanes, mode=mode,
                          median_ns={k: statistics.median(v) for k, v in ns.items()},
                          ratio_to_search={name: [v / b for v, b in zip(ns[name], ns['search'])]
                                           for name in names[1:]}))
    return cases


if __name__ == "__main__":
    if sys.argv[1:2] == ["--rotation"]:
        report = rotation(*sys.argv[2:])
    else:
        report = analyze(*sys.argv[1:])
    print(json.dumps(report, indent=2, allow_nan=False))
