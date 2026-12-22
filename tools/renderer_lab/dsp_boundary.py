#!/usr/bin/env python3
"""Read-only RizzDSP source inventory (Python 3.11+, no Cargo or network)."""

import argparse
import json
from pathlib import Path
import re
import tomllib


CRATES = Path(__file__).resolve().parents[2] / "crates"
CORE = CRATES / "rizz-core/src"
DSP = CRATES / "rizz-dsp/src"
ENGINE = CRATES / "rizz-engine/src"
MARKERS = re.compile(r"\b(rizz_core|rizz_dsp|ParamBlock|Processor|BuiltinKind|"
                     r"ConstantTempoMap|TrackId|AtomicU64|rustfft|serde|serde_json)\b")


def read(path):
    return path.read_text(encoding="utf-8")


def scan(paths, show_files):
    # Count each marker at most once per file. Keep the first hit for review.
    hits = {}
    lines = 0
    files = sorted(paths)
    if not files:
        raise ValueError("empty source group")
    for path in files:
        seen = set()
        for number, line in enumerate(read(path).splitlines(), 1):
            lines += 1
            for marker in MARKERS.findall(line.partition("//")[0]):
                if marker not in seen:
                    seen.add(marker)
                    site = f"{path.relative_to(CRATES).as_posix()}:{number}"
                    hits.setdefault(marker, []).append(site)
    return {
        "files": len(files), "lines": lines,
        "files_with": {key: len(sites) for key, sites in hits.items()},
        **({"first_hits": hits} if show_files else {}),
    }


def capture(pattern, text):
    match = re.search(pattern, text, re.DOTALL)
    if not match:
        raise ValueError(f"source shape changed; review pattern: {pattern}")
    return match[1]


def registry():
    doc = read(CORE / "document.rs")
    wire = dict(re.findall(r'Self::(\w+) => "(builtin\.\w+)"', doc))
    dispatch = capture(r"pub fn builtin_params\(.*?\{(.*?)\n\}", read(DSP / "lib.rs"))
    # Single-kind descriptor arms only; ignore the grouped empty fallback.
    arms = re.findall(r'(?m)^ +(?:#\[cfg\(feature = "(\S+)"\)\]\s+)?'
                      r'BuiltinKind::(\w+) => [\w:]+\(\),', dispatch)
    if not wire or len(arms) != len(wire) or {k for _, k in arms} != wire.keys():
        raise ValueError("wire and descriptor registries disagree or syntax changed")
    groups = {}
    for feature, kind in arms:
        groups.setdefault(feature or "ungated", []).append(wire[kind])
    for name, source, function in [("clocked", "clocked.rs", "requires_time"),
                                   ("keyed", "key.rs", "supports_key")]:
        body = capture(rf"pub fn {function}\(.*?\{{(.*?)\n *\}}", read(DSP / source))
        groups[name] = [wire[k] for k in re.findall(r"BuiltinKind::(\w+)", body)]
    return groups


def forge():
    params = read(DSP / "forge/params.rs")
    node = read(ENGINE / "forge_node.rs")
    keys = capture(r"impl Registry for Controls .*?let keys = \[(.*?)\];", node)
    live = re.findall(r'"(forge\.[\w.]+)"', keys)
    if len(live) != int(capture(r"DESTINATIONS: usize = (\d+);", params)):
        raise ValueError("review Forge destination prefix")
    return {
        "scalar_slots": int(capture(r"DESCRIPTORS: \[Descriptor; (\d+)\]", params)),
        "node_destinations": live,
        "session_slots": int(capture(r"PARAM_COUNT: usize = (\d+);", read(ENGINE / "forge_live.rs"))),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--files", action="store_true", help="show first marker sites under crates/")
    args = parser.parse_args()
    deps = {}
    for root in (CORE, DSP, ENGINE):
        manifest = tomllib.loads(read(root.parent / "Cargo.toml"))
        deps[root.parent.name] = sorted(manifest["dependencies"])
    sources = {
        "core": CORE.rglob("*.rs"),
        "dsp_other": (p for p in DSP.rglob("*.rs") if DSP / "forge" not in p.parents),
        "dsp_forge": (DSP / "forge").rglob("*.rs"),
        "engine_forge": (p for p in ENGINE.rglob("*.rs")
                         if p.relative_to(ENGINE).parts[0].startswith("forge_")),
    }
    print(json.dumps({
        "dependencies": deps, "builtins": registry(), "forge": forge(),
        "src_including_tests": {k: scan(paths, args.files) for k, paths in sources.items()},
    }, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
