import json
from pathlib import Path
import struct
import tempfile
import unittest

import fixtures as f
import forge_cost as cost
import forge_isolation as isolation
import forge_suite as suite
import live


class Musical(unittest.TestCase):
    def test_factory(self):
        cases = suite.plan()['cases']
        self.assertEqual(len({c['id'] for c in cases}), 389)
        self.assertEqual(len({c['preset'] for c in cases[:384]}), 128)
        for case in cases[:384]:
            self.assertEqual([e for e in case['events'] if e[1] != 'swap'], cases[0]['events'])
        self.assertEqual(f.sha(f.canonical(f.plan('live'))), live.PIN)

    def test_program(self):
        case = suite.plan()['cases'][385]
        state = [dict(node_latency=0, patch_blake3='b' * 64, params=[0] * 14)]
        for at, n in live.partitions(case):
            state.append(
                dict(end=at + n, transfer=False, keys=[65535] * 32, lanes=[-1] * 32, program=None, gates=[])
            )
        state[1]['gates'] = [[0, 'on', 0, 48, 0.75]]
        state[17].update(
            program=case['events'][1][2],
            controls=[0.25, 0.75] + [0] * 11 + [96 / 127],
            gates=[[4096, 'on', 0, 60, 0.875]],
            lanes=[12] + [-1] * 31,
        )
        state[33]['gates'] = [[8192, 'off', 0]]
        suite.verify_state(case, state, 0)
        state[17]['lanes'][1] = 11
        with self.assertRaisesRegex(ValueError, 'ordering'):
            suite.verify_state(case, state, 0)

    def test_transfer(self):
        case = suite.plan()['cases'][2]
        state = [dict(node_latency=0, patch_blake3='b' * 64, params=[0] * 14)]
        gates = [
            [1, 'on', 0, 48, 0.8125],
            [511, 'on', 1, 48, 0.53125],
            [2048, 'on', 2, 55, 0.6875],
            [8192, 'off', 0],
            [8192, 'off', 1],
            [12288, 'off', 2],
        ]
        for at, n in live.partitions(case):
            end = at + n
            row = dict(
                end=end,
                transfer=at in (4096, 16384),
                keys=[65535] * 32,
                lanes=[-1] * 32,
                gates=[g for g in gates if at <= g[0] < end],
                automation_edges=[],
                bend=0.625 if 1535 < end <= 6143 else 0.5,
                pressure=96 / 127 if end > 1536 else 0,
                controls=[0] * 7 + [81 / 127 if end > 3071 else 0],
            )
            if 4096 < end <= 8192:
                row.update(lanes=[17, 18, 17], sustained=[True, True, False])
            state.append(row)
        state[16]['automation_edges'] = [[4094, 0, 0], [4094, 1, 0], [4095, 0, 0.375], [4095, 1, 0.625]]
        state[17]['automation_edges'] = [[4096, 0, 0.75]]
        suite.verify_state(case, state, 0)
        state[16]['automation_edges'][0][2] = 0.01
        with self.assertRaisesRegex(ValueError, 'anticipation'):
            suite.verify_state(case, state, 0)
        state[17]['sustained'][0] = False
        with self.assertRaisesRegex(ValueError, 'ID reuse'):
            suite.verify_state(case, state, 0)

    def test_cost_controls(self):
        cases = list(cost.matrix())
        self.assertEqual(len(cases), 36)
        self.assertEqual(
            f.sha(f.canonical(cases)), 'b20dd484e49e5aad30f7d78aed26bb322ba8b69def114e9385cb3370eb579b36'
        )
        self.assertEqual(cost.summarize([2000000] * 99 + [3000000])['misses'], 1)
        self.assertEqual(cost.summarize(list(range(1, 101)))['p99_ns'], 99)

    def test_expression(self):
        spec = isolation.plan()
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            receipt = dict(
                plan_sha256=f.sha(f.canonical(spec)),
                revision='c' * 40,
                binary_sha256='a' * 64,
                status='unsupported',
                reason='global-only',
                cases={},
            )
            file = folder / 'receipt.json'
            file.write_text(json.dumps(receipt))
            self.assertFalse(isolation.verify(folder)['passed'])
            receipt.update(status='captured')
            for name, events in spec['cases'].items():
                hashes = {}
                for tap in isolation.TAPS:
                    edge = (
                        1024 if name != 'neutral' and (tap == 'master' or name.endswith('-' + tap)) else 8192
                    )
                    data = struct.pack('<ff', 0.5, 0.25) * edge + struct.pack('<ff', 0.25, 0.5) * (
                        8192 - edge
                    )
                    (folder / f'{name}.{tap}.f32le').write_bytes(data)
                    hashes[tap] = f.sha(data)
                receipt['cases'][name] = dict(outputs=hashes, observed=events)
            file.write_text(json.dumps(receipt))
            self.assertTrue(isolation.verify(folder)['passed'])
            wrong = (folder / 'pitch14-a.a.f32le').read_bytes()
            (folder / 'pitch14-a.b.f32le').write_bytes(wrong)
            receipt['cases']['pitch14-a']['outputs']['b'] = f.sha(wrong)
            file.write_text(json.dumps(receipt))
            with self.assertRaisesRegex(ValueError, 'broadcast'):
                isolation.verify(folder)


if __name__ == '__main__':
    unittest.main()
