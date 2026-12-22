import json
from pathlib import Path
import tempfile
import unittest

import compare
from fixtures import canonical, plan, sha
import live


class Controls(unittest.TestCase):
    cases = {case['id']: case for case in plan('live')['cases']}

    def test_process_boundary_and_pdc_witness(self):
        case = self.cases['pdc-continuity']
        with tempfile.TemporaryDirectory() as folder:
            out = Path(folder)
            exe = out/'fixture'
            exe.write_text('''#!/usr/bin/env python3
import sys, json
case = json.loads(sys.argv[1])
sys.stdout.buffer.write(bytes(case['frames']*8))
state = [dict(frame=1023, raw_post_fader='fast', lr=[.25,-.25]),
         dict(frame=1024, installed_recompile=True, retired_original=True),
         dict(frame=1280, raw_post_fader='slow', lr=[-.25,.25])]
sys.stdout.buffer.write(json.dumps(dict(case=case, latency=257, gaps=[], state=state,
    calls=[[1000,0,0]]*64, spans=[[128*i,128] for i in range(64)])).encode())
''')
            exe.chmod(0o700)
            row = live.record(case, exe, out)
            evidence = (out/'pdc-continuity.evidence.json').read_bytes()
            self.assertEqual(sha(evidence), row['evidence_sha256'])
            state = json.loads(evidence)['state']
            for field, value in [('frame', 1279), ('lr', [0.,0.])]:
                with self.assertRaisesRegex(ValueError, 'PDC'):
                    live.witnesses(case, state[:-1]+[{**state[-1], field:value}], 257)
            with self.assertRaisesRegex(ValueError, 'unproven'):
                live.witnesses(case, state[::2], 257)

    def test_pinned_plan_and_partition(self):
        self.assertEqual(live.PIN, sha(canonical(plan('live'))))
        for case in self.cases.values():
            spans = live.partitions(case)
            self.assertEqual(sum(spans[-1]), case['frames'])
            self.assertEqual(sum(n for _,n in spans), case['frames'])

    def test_delayed_clock(self):
        case = self.cases['tempo-history']
        state = [dict(end=s+n, gates=[]) for s,n in live.partitions(case)]
        state[0]['gates'] = [[1,'on',0,62,.875]]
        edges = [[i+257,i,120 if i < 23999 else 90,g] for i,g in zip(range(23998,24003),[1,1,.99,.98,.97])]
        state.append(dict(clock_edges=edges))
        live.witnesses(case, state, 257)
        edges[0][2] = 90
        with self.assertRaisesRegex(ValueError, 'clock'):
            live.witnesses(case, state, 257)

    def test_exact_deadline_and_p95(self):
        data = compare.stats(dict(callback_ns=[1000]*19+[1_000_000], cpu_ns=10, wall_ns=100,
             peak_rss_bytes=1024, allocations=0, deallocations=0), dict(frames=960, rate=48000, blocks=[48]))
        self.assertEqual([data['p95_ns'], data['p99_ns'], data['first_miss']], [1000,1_000_000,912])


if __name__ == '__main__':
    unittest.main()
