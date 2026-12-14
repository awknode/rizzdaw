"""Q2 serial/resident matrix. Run with python3 benches/perf/matrix.py -h."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import platform
import re
import statistics
import struct
import subprocess


CASES = ("sparse", "dense", "near-dense", "nested", "wide1", "wide8",
         "wide32", "wide64", "deep", "routing", "edits", "retire-full", "offsets")
BLOCK, RATE, WARMUP, CALLS = 256, 48000, 32, 1024
MIN_PAIRS = 6
FULL_ORACLES = {"sparse", "nested", "dense", "near-dense", "offsets"}
FRAMES = BLOCK * CALLS
SETTINGS = dict(seed=188, rate=RATE, block=BLOCK, channels=2, warmup=WARMUP, workers=0)


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def check_fault(case, plan, starved, late):
    # None = absent capability. Fault-only vectors do not qualify normal runs.
    require(case in CASES or case in ("slow-reader", "late-worker"), "unknown fault")
    expected = {"retire-full": (1, None, None), "slow-reader": (0, BLOCK, None),
                "late-worker": (0, None, 1)}.get(case, (0, None, None))
    actual = (plan, starved, late)
    require(all(x is None or type(x) is int for x in actual) and actual == expected,
            f"{case}: expected fault counters {expected}, got {actual}")


def check_delayed_completion(case, counters, live, offline_error, offline_frames):
    """Three mono blocks, one missing contribution in block 2, recovery in 3.

    This contract vector is separate from actual serial measurements. Future
    adapters must inject a terminal offline failure, not just a short delay.
    """
    require(case in ("slow-reader", "late-worker"), "expected a delayed completion")
    check_fault(case, *counters)
    # Independent 1/8 bed. Target contributes 1/8, 2/8, 3/8. Do not fill
    # block 2 from old audio or accept the late block 2 as block 3.
    expected = [0.25]*BLOCK + [0.125]*BLOCK + [0.5]*BLOCK
    require(list(live) == expected, "stale, missing or double-processed contribution")
    require(offline_error is True and offline_frames == 0, "published incomplete export")


def check_audio(case, pcm):
    """Independent sample-domain oracle for schedules without nonlinear DSP."""
    require(len(pcm) == FRAMES * 8, "unexpected stereo Float32 length")

    def source(i):
        return ((i * 73 + 188) % 1009 - 504) / 1024

    peak = 0
    for i, (left, right) in enumerate(struct.iter_unpack("<ff", pcm), WARMUP * BLOCK):
        if not (abs(left) < 1 and abs(right) < 1):
            raise ValueError(f"nonfinite or clipped frame {i}")
        peak = max(peak, abs(left), abs(right))
        if case in ("sparse", "nested"):
            clip, pos = divmod(i, 500)
            dry = source(i) if case == "nested" else 0
            expected = source(clip * 17 + pos) if pos < 200 else dry
        elif case in ("dense", "near-dense"):
            expected = source(i + 255 * 17)
        elif case == "offsets":
            expected = source(i % 175 + 11) + source(i % 175 + 4999825)
        elif case == "routing":
            if i > 36000:
                continue  # subsequent effect feedback checked by exact scan identity
            expected = {24000: 0.5, 36000: 0.125}.get(i, 0.)
        else:
            continue
        if abs(left - expected) > 1e-6 or abs(right) > 1e-6:
            raise ValueError(f"{case} frame {i}: {(left, right)} expected {(expected, 0)}")
    require(peak > 0, "silent run")
    return hashlib.sha256(pcm).hexdigest()


def summarize(row, calls):
    ns = row["ns"]
    require(len(ns) == calls and all(type(x) is int and x > 0 for x in ns), "timings")
    require(type(row["elapsed_ns"]) is int and row["elapsed_ns"] >= sum(ns), "elapsed")
    require(type(row["xruns"]) is int and 0 <= row["xruns"] <= calls, "xruns")
    require(row["rss_kib"] is None or (type(row["rss_kib"]) is int and row["rss_kib"] > 0), "RSS")
    ordered = sorted(ns)
    result = {k: v for k, v in row.items() if k != "ns"}
    for p in (50, 95, 99):
        result[f"p{p}_ns"] = ordered[math.ceil(calls*p/100)-1]
    frames = calls * BLOCK
    result.update(max_ns=max(ns), misses=sum(x*RATE > BLOCK*10**9 for x in ns),
                  frames=frames, mean_pct=100*sum(ns)*RATE/(10**9*frames))
    return result


def expected_reads(case, calls):
    # Each mono clip hit reads one channel per non-empty segment. Counting is
    # independent of the renderer, including half-open ends and loop splits.
    starts = range(WARMUP*BLOCK, (WARMUP+calls)*BLOCK, BLOCK)
    if case in ("dense", "near-dense"):
        return 256*calls
    if case in ("sparse", "nested"):
        return sum(t % 500 < 200 or t % 500 + BLOCK > 500 for t in starts) + (case == "nested")*calls
    if case == "offsets":
        return 2 * sum(1 + (t % 175 + BLOCK - 1)//175 for t in starts)
    if case == "routing":
        return 5 * sum(t < 25000 and t+BLOCK > 24000 for t in starts)
    return calls * (int(case[4:]) if case.startswith("wide") else 1)


def compare(case, rows):
    require(case in CASES and len(rows) >= 10 and len(rows) % 2 == 0, "incomplete pairs")
    lookup = {"sparse": "Indexed", "nested": "Indexed", "near-dense": "Indexed",
              "dense": "Dense"}.get(case, "Small")
    for key in ("fixture", "pcm"):
        require(re.fullmatch("[0-9a-f]{64}", rows[0][key]), f"bad digest {key}")
    calls = len(rows[0]["ns"])
    require(calls in (256, CALLS), "unsupported duration")
    hits = expected_reads(case, calls)
    runs, changes, misses, xruns = [], [], [], []
    for i, row in enumerate(rows):
        mode = ("scan", "index", "index", "scan")[i % 4]
        for key, value in dict(SETTINGS, case=case, pair=i//2, mode=mode,
                               hits=hits,
                               installs={"edits": calls//8, "retire-full": 1}.get(case, 0),
                               lookup=lookup if mode == "index" else "Scan",
                               retire_peak={"edits": 3, "retire-full": 2}.get(case, 0)).items():
            require(type(row[key]) is type(value) and row[key] == value, f"{case} run {i}: {key}")
        for key in ("fixture", "pcm"):
            require(row[key] == rows[0][key], f"{case} run {i}: mismatch {key}")
        check_fault(case, row["plan_misses"], row["starvation"], row["worker_misses"])
        runs.append(summarize(row, calls))
        if i % 2:
            a, b = runs[-2:]
            if a["mode"] != "scan":
                a, b = b, a
            changes.append(100 * (a["p99_ns"] - b["p99_ns"]) / a["p99_ns"])
            misses.append(b["misses"] - a["misses"])
            xruns.append(b["xruns"] - a["xruns"])
    # Pre-declared worker trial bounds. No worker or device eligibility here.
    bound = 15 if case in ("wide32", "wide64") else -5
    positive_misses = sum(max(0, n) for n in misses)
    positive_xruns = sum(max(0, n) for n in xruns)
    dropouts = positive_misses > 0 or positive_xruns > 0
    balanced = len(changes) % 2 == 0  # strict AB/BA order checked above
    blockers = []
    if not balanced or len(changes) < MIN_PAIRS:
        blockers.append("need at least six balanced pairs")
    if calls < CALLS:
        blockers.append("short trial")
    if case not in FULL_ORACLES:
        blockers.append("missing independent oracle")
    if dropouts:
        blockers.append("additional misses or xruns")
    if min(changes) < bound:
        blockers.append("p99 bound")
    return dict(runs=runs, paired_pct=changes, median_pct=statistics.median(changes),
                worst_pair=changes.index(min(changes)), worst_regression_pct=max(0, -min(changes)),
                miss_deltas=misses, xrun_deltas=xruns, positive_misses=positive_misses,
                positive_xruns=positive_xruns, balanced=balanced, blockers=blockers,
                noisy=min(changes) < bound <= max(changes), new_dropouts=dropouts,
                below_bound=min(changes) < bound, bound_pct=bound)


def collect(probe, revision, power, pairs):
    require(pairs >= MIN_PAIRS and pairs % 2 == 0, "need even pair count >= 6")
    require(re.fullmatch("[a-f0-9]{40}", revision), "give the full probe build SHA")
    cpu = platform.processor() or platform.machine()
    if Path("/proc/cpuinfo").exists():
        cpu = next((s.partition(":")[2].strip() for s in Path("/proc/cpuinfo").read_text().splitlines()
                    if s.startswith("model name")), cpu)
    binary = hashlib.sha256(probe.read_bytes()).hexdigest()
    raw = dict(revision=revision, probe=binary, power=power, os=platform.platform(), cpu=cpu,
               pairs=pairs, profile="release", driver="unpaced", cases={})
    for case in CASES:
        rows = []
        for pair in range(pairs):
            for mode in ("scan", "index")[::1 if pair % 2 == 0 else -1]:
                data = subprocess.check_output([probe.resolve(), "matrix", case, mode], timeout=60)
                header, pcm = data.split(b"\n", 1)
                row = json.loads(header)
                require((row["case"], row["mode"]) == (case, mode), "wrong run")
                rows.append(dict(row, pair=pair, pcm=check_audio(case, pcm)))
        raw["cases"][case] = rows
        print(case, "captured", flush=True)
    require(hashlib.sha256(probe.read_bytes()).hexdigest() == binary, "probe changed")
    return raw


def analyze(raw):
    cases = raw["cases"]
    require(set(cases) == set(CASES), "incomplete matrix")
    require(all(len(rows) == 2*raw["pairs"] for rows in cases.values()), "missing pair")
    results = {case: compare(case, cases[case]) for case in CASES}
    for case in ("edits", "retire-full"):
        require(cases[case][0]["pcm"] == cases["wide1"][0]["pcm"], "state continuity")
    return dict(results=results, decision="opt-in only", promotion_allowed=False,
                pending=["independent nonlinear and feedback-tail oracle", "workers", "streaming", "device"])


def archive(path, raw):
    data = json.dumps(raw, allow_nan=False).encode()
    with path.open("xb") as out:
        out.write(data)
    with Path(str(path) + ".sha256").open("x") as out:
        print(hashlib.sha256(data).hexdigest(), file=out)


def read_trial(path):
    data = path.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    require(digest == Path(str(path) + ".sha256").read_text().strip(), "raw checksum mismatch")
    return json.loads(data), digest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("raw", type=Path, help="new raw JSON path or existing file for reanalysis")
    parser.add_argument("report", type=Path, help="new summary JSON path")
    parser.add_argument("--probe", type=Path, help="release rizz-perf executable; omit for reanalysis")
    parser.add_argument("--revision", default="")
    parser.add_argument("--power", default="unknown")
    parser.add_argument("--pairs", type=int, default=MIN_PAIRS)
    args = parser.parse_args()
    if args.probe:
        require(not args.raw.exists() and not Path(str(args.raw) + ".sha256").exists(), "archive exists")
        archive(args.raw, collect(args.probe, args.revision, args.power, args.pairs))
    raw, digest = read_trial(args.raw)
    report = dict(analyze(raw), raw_sha256=digest)
    with args.report.open("x") as out:
        json.dump(report, out, allow_nan=False, indent=2)
    for name, metrics in report["results"].items():
        print(f"{name}: paired p99 improvement {metrics['median_pct']:.2f}% "
              f"worst regression={metrics['worst_regression_pct']:.2f}% (pair {metrics['worst_pair']}) "
              f"extra misses={metrics['positive_misses']} extra xruns={metrics['positive_xruns']} "
              f"blockers={metrics['blockers']}")
    print(report["decision"])
