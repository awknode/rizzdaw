"""Run the prebuilt lab example in a fresh POSIX process per frozen case."""
import argparse
import json
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import time

from compare import require, stats
from fixtures import canonical, plan, sha

PIN = '730acf691d81077c3d01da3667cd0af97bb825c83011a9894abd423895a88d97'


def partitions(case):
    start = 0
    spans = []
    while start < case['frames']:
        blocks = case['blocks']
        n = min(blocks[len(spans) % len(blocks)], case['frames'] - start)
        spans.append([start, n])
        start += n
    return spans


def witnesses(case, state, latency):
    """Independent assertions on reference-only state, not candidate internals."""
    name = case['id']
    require(type(latency) is int and latency >= 0 and isinstance(state, list) and state, 'missing state')
    if name == 'pdc-continuity':
        edges = [(r['frame'], r['raw_post_fader'], r['lr']) for r in state if 'raw_post_fader' in r]
        require(latency == 257 and [(t, k) for t, k, _ in edges] == [(1023, 'fast'), (1280, 'slow')],
                'missing or displaced PDC witness')
        require(edges[0][2][0] > 0 > edges[0][2][1] and edges[1][2] == [-x for x in edges[0][2]],
                'wrong PDC polarity')
        require(any(r.get('frame') == 1024 and r.get('installed_recompile') is True
                    and r.get('retired_original') is True for r in state), 'unproven swap')
    elif name == 'monitor-exclusion':
        require(latency == 257 and state[-1]['monitor_frames'] == state[-1]['offline_frames'] == case['frames'],
                'incomplete monitor control')
    elif name == 'nested-key':
        meter = state[-1]['max_compensated_key_meter']
        require(meter == 0 if case.get('silent_key') else meter > 0, 'compensated key meter')
        require(latency == 257 + state[0]['master_insert_frames'], 'nested latency')
        require([s[0] for s in state[1]['stems']] == case['outputs'][1:], 'wrong tap')
        params = {p['key']: p['value'] for p in state[1]['outer']['parameters']}
        require(params.get('key') == 1 and params.get('threshold_db') == -18, 'internal detector')
    else:
        rows = [row for row in state if 'end' in row]
        require([r['end'] for r in rows] == [s+n for s, n in partitions(case)], 'state coverage')
        require(latency == case.get('latency', 0), 'Forge latency')
        gates = [g for r in rows for g in r['gates']]
        require([[g[0], *g[3:]] for g in gates if g[1] == 'on'] ==
                [[e[0], e[3], e[5]] for e in case['events'] if e[1] == 'on'], 'note onset/velocity')
        if name == 'forge-expression':
            require([g[0] for g in gates if g[1] == 'panic'] == [32768], 'panic timing')
            require([g[0] for g in gates if g[1] == 'off'] == [8192, 8192, 12000], 'sustain ordering')
            first = next(r for r in rows if r['end'] > 128)
            require({101, 102} <= set(first['lanes']) and first['sustain'], 'identity lost')
            require(first['bend'] == .625 and math.isclose(first['pressure'], 96/127), 'expression')
        elif name == 'swap-active':
            require([s for (s, _), r in zip(partitions(case), rows) if r['transfer']] == [4096, 8192],
                    'transfer timing')
        elif name == 'tempo-history':
            edges = state[-1]['clock_edges']
            require([e[:3] for e in edges] == [[i+257, i, 120 if i < 23999 else 90]
                                               for i in range(23998, 24003)], 'stale clock')
            require(edges[1][3] == 1 > edges[2][3] > edges[3][3], 'delayed fader')


def record(case, binary, output, validate=witnesses):
    with tempfile.TemporaryFile(dir=output) as stream:
        started = time.monotonic_ns()
        with subprocess.Popen([binary, canonical(case).decode()], stdout=stream) as child:
            _, status, usage = os.wait4(child.pid, 0)
            child.returncode = os.waitstatus_to_exitcode(status)
            require(child.returncode == 0, f"{case['id']}: driver exited {child.returncode}")
        wall = time.monotonic_ns() - started
        stream.seek(0)
        outputs = {}
        for tap in case['outputs']:
            pcm = stream.read(case['frames']*8)
            require(len(pcm) == case['frames']*8 and all(math.isfinite(f) for f, in struct.iter_unpack('<f', pcm)),
                    'missing or nonfinite PCM')
            (output/f"{case['id']}.{tap}.f32le").write_bytes(pcm)
            outputs[tap] = sha(pcm)
        meta = json.load(stream)
    require(canonical(meta.pop('case')) == canonical(case), 'input mismatch')
    require(meta['spans'] == partitions(case), 'partition drift')
    calls = meta.pop('calls')
    require(len(calls) == len(meta['spans']) and all(len(row) == 3 and all(type(x) is int and x >= 0 for x in row)
                                                    for row in calls), 'missing callback counts')
    timing = dict(wall_ns=wall, cpu_ns=round((usage.ru_utime + usage.ru_stime)*1e9),
                  peak_rss_bytes=usage.ru_maxrss * (1 if sys.platform == 'darwin' else 1024),
                  callback_ns=[t for t, _, _ in calls], allocations=sum(a for _, a, _ in calls),
                  deallocations=sum(d for _, _, d in calls))
    meta['heap_events'] = [[at, a, d] for (at, _), (_, a, d) in zip(meta['spans'], calls) if a or d]
    stats(timing, case)
    (output/f"{case['id']}.evidence.json").write_bytes(canonical(meta))
    validate(case, meta['state'], meta['latency'])
    return dict(outputs=outputs, timing=timing, latency=meta['latency'], gaps=meta['gaps'],
                evidence_sha256=sha(canonical(meta)))


def run(binary, revision, output):
    spec = plan('live')
    require(sha(canonical(spec)) == PIN and re.fullmatch('[a-f0-9]{40}', revision), 'plan/revision')
    binary = binary.resolve(strict=True)
    digest = sha(binary.read_bytes())
    output.mkdir(mode=0o700)
    rows = {}
    for case in spec['cases']:
        row = record(case, binary, output)
        rows[case['id']] = row
        print(case['id'], stats(row['timing'], case), row['gaps'], flush=True)
    require(sha(binary.read_bytes()) == digest, 'binary changed')
    receipt = dict(backend='reference', revision=revision, binary_sha256=digest, plan_sha256=PIN, cases=rows)
    (output/'receipt.json').write_bytes(canonical(receipt))


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('binary', type=Path)
    cli.add_argument('revision')
    cli.add_argument('out', type=Path)
    args = cli.parse_args()
    run(args.binary, args.revision, args.out)
