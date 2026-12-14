"""Compare two explicitly selected Windows desktop builds. See docs/rune/windows-bench.md."""

import argparse
from datetime import datetime, timezone
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import sys
import time


APPS = ("egui", "rune")
MIB = 1024 * 1024


def schedule(pairs, first):
    order = APPS if first == APPS[0] else APPS[::-1]
    for pair in range(1, pairs + 1):
        for app in order:
            yield pair, app
        order = order[::-1]


def cpu_pct(start, end, logical_cpus):
    ticks = end["cpu_100ns"] - start["cpu_100ns"]
    elapsed = end["elapsed_s"] - start["elapsed_s"]
    if ticks < 0 or elapsed <= 0 or logical_cpus < 1:
        raise ValueError("invalid process CPU or time counters")
    return 100 * ticks / (10_000_000 * elapsed * logical_cpus)


def metrics(run, logical_cpus):
    samples = run["samples"]
    sizes = [s["working_set_bytes"] / MIB for s in samples]
    return {
        "visible_ms": run["visible_ms"],
        "idle_cpu_pct": cpu_pct(samples[0], samples[-1], logical_cpus),
        "working_set_mib": statistics.mean(sizes),
        "growth_mib": sizes[-1] - sizes[0],
    }


def summarize(runs, logical_cpus):
    """Include only complete, successful pairs. No cross-pair substitution."""
    pairs = {}
    for run in runs:
        pair = pairs.setdefault(run["pair"], {})
        if run["app"] in pair:
            raise ValueError("duplicate run in pair")
        pair[run["app"]] = run
    complete = [pair for pair in pairs.values()
                if all(app in pair and "error" not in pair[app] for app in APPS)]
    summary = {"complete_pairs": len(complete), "excluded_pairs": len(pairs) - len(complete)}
    if complete:
        values = {app: [metrics(pair[app], logical_cpus) for pair in complete] for app in APPS}
        for key in values["egui"][0]:
            a, b = ([row[key] for row in values[app]] for app in APPS)
            summary[key] = {
                "egui_median": statistics.median(a),
                "rune_median": statistics.median(b),
                "paired_delta_median": statistics.median(y - x for x, y in zip(a, b)),
            }
    return summary


def measure(native, command, run, options, logical_cpus):
    start = time.perf_counter()
    child = subprocess.Popen(command, executable=command[0], shell=False)
    run["pid"] = child.pid
    while True:
        if child.poll() is not None:
            raise RuntimeError(f"exited before window: {child.returncode}")
        hwnd = native.find_window(child.pid)
        elapsed = time.perf_counter() - start
        if elapsed > options.timeout:
            raise TimeoutError("no visible window before deadline")
        if hwnd is not None:
            run["visible_ms"] = elapsed * 1000
            break
        time.sleep(0.01)

    time.sleep(options.settle)
    samples = run["samples"]
    for index in range(options.seconds + 1):
        if index:
            time.sleep(1)
        if child.poll() is not None or not native.visible(hwnd, child.pid):
            raise RuntimeError("child exited or original window no longer visible")
        ticks, size = native.counters(child)
        sample = {"elapsed_s": time.perf_counter() - start, "cpu_100ns": ticks,
                  "working_set_bytes": size}
        if samples:
            sample["cpu_pct"] = cpu_pct(samples[-1], sample, logical_cpus)
        samples.append(sample)

    native.request_close(child, hwnd)
    if child.wait(timeout=10) != 0:
        raise RuntimeError(f"abnormal exit: {child.returncode}")


def executable(text):
    path = Path(text)
    if not path.is_absolute() or path.suffix.lower() != ".exe" or not path.is_file():
        raise argparse.ArgumentTypeError("expected absolute path to an existing .exe")
    resolved = path.resolve(strict=True)
    if resolved.suffix.lower() != ".exe":
        raise argparse.ArgumentTypeError("target must also be an .exe")
    return str(resolved)


def benchmark(options, commands, native, output, logical_cpus):
    def record(kind, fields):
        print(json.dumps({"kind": kind, **fields}), file=output, flush=True)

    record("config", {
        "utc": datetime.now(timezone.utc).isoformat(), "cwd": os.getcwd(),
        "commands": commands, "logical_cpus": logical_cpus, "note": options.note,
        "pairs": options.pairs, "first": options.first, "settle_s": options.settle,
        "seconds": options.seconds, "timeout_s": options.timeout,
    })
    runs = []
    for pair, app in schedule(options.pairs, options.first):
        print(f"Pair {pair}/{options.pairs}: {app}", flush=True)
        run = {"pair": pair, "app": app, "samples": []}
        try:
            measure(native, commands[app], run, options, logical_cpus)
            run["metrics"] = metrics(run, logical_cpus)
        except (Exception, KeyboardInterrupt) as exc:
            run["error"] = f"{type(exc).__name__}: {exc}"
        record("run", run)
        runs.append(run)
        if "error" in run:
            print(f"Stopped: {run['error']}. Check for a remaining window and close it manually.",
                  file=sys.stderr)
            break
    result = summarize(runs, logical_cpus)
    record("summary", result)
    print(json.dumps(result, indent=2))
    return 0 if result["complete_pairs"] == options.pairs else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for app in APPS:
        parser.add_argument(f"--{app}", required=True, type=executable, metavar="ABSOLUTE.EXE")
        parser.add_argument(f"--{app}-arg", action="append", default=[], metavar="ARG",
                            help=f"repeat for each argument, e.g. --{app}-arg=--flag")
    parser.add_argument("--out", type=Path, required=True, help="new JSON Lines file")
    parser.add_argument("--note", default="", help="build IDs, host and workload details")
    parser.add_argument("--first", choices=APPS, default="egui")
    parser.add_argument("--pairs", type=int, default=6)
    parser.add_argument("--seconds", type=int, default=10, help="one-second idle intervals")
    parser.add_argument("--settle", type=float, default=5, help="seconds after window appears")
    parser.add_argument("--timeout", type=float, default=30, help="window deadline in seconds")
    options = parser.parse_args()
    if os.name != "nt" or sys.implementation.name != "cpython" or sys.maxsize < 2**32:
        parser.error("measurement requires 64-bit CPython on Windows")
    if options.pairs < 1 or options.seconds < 1:
        parser.error("--pairs and --seconds must be positive")
    if not (0 <= options.settle < math.inf and 0 < options.timeout < math.inf):
        parser.error("invalid settle time or timeout")
    logical_cpus = os.cpu_count()
    if not logical_cpus:
        parser.error("cannot determine logical CPU count")
    commands = {"egui": [options.egui, *options.egui_arg], "rune": [options.rune, *options.rune_arg]}
    try:
        if os.path.samefile(options.egui, options.rune):
            parser.error("select two distinct builds")
        import bench_win32

        with options.out.open("x", encoding="utf-8") as output:
            return benchmark(options, commands, bench_win32, output, logical_cpus)
    except OSError as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    sys.exit(main())
