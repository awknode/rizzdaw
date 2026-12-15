"""Measure the serialized style samples, using disposable directories only."""
import math
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
import unittest
import wave

import sound


def rms(x):
    return math.sqrt(sum(v*v for v in x) / len(x))


def roughness(x):
    return rms([b-a for a, b in zip(x, x[1:])])


class Pack(unittest.TestCase):
    def test_existing_pack_is_untouched_even_when_last_file_collides(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            original = root / 'noise.wav'
            original.write_bytes(b'original')
            with self.assertRaises(FileExistsError):
                sound.generate(root)
            self.assertEqual(list(root.iterdir()), [original])
            self.assertEqual(original.read_bytes(), b'original')

    def test_output_directory_link_does_not_redirect_writes(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            link = root / 'pack'
            try:
                link.symlink_to(root, target_is_directory=True)
            except (NotImplementedError, OSError) as exc:
                self.skipTest(f'Creating directory symlinks requires permission: {exc}')
            with self.assertRaises(FileExistsError):
                sound.generate(link)
            self.assertEqual(list(root.iterdir()), [link])

    def test_render(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            for name, seed in [('first', 17), ('again', 17), ('other', 23)]:
                sound.generate(root / name, seed)
            clips = {}
            for kind in ('kick', 'snare', 'riser', 'downlifter', 'impact', 'vinyl', 'noise'):
                path = root / 'first' / (kind + '.wav')
                data = path.read_bytes()
                self.assertTrue(data == (root / 'again' / path.name).read_bytes())
                self.assertTrue(data != (root / 'other' / path.name).read_bytes())
                with wave.open(str(path)) as wav:
                    self.assertEqual(wav.getparams()[:3], (1, 2, 48000))
                    n = wav.getnframes()
                    self.assertTrue(12000 <= n <= 96000)
                    x = struct.unpack(f'<{n}h', wav.readframes(n))
                self.assertEqual((x[0], x[-1]), (0, 0))
                self.assertTrue(1000 < max(map(abs, x)) < 32767)
                clips[kind] = x
            for kind in ('kick', 'snare', 'impact', 'downlifter'):
                x = clips[kind]
                self.assertGreater(rms(x[:4800]), 3*rms(x[-4800:]))
            x = clips['kick']
            self.assertGreater(roughness(x[:144]), 10*roughness(x[4800:9600]))
            crossings = sum(a < 0 <= b for a, b in zip(x[4800:14400], x[4801:14401]))
            self.assertTrue(9 <= crossings <= 12)
            s = clips['snare'][:4800]
            self.assertGreater(roughness(s), 4000)
            # The initial pitch drop leaves an arbitrary phase at 185 Hz.
            # Use both quadratures to measure the body independently of phase.
            projections = [sum(v * basis(math.tau*185*i/48000)
                               for i, v in enumerate(s)) / len(s)
                           for basis in (math.sin, math.cos)]
            self.assertGreater(math.hypot(*projections), 1000)
            x = clips['riser']
            self.assertGreater(rms(x[-4800:]), 5*rms(x[:4800]))
            self.assertGreater(roughness(x[-4800:]), 5*roughness(x[:4800]))
            vinyl = clips['vinyl']
            self.assertGreater(max(map(abs, vinyl)), 9*rms(vinyl))
            self.assertGreater(rms(clips['noise']), 2*rms(vinyl))


if __name__ == '__main__':
    unittest.main()
