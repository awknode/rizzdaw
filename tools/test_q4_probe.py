"""Negative controls for the portable math experiment; no Cargo builds or captures."""
import struct
import unittest

import q4_probe as probe


class ProbeChecks(unittest.TestCase):
    def test_signed_zero_alone_breaks_stereo_identity(self):
        a = struct.pack('<ffff', 0.25, -0.5, 0.5, 0.)
        b = struct.pack('<ffff', 0.25, -0.5, 0.5, -0.)
        delta = probe.difference(a, b)
        self.assertEqual(delta['different_samples'], 1)
        self.assertEqual(delta['max_abs'], 0.)
        self.assertEqual(delta['first'], {'frame': 1, 'channel': 1, 'bits': [0, 0x80000000]})
        with self.assertRaisesRegex(ValueError, 'geometry'):
            probe.difference(a, b[:8])

    def test_graph_rejects_invisible_feature_unification(self):
        graph = ''.join(f'{name} v0.9.0 (path)\n' for name in
                        ('rizzdaw-cli', 'rizz-dsp', 'rizz-engine', 'rizz-media', 'rizz-core'))
        soft = graph + 'libm v0.2.16 arch,default,force-soft-floats\n'
        probe.validate_features('soft', soft)
        for mode, actual in [('arch', soft), ('native', soft), ('soft', graph), ('native', '')]:
            with self.subTest(mode=mode), self.assertRaises(ValueError):
                probe.validate_features(mode, actual)

    def test_performance_evidence_rejects_short_wrong_clock_or_changed_payload(self):
        def batch(audio):
            return ''.join(f'run={n} elapsed_s=1.6 realtime_x=10.000 blake3={audio * 64}\n'
                           for n in range(1, 4))

        normal = batch('a')
        for bad in [normal.splitlines()[0], normal.replace('1.6', '1.7'), batch('b')]:
            def measure(label, mode):
                return bad if label == 'perf-1-soft' else normal
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                probe.summarize_runs(measure)


if __name__ == '__main__':
    unittest.main()
