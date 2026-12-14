"""Independent RIFF vectors; no CLI or engine required."""
from pathlib import Path
import json
import runpy
import struct
import tempfile
import unittest


def chunk(name, body):
    return name + struct.pack('<I', len(body)) + body + bytes(len(body) % 2)


VECTOR = (0., 0., .5, -.25, 0., 0., 0., 0.)


def wav(samples=VECTOR, *, note=b'abc', rate=48000, extra=b'', tail=b''):
    fmt = struct.pack('<HHIIHH', 3, 2, rate, rate * 8, 8, 32)
    data = struct.pack(f'<{len(samples)}f', *samples) + tail
    return chunk(b'RIFF', b'WAVE' + chunk(b'fmt ', fmt) + chunk(b'JUNK', note)
                 + chunk(b'data', data) + extra)


class Oracle(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tool = runpy.run_path(str(Path(__file__).with_name('render-parity.py')))
        cls.parse = staticmethod(tool['parse'])
        cls.compare = staticmethod(tool['compare'])
        cls.check_signal = staticmethod(tool['check_signal'])
        cls.reference = staticmethod(tool['reference'])

    def check(self, data, mode='block'):
        return self.compare(self.parse(wav(), 4), self.parse(data, 4), mode)

    def test_identical(self):
        self.assertIsNone(self.check(wav(), 'repeat')['failure'])
        self.assertIsNone(self.check(wav())['first'])

    def test_frame_late_same_length(self):
        diff = self.check(wav((0., 0.) + VECTOR[:-2]))
        self.assertEqual(diff['failure'], 'alignment')
        self.assertEqual(diff['first'], [1, 0])
        self.assertEqual(diff['count'], 4)
        self.assertEqual(diff['max_abs'], .5)
        self.assertAlmostEqual(diff['rms_null'], (.625 / 8) ** .5)

    def test_gain(self):
        diff = self.check(wav(tuple(x * .5 for x in VECTOR)))
        self.assertEqual(diff['failure'], 'sample delta')
        self.assertEqual(diff['count'], 2)
        self.assertEqual(diff['max_abs'], .25)

    def test_quiet_channel_slips(self):
        def impulses(right):
            samples = [0., -0.] * 8
            samples[2] = .5
            samples[2 * right + 1] = 5e-7
            return self.parse(wav(samples), 8)
        for start, end in ((1, 2), (1, 6), (6, 5), (6, 1)):
            with self.subTest(start=start, end=end):
                diff = self.compare(impulses(start), impulses(end), 'block')
                self.assertEqual(diff['failure'], 'alignment')
                self.assertEqual(diff['count'], 2)
                self.assertEqual(diff['first'][1], 1)
                self.assertLess(diff['max_abs'], 1e-6)

    def test_quiet_stereo_multiframe_shift(self):
        frames = (3e-7, -2e-7, 1e-7, 0.)
        early = self.parse(wav(frames + (0.,) * 4), 4)
        late = self.parse(wav((0.,) * 4 + frames), 4)
        self.assertEqual(self.compare(early, late, 'block')['failure'], 'alignment')

    def test_cropped_leading_frames(self):
        samples = (1e-7, 0., 2e-7, 0., 3e-7, 0., 4e-7, 0.)
        full = self.parse(wav(samples), 4)
        early = self.parse(wav(samples[4:] + (0.,) * 4), 4)
        self.assertEqual(self.compare(full, early, 'block')['failure'], 'alignment')

    def overlap(self, silence, resume):
        samples = (0.,) * 2050 + (.5 / 2**.5,) * 2 + silence * 499 + resume
        self.check_signal('overlap', self.parse(wav(samples), 1526))

    def test_signed_zero_in_overlap(self):
        self.overlap((0., -0.), (.25, .25))

    def test_signed_zero_is_not_resume(self):
        with self.assertRaisesRegex(ValueError, 'overlap'):
            self.overlap((0., 0.), (-0., 0.))

    def test_header(self):
        with self.assertRaisesRegex(ValueError, 'rate'):
            self.check(wav(rate=44100))
        with self.assertRaisesRegex(ValueError, 'duplicate'):
            self.check(wav(extra=chunk(b'data', bytes(32))))

    def test_nonfinite(self):
        for value in (float('nan'), float('inf'), -float('inf')):
            with self.assertRaisesRegex(ValueError, 'nonfinite'):
                self.check(wav(VECTOR[:-1] + (value,)))

    def test_repeat_includes_metadata(self):
        changed = wav(note=b'xyz')
        self.assertEqual(self.check(changed)['kind'], 'metadata-only')
        diff = self.check(changed, 'repeat')
        self.assertEqual(diff['failure'], 'repeat')
        self.assertEqual(diff['count'], 0)

    def test_truncated(self):
        for data, reason in [(wav()[:-1], 'RIFF size'), (wav(VECTOR[:-1]), 'partial frame'),
                             (wav(VECTOR[:-2]), 'frame count')]:
            with self.assertRaisesRegex(ValueError, reason):
                self.check(data)

    def test_exact_vs_block(self):
        tiny = wav(VECTOR[:-1] + (9.99e-7,))
        self.assertIsNone(self.check(tiny)['failure'])
        self.assertEqual(self.check(tiny)['first'], [3, 1])
        self.assertEqual(self.check(tiny, 'repeat')['failure'], 'repeat')
        self.assertEqual(self.check(tiny, 'same-host')['failure'], 'sample bits')
        self.assertEqual(self.check(tiny, 'cross-host')['failure'], 'sample bits')
        self.assertEqual(self.check(wav(VECTOR[:-1] + (1.001e-6,)))['failure'], 'sample delta')

    def test_signed_zero(self):
        diff = self.check(wav(VECTOR[:-1] + (-0.,)), 'same-host')
        self.assertEqual(diff['failure'], 'sample bits')
        self.assertEqual(diff['max_abs'], 0.)
        self.assertEqual(diff['count'], 1)
        self.assertEqual(diff['first'], [3, 1])

    def test_extensible_stereo(self):
        fmt = struct.pack('<HHIIHHHHI', 65534, 2, 48000, 384000, 8, 32, 22, 32, 3)
        subtype = bytes.fromhex('0300000000001000800000aa00389b71')
        body = b'WAVE' + chunk(b'fmt ', fmt + subtype) + chunk(b'data', struct.pack('<8f', *VECTOR))
        self.assertEqual(self.check(chunk(b'RIFF', body))['kind'], 'metadata-only')
        with self.assertRaisesRegex(ValueError, 'stereo'):
            self.check(chunk(b'RIFF', body.replace(fmt, fmt[:-4] + bytes([12, 0, 0, 0]))))
        with self.assertRaisesRegex(ValueError, 'float'):
            self.check(chunk(b'RIFF', body.replace(subtype, b'\x01' + subtype[1:])))

    def test_pins(self):
        with tempfile.TemporaryDirectory() as folder:
            report = dict(status='pass', baseline=None, settings='dev', sources='s',
                          host='pc', plugin_sha256='p')
            path = Path(folder)
            (path / 'report.json').write_text(json.dumps(report))
            for key in ['settings', 'sources', 'host', 'plugin_sha256']:
                with self.assertRaisesRegex(ValueError, key):
                    self.reference(path, {**report, key: 'changed'}, 'same-host')
            self.reference(path, dict(report, host='another'), 'cross-host')
            with self.assertRaisesRegex(ValueError, 'sources'):
                self.reference(path, dict(report, sources='changed'), 'cross-host')

    def test_clip_and_silence(self):
        with self.assertRaisesRegex(ValueError, 'clipping'):
            self.check(wav(VECTOR[:-1] + (-1.25,)))
        with self.assertRaisesRegex(ValueError, 'silence'):
            self.check(wav((0.,) * 8))


if __name__ == '__main__':
    unittest.main()
