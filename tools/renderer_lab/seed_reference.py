"""Validate a generated fixture, run the adjacent native reference and signpost its PCM."""
import json
import os
import subprocess
import sys
from pathlib import Path

import seeded_graph as g
from seed_suite import bounded, digest, require, spans


def run(mode, plan_name, session_name, output):
    if mode != 'static':
        print('unsupported: native reference implements static only', file=sys.stderr)
        return 77
    folder = Path(output).resolve()
    require(folder == Path.cwd() and Path(plan_name) == folder / 'plan.json'
            and Path(session_name) == folder / 'session.rizz.json', 'expected isolated capture')
    raw = bounded(Path(plan_name), 32768)
    plan = g.replay(json.loads(raw))
    require(raw == g.canonical(plan), 'edited plan')
    require(bounded(Path(session_name), 32768) == g.canonical(plan['document']), 'edited session')
    require(bounded(folder / 'pulses.wav', 262144) == g.pulses(), 'edited audio')
    exe = Path(__file__).resolve().with_name('seed_reference.exe' if os.name == 'nt' else 'seed_reference')
    binary_sha = digest(exe)
    subprocess.run([exe, mode], check=True)
    require(binary_sha == digest(exe), 'native producer changed')
    observed = json.loads(bounded(folder / 'native.json', 65536))
    for key in ('remaining_frames', 'latency_frames'):
        require(observed[key] == plan[key], f'{key}: {observed[key]} != {plan[key]}')
    require(observed['spans'] == spans(plan), 'callback coverage')
    outputs = {p.stem: digest(p) for p in folder.glob('*.f32le')}
    receipt = dict(schema='rizz-seed-capture/v1', mode=mode, plan_sha256=g.sha(raw),
                   frames=plan['frames'], rate=plan['rate'], spans=observed['spans'],
                   outputs=outputs, gaps=[], warnings=[])
    (folder / 'plan.sha256').write_text(g.sha(raw), encoding='ascii')
    (folder / 'native.sha256').write_text(binary_sha, encoding='ascii')
    (folder / 'receipt.json').write_bytes(g.canonical(receipt))
    return 0


if __name__ == '__main__':
    sys.exit(run(*sys.argv[1:]))
