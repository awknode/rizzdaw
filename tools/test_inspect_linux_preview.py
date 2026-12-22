"""Exercise the actual preview writer with inert fixtures, never product binaries."""
import gzip
import json
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import inspect_linux_preview as verify
import linux_studio as writer


class Preview(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        base = Path(tmp.name)
        self.stage = base / writer.NAME
        self.stage.mkdir()
        self.archive = base / writer.ARCHIVE
        self.receipt = base / 'receipt.json'
        self.media = self.stage / 'examples/afterglow/break.wav'
        self.media.parent.mkdir(parents=True)
        (self.stage / 'examples/night-market').mkdir()
        self.media.write_bytes(b'signal')
        self.refs = {'examples/afterglow/break.wav': (6, writer.digest(self.media))}

        license_text = (writer.ROOT / 'LICENSE-MIT').read_text()

        def section(rows, credit):
            text = license_text.replace('2026 RizzDAW contributors', credit)
            return f'### MIT License\n\n{rows}\n\n~~~~\n{text}\n~~~~\n\n'

        self.gui = self.stage / writer.NOTICES[1]
        self.gui.write_text('# Rune Studio third-party notices\n\n## Rust dependencies\n\n' +
                            section('- `rune 0.0.1`', '2026 Anomaly') +
                            section('- `midir 0.11.2`', '2015 Patrick Reisert and the RtMidi contributors') +
                            section('- `alsa 0.11.0`\n- `cpal 0.18.2`\n- `wgpu 30.0.2`', 'Test'))
        (self.stage / writer.NOTICES[0]).write_text('# RizzDAW third-party notices\n\n## Rust dependencies\n\n' +
                                                  section('- `serde 1.0.228`\n- `hound 3.5.1`', 'Test') +
                                                  section('- `blake3 1.8.9`', 'Test'))
        programs = {}
        receipt = dict(source=writer.SOURCE, tree=writer.TREE, target=writer.TARGET, programs={})
        for name, version in zip(writer.PROGRAMS, ('2.35', '2.9')):
            path = self.stage / name
            path.write_bytes(b'\x7fELF\x02\x01\x01' + bytes(9) + b'\x03\0>\0' + name.encode() * 12000)
            programs[name] = dict(sha256=writer.digest(path), needed=['libc.so.6'], glibc=version)
            receipt['programs'][name] = dict(programs[name], bytes=path.stat().st_size, command=['cargo'])
        self.receipt.write_text(json.dumps(receipt))
        self.receipts = verify.build_receipts(self.receipt, None, None)
        self.manifest = dict(schema=1, channel='private-preview', version=writer.VERSION, target=writer.TARGET,
                             source=writer.SOURCE, tree=writer.TREE, programs=programs, demos=writer.DEMOS,
                             glibc_symbols='2.35')
        (self.stage / 'READ-ME-FIRST.txt').write_text(
            (writer.ROOT / 'tools/linux_studio_readme.txt').read_text().replace('@GLIBC@', '2.35'))

    def pack(self, extra_sum=''):
        (self.stage / 'manifest.json').write_text(json.dumps(self.manifest, indent=2, sort_keys=True) + '\n')
        (self.stage / 'SHA256SUMS').write_text(writer.checksums(self.stage) + extra_sum)
        self.archive.unlink(missing_ok=True)
        writer.pack(self.stage, self.archive, 1797888516)
        return writer.digest(self.archive)

    def check(self, digest=None):
        with patch.object(verify, 'references', return_value=self.refs):
            return verify.inspect(self.archive, digest or writer.digest(self.archive), self.receipts)

    def test_writer_with_real_pinned_demo_inventory_and_legacy_hashes(self):
        self.media.unlink()
        self.media.parent.rmdir()
        (self.stage / 'examples/night-market').rmdir()
        with patch.object(writer, 'pinned', lambda path: verify.git_object('blob', f'{writer.SOURCE}:{path}')):
            writer.resources(self.stage)
        digest = self.pack()
        result = verify.inspect(self.archive, digest, self.receipts, self.stage)
        self.assertEqual(result['files'], 55)
        self.assertEqual(sum(result['demos'].values()), 42)
        self.assertEqual(result['bytes'], self.archive.stat().st_size)
        legacy = verify.build_receipts(None, writer.digest(self.stage / 'studio'),
                                       writer.digest(self.stage / 'rizzdaw-cli'))
        self.assertEqual(verify.inspect(self.archive, digest, legacy), result)

    def test_external_digest_and_binary_receipts_required(self):
        self.pack()
        with self.assertRaisesRegex(ValueError, 'archive SHA-256 mismatch'):
            self.check('a' * 64)
        with self.assertRaisesRegex(ValueError, 'missing'):
            verify.build_receipts(None, 'a' * 64, None)
        for key, value in [('bytes', 12), ('needed', ['other.so']), ('glibc', '2.36'), ('sha256', 'f' * 64)]:
            with self.subTest(key=key), patch.dict(self.receipts['studio'], {key: value}), \
                    self.assertRaisesRegex(ValueError, 'mismatch: studio'):
                self.check()

    def test_rehashed_media_and_spurious_checksum(self):
        self.pack('a' * 64 + '  extra\n')
        with self.assertRaisesRegex(ValueError, 'embedded SHA256SUMS'):
            self.check()
        self.media.write_bytes(b'forged')
        self.pack()
        with self.assertRaisesRegex(ValueError, 'pinned content'):
            self.check()

    def test_rehashed_program_and_wrong_architecture(self):
        path = self.stage / 'studio'
        for offset, error in [(65537, 'binary SHA-256 mismatch'), (18, 'not x86-64 ELF')]:
            with path.open('r+b') as f:
                f.seek(offset)
                f.write(b'\xff')
            self.manifest['programs']['studio']['sha256'] = writer.digest(path)
            self.pack()
            with self.assertRaisesRegex(ValueError, error):
                self.check()

    def test_rehashed_identity_and_version(self):
        for key in ('source', 'tree', 'target', 'version', 'glibc_symbols', 'channel'):
            with self.subTest(key=key), patch.dict(self.manifest, {key: 'wrong'}):
                self.pack()
                with self.assertRaisesRegex(ValueError, 'manifest mismatch'):
                    self.check()

    def test_misassigned_grants_and_missing_dependency(self):
        original = self.gui.read_text()
        for changed in (original.replace('alsa 0.11.0', 'other 1.0'),
                        original.replace('RtMidi', 'Other'),
                        original.replace('- `rune 0.0.1`', '').replace('- `cpal', '- `rune 0.0.1`\n- `cpal')):
            self.gui.write_text(changed)
            self.pack()
            with self.assertRaisesRegex(ValueError, 'attribution or grant'):
                self.check()

    def test_invalid_headers_even_with_correct_tar_checksum(self):
        self.pack()
        tar = gzip.decompress(self.archive.read_bytes())
        for attr, value in [('name', '../escape'), ('name', writer.NAME + '/./'), ('name', '/absolute'),
                            ('mode', 0o777), ('type', tarfile.SYMTYPE), ('type', tarfile.LNKTYPE),
                            ('type', tarfile.XHDTYPE), ('type', tarfile.GNUTYPE_LONGNAME)]:
            with self.subTest(attr=attr, value=value):
                info = tarfile.TarInfo.frombuf(tar[:512], 'utf-8', 'strict')
                setattr(info, attr, value)
                if attr == 'type':
                    info.size = 1024**3
                self.archive.write_bytes(gzip.compress(info.tobuf(tarfile.GNU_FORMAT) + tar[512:]))
                with self.assertRaisesRegex(ValueError, 'header'):
                    self.check()

    def test_extra_member_truncation_and_concatenation(self):
        self.pack()
        data = self.archive.read_bytes()
        for bad in (data[:-1], data + gzip.compress(b''), data + b'junk'):
            self.archive.write_bytes(bad)
            with self.assertRaisesRegex(ValueError, 'truncated|trailing'):
                self.check()
        (self.stage / 'zz-extra').write_text('extra')
        self.pack()
        with self.assertRaisesRegex(ValueError, 'unexpected tar member'):
            self.check()

    def test_metadata_size_limit(self):
        (self.stage / 'READ-ME-FIRST.txt').write_bytes(bytes(65537))
        self.pack()
        with self.assertRaisesRegex(ValueError, 'oversized metadata'):
            self.check()


if __name__ == '__main__':
    unittest.main()
