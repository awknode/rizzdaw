"""Linux packaging contracts, no product compilation or audio device needed."""
from pathlib import Path
import json
import os
import struct
import tarfile
import tempfile
import unittest

import linux_studio as p
from studio_build_receipt import artifact


class Archive(unittest.TestCase):
    def test_hound_extensible_and_pcm24_controls(self):
        def chunk(tag, data):
            return tag + struct.pack('<I', len(data)) + data + bytes(len(data) % 2)

        def wav(tag=65534, subtype=1, bits=24, mask=3, pcm=b'\0\0\x40\0\0\xc0', duplicate=False):
            fmt = struct.pack('<HHIIHH', tag, 2, 48000, 288000, 6, 24)
            if tag == 65534:
                fmt += struct.pack('<HHII', 22, bits, mask, subtype) + bytes.fromhex('00001000800000aa00389b71')
            body = b'WAVE' + chunk(b'fmt ', fmt) + chunk(b'JUNK', b'x') + chunk(b'data', pcm)*(1+duplicate)
            return chunk(b'RIFF', body)

        for valid in (wav(), wav(mask=0), wav(tag=1)):
            self.assertEqual(p.check_pcm24(valid, 1), 1)
        for bad in (wav(subtype=3), wav(bits=16), wav(mask=1), wav(tag=3), wav()[:-1],
                    wav(pcm=b'\0\0\x40\0\0\0'), wav(duplicate=True), wav(pcm=bytes(5))):
            with self.assertRaises(ValueError):
                p.check_pcm24(bad, 1)
        with self.assertRaisesRegex(ValueError, 'length'):
            p.check_pcm24(wav())

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_linux_dependency_and_architecture(self):
        elf = Path('/bin/true')
        self.assertIn('libc.so.6', p.inspect_elf(elf)['needed'])
        other = bytearray(elf.read_bytes())
        other[18] = 183
        path = self.root / 'other'
        path.write_bytes(other)
        with self.assertRaisesRegex(ValueError, 'ELF64'):
            p.inspect_elf(path)

    def test_cargo_receipt_requires_unique_successful_bin(self):
        manifest = self.root / 'experimental/rune/Cargo.toml'
        executable = self.root / 'redirected slot/release/studio'
        record = dict(reason='compiler-artifact', target=dict(name='studio', kind=['bin']),
                      manifest_path=str(manifest), profile=dict(test=False), executable=str(executable))
        done = {'reason': 'build-finished', 'success': True}
        foreign = dict(record, manifest_path=str(self.root / 'other/Cargo.toml'))
        harness = dict(record, profile=dict(test=True))

        def parse(*events):
            return artifact(map(json.dumps, events), 'studio', manifest)

        self.assertEqual(parse(foreign, harness, record, done), executable)
        for events in [(record,), (record, dict(done, success=False)), (record, record, done),
                       (foreign, harness, done), (dict(record, executable='relative/studio'), done)]:
            with self.assertRaises(ValueError):
                parse(*events)

    def test_demo_and_policy(self):
        for project, count in p.DEMOS.items():
            data = p.pinned('examples/' + project)
            self.assertEqual(len(p.demo_paths(data, count)), count)
        bad = json.dumps({'project': {'media': [{'rel_path': '../escape.wav'}]}})
        with self.assertRaises(ValueError):
            p.demo_paths(bad, 1)
        policy = p.linux_policy(p.pinned('experimental/rune/about.toml').decode())
        self.assertNotIn('x86_64-pc-windows-msvc', policy)
        self.assertIn('x86_64-unknown-linux-gnu', policy)
        self.assertIn('[rune.clarify]', policy)

    def test_relocation_repeatability_permissions_and_payload(self):
        root = self.root / p.NAME
        root.mkdir()
        for name in ['studio', 'rizzdaw-cli', 'demo Ü']:
            (root / name).write_bytes(b'fixture')
        p.write(root / 'SHA256SUMS', p.checksums(root))
        a, b = self.root / 'a', self.root / 'b'
        p.pack(root, a, 12345)
        os.utime(root / 'studio', (60, 61))
        p.pack(root, b, 12345)
        self.assertEqual(a.read_bytes(), b.read_bytes())
        dest = self.root / 'relocated ü'
        dest.mkdir()
        unpacked = p.extract(a, dest)
        self.assertTrue(os.access(unpacked / 'studio', os.X_OK))
        self.assertFalse(os.access(unpacked / 'demo Ü', os.X_OK))
        (root / 'studio').write_bytes(b'tampered')
        p.pack(root, self.root / 'c', 12345)
        dest = self.root / 'second'
        dest.mkdir()
        with self.assertRaisesRegex(ValueError, 'payload'):
            p.extract(self.root / 'c', dest)

    def test_archive_traversal(self):
        for i, name in enumerate((p.NAME + '/../escape', '/tmp/other', p.NAME + '/link')):
            path = self.root / str(i)
            with tarfile.open(path, 'w:gz') as tar:
                entry = tarfile.TarInfo(name)
                entry.type = tarfile.SYMTYPE
                entry.linkname = 'outside'
                tar.addfile(entry)
            with self.assertRaises(ValueError):
                p.extract(path, self.root)

    def test_device_status_excludes_false_success(self):
        tree = [{'text': 'DEVICE SETTINGS'}, {'text': 'NULL AUDIO    /    LINK OFFLINE'}]
        self.assertEqual(p.footer_status(tree), 'NULL AUDIO')
        tree.append({'name': 'DEVICE    /    LINK OFFLINE'})
        with self.assertRaises(ValueError):
            p.footer_status(tree)
        with self.assertRaises(ValueError):
            p.footer_status({'text': 'DEVICE SETTINGS'})


if __name__ == '__main__':
    unittest.main()
