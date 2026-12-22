import io
import itertools
import json
from pathlib import Path
import struct
import tempfile
import unittest

import capture
import compare
import fixtures
import legacy
import transactions


class Acceptance(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)

    def test_stereo_bits_and_corrupt_receipts(self):
        def pcm(data):
            return struct.pack('<4f', *data)
        a = pcm((0, .25, .5, .75))
        b = pcm((0, .25, .5, .625))
        hashes = list(map(fixtures.sha, (a, b)))
        row = compare.stream(io.BytesIO(a), io.BytesIO(b), 2, hashes)
        self.assertEqual(row['first_bit_difference'], [1, 'R'])
        self.assertEqual(row['rms'], .0625)
        for wrong in (b[:-1], b+b, a, pcm((0, 0, float('nan'), 0))):
            with self.assertRaises(ValueError):
                compare.stream(io.BytesIO(a), io.BytesIO(wrong), 2, hashes)

    def test_irregular_deadlines(self):
        timing = dict(callback_ns=[999999, 500001], allocations=0, deallocations=0,
                      cpu_ns=100, wall_ns=200, peak_rss_bytes=400)
        case = fixtures.item('short', 72, blocks=(48,))
        data = compare.stats(timing, case)
        self.assertEqual((data['deadline_misses'], data['first_miss']), (1, 48))
        timing['callback_ns'].pop()
        with self.assertRaises(ValueError):
            compare.stats(timing, case)

    def test_independent_transactions(self):
        spec = transactions.specification()
        receipt = dict(plan_sha256=fixtures.sha(fixtures.canonical(spec)),
                       observations={v['id']: v['expected'] for v in spec['vectors']})
        self.assertEqual(transactions.check(receipt), [])
        receipt['observations']['late-node-refusal']['partial_commits'] = 1
        self.assertEqual(transactions.check(receipt), ['late-node-refusal'])
        del receipt['observations']['wrong-epoch']
        with self.assertRaises(ValueError):
            transactions.check(receipt)

    def test_tail_matrix(self):
        path = self.root/'matrix.csv'
        rows = ['hz,voices,hold_one,block,frames,pcm_blake3']
        for hz, voices, block in itertools.product((44100,48000,88200,96000), (1,4,8,16,32),
                                                   (32,64,127,256,511,1024,2048)):
            rows.append(f'{hz},{voices},false,{block},16384,' + '1'*64)
        path.write_text('\n'.join(rows))
        self.assertEqual(len(legacy.tail(path)), 140)
        rows[-1] = rows[-1][:-1] + '0'
        path.write_text('\n'.join(rows))
        with self.assertRaisesRegex(ValueError, 'partition'):
            legacy.tail(path)

    def test_float_wave_keeps_signed_zero(self):
        pcm = struct.pack('<ff', -0., .125)
        fmt = struct.pack('<HHIIHH', 3, 2, 48000, 384000, 8, 32)
        data = b'WAVEfmt ' + struct.pack('<I', 16) + fmt + b'data' + struct.pack('<I', 8) + pcm
        wav = self.root/'x.wav'
        wav.write_bytes(b'RIFF' + struct.pack('<I', len(data)) + data)
        self.assertEqual(capture.unpack(wav, self.root/'x', 1, 48000), fixtures.sha(pcm))
        with self.assertRaises(ValueError):
            capture.unpack(wav, self.root/'y', 1, 44100)

    def test_live_end_to_end(self):
        group = 'live'
        spec = fixtures.plan(group)
        receipt = dict(backend='synthetic', binary_sha256='0'*64, revision='1'*40,
                       plan_sha256=fixtures.sha(fixtures.canonical(spec)), cases={})
        for case in spec['cases']:
            name = case['id']
            timings, frames = [], 0
            for n in itertools.cycle(case['blocks']):
                timings.append(500)
                frames += n
                if frames >= case['frames']:
                    break
            row = receipt['cases'][name] = dict(outputs={}, timing=dict(callback_ns=timings,
                allocations=0, deallocations=0, cpu_ns=1000, wall_ns=2000, peak_rss_bytes=8000))
            for output in case['outputs']:
                null = case.get('expected_silence') or output in case.get('silent_outputs', [])
                data = struct.pack('<ff', 0. if null else .25, 0.)*case['frames']
                (self.root/f'{name}.{output}.f32le').write_bytes(data)
                row['outputs'][output] = fixtures.sha(data)
        (self.root/'receipt.json').write_text(json.dumps(receipt))
        result = compare.compare(group, self.root, self.root)
        self.assertTrue(result['exact'])
        self.assertFalse(result['rt_violations'])


if __name__ == '__main__':
    unittest.main()
