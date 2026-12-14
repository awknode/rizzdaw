"""T-198 Linux snapshot experiment. Disposable inputs only; no CLI or MCP calls."""
from contextlib import ExitStack
import json
import os
from pathlib import Path
import re
import stat
import sys
import tempfile
from types import MappingProxyType
import unittest
from unittest.mock import Mock, patch

if __package__:
    from .test_workshop_review import ROOT, Refusal, bridge, digest
else:
    from test_workshop_review import ROOT, Refusal, bridge, digest


STUDIO = 'org.rizzdaw.studio'
LIMIT = 16 << 10
SAMPLE = (ROOT / 'tests/fixtures/projects/sample-v1.rizz.json').read_bytes()


def template(version):
    """Closed fixture family. Only the path/digest slots below may vary."""
    doc = json.loads(SAMPLE)
    project = doc['project']
    project['tracks'][0]['devices'].pop()  # remove disabled external slot
    media = project['media']
    media.append(dict(media[0], id='5a5a0000-0000-4000-8000-000000000003'))
    for row in media:
        row.update(abs_path='', rel_path='', blake3='')

    def layer():
        source = {'File': dict(path='', hash='', frames=128, rate=48000)}
        return dict(version=1, source=source, edges=[0, 128], selected=0, pitched=False,
                    root=60, pitch=0, reverse=False, gain_db=0, attack_ms=0, release_ms=4,
                    sustain=False, beat=False, steps=[None] * 16)

    sampler = layer() if version == 1 else dict(version=2, active=0, layers=[layer(), layer()])
    midi = dict(version=1, bars=2, step=240, root=0, scale='Chromatic', tone='Silk', notes=[])
    project['extensions'][STUDIO] = dict(version=1, instrument='synth', midi=midi, sampler=sampler)
    return doc


def references(raw):
    """Validate the whole envelope before opening any dependency, even unused ones."""
    try:
        doc = json.loads(raw.decode('utf-8'), object_pairs_hook=bridge.unique_object)
        project = doc['project']
        refs = []
        for row in project['media']:
            if row['abs_path'] != row['rel_path']:
                raise ValueError
            refs.append((row['rel_path'], row['blake3']))
            row.update(abs_path='', rel_path='', blake3='')
        sampler = project['extensions'][STUDIO]['sampler']
        version = sampler['version']
        for layer in [sampler] if version == 1 else sampler['layers']:
            file = layer['source']['File']
            refs.append((file['path'], file['hash']))
            file.update(path='', hash='')
        # Match exact keys and scalar types throughout (True must not alias 1).
        if json.dumps(doc, sort_keys=True) != json.dumps(template(version), sort_keys=True):
            raise ValueError
        for _, expected in refs:
            if not isinstance(expected, str) or not re.fullmatch('[0-9a-f]{64}', expected):
                raise ValueError
        return refs
    except (ValueError, KeyError, TypeError, RecursionError) as exc:
        raise Refusal('unsupported') from exc


def components(name, accepts):
    parts = name.split('/') if isinstance(name, str) else []
    if not (1 <= len(parts) <= 2 and all(map(bridge.plain_name, parts[:-1]))
            and accepts(parts[-1])):
        raise Refusal('path')
    return parts


def review(base, song, revision, consume):
    """base is the trusted disposable parent. Pin every edge through publication."""
    with ExitStack() as handles:
        edges = []
        files = {}
        remaining = LIMIT

        def pin(parent, name, directory=False):
            flags = os.O_DIRECTORY if directory else os.O_NONBLOCK | os.O_NOCTTY
            fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | flags, dir_fd=parent)
            handles.callback(os.close, fd)
            info = os.fstat(fd)
            if info.st_uid != os.geteuid():
                raise Refusal('ownership')
            if parent is not None and info.st_dev != os.fstat(parent).st_dev:
                raise Refusal('filesystem')
            if not directory and not (stat.S_ISREG(info.st_mode) and info.st_nlink == 1):
                raise Refusal('file')
            if parent is not None:
                edges.append((parent, name, info))
            return fd

        def copy(parts, expected):
            nonlocal remaining
            parent = root
            if len(parts) == 2:
                if parts[0] not in folders:
                    folders[parts[0]] = pin(root, parts[0], directory=True)
                parent = folders[parts[0]]
            fd = pin(parent, parts[-1])
            size = os.fstat(fd).st_size
            if not 0 < size <= remaining:
                raise Refusal('budget')
            remaining -= size
            # Two bounded reads allow deterministic replacement between chunks.
            head = os.pread(fd, min(size, 64), 0)
            data = head + os.pread(fd, size + 1 - len(head), len(head))
            if len(data) != size or digest(data) != expected:
                raise Refusal('digest')
            key = '/'.join(parts)
            if key in files:
                raise Refusal('duplicate input')
            files[key] = (fd, data)
            return data

        def verify():
            for fd, data in files.values():
                if os.pread(fd, len(data) + 1, 0) != data:
                    raise Refusal('content changed')
            for parent, name, original in edges:
                current = os.stat(name, dir_fd=parent, follow_symlinks=False)
                if not os.path.samestat(original, current):
                    raise Refusal('binding changed')
                if current.st_uid != original.st_uid:
                    raise Refusal('ownership changed')
                if stat.S_ISREG(current.st_mode) and (
                    current.st_nlink != 1 or current.st_ctime_ns != original.st_ctime_ns
                ):
                    raise Refusal('metadata changed')

        try:
            anchor = pin(None, base, directory=True)
            root = pin(anchor, 'Workshop', directory=True)
            folders = {}
            project = components(song, bridge.project_name)
            if not song.lower().endswith('.rizz.json'):
                raise Refusal('unsupported')
            inputs = []
            for name, expected in references(copy(project, revision)):
                parts = project[:-1] + components(name, bridge.wav_name)
                if len(parts) > 2:
                    raise Refusal('path')
                inputs.append((parts, expected))
            for parts, expected in inputs:
                copy(parts, expected)
            verify()
            consume(MappingProxyType({name: data for name, (_, data) in files.items()}))
            verify()
            return 'ok'
        except OSError as exc:
            raise Refusal('unavailable') from exc


@unittest.skipUnless(sys.platform == 'linux', 'Linux descriptor fixture')
class Snapshot(unittest.TestCase):
    def workshop(self, version=2, nested=False):
        temp = tempfile.TemporaryDirectory(dir=ROOT)
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name)
        self.root = self.base / 'Workshop'
        (self.root / ('Set' if nested else 'Audio')).mkdir(parents=True)
        self.doc = template(version)
        self.project = self.doc['project']
        self.studio = self.project['extensions'][STUDIO]
        self.song = 'Set/Song.rizz.json' if nested else 'Song.rizz.json'
        self.expected = {}

        def asset(leaf):
            rel = leaf if nested else 'Audio/' + leaf
            name = 'Set/' + leaf if nested else rel
            data = leaf.encode() * 16
            self.expected[name] = data
            (self.root / name).write_bytes(data)
            return rel, digest(data)

        for row, leaf in zip(self.project['media'], ('Kick.wav', 'Mute.wav', 'Unused.wav')):
            rel, sha = asset(leaf)
            row.update(abs_path=rel, rel_path=rel, blake3=sha)
        sampler = self.studio['sampler']
        layers = [sampler] if version == 1 else sampler['layers']
        for layer, leaf in zip(layers, ('Active.wav', 'Idle.wav')):
            rel, sha = asset(leaf)
            layer['source']['File'].update(path=rel, hash=sha)
        self.save()

    def save(self, raw=None):
        if raw is None:
            raw = bridge.encode(self.doc).encode()
        (self.root / self.song).write_bytes(raw)
        self.expected[self.song] = raw
        self.revision = digest(raw)

    def run_review(self, consumer):
        return review(self.base, self.song, self.revision, consumer)

    def refused(self, reason):
        consumer = Mock()
        with self.assertRaisesRegex(Refusal, reason):
            self.run_review(consumer)
        consumer.assert_not_called()

    def test_complete_private_snapshot_and_unchanged_sources(self):
        for version in (1, 2):
            for nested in (False, True):
                with self.subTest(version=version, nested=nested):
                    self.workshop(version, nested)
                    (self.root / 'Unrelated.wav').write_bytes(b'not referenced')
                    consumer = Mock()
                    self.assertEqual(self.run_review(consumer), 'ok')
                    consumer.assert_called_once_with(self.expected)
                    snapshot, = consumer.call_args.args
                    with self.assertRaises(TypeError):
                        snapshot[self.song] = b'new'
                    for name, data in self.expected.items():
                        self.assertEqual((self.root / name).read_bytes(), data)

    targets = ('Song.rizz.json', 'Audio/Kick.wav', 'Audio/Mute.wav', 'Audio/Unused.wav',
               'Audio/Active.wav', 'Audio/Idle.wav', 'Audio', 'Set', '.')

    def replace(self, path):
        other = self.base / 'other'
        if path.is_dir():
            # Preserve *every child inode*; only the parent binding changes.
            path.rename(other)
            path.mkdir()
            for child in other.iterdir():
                child.rename(path / child.name)
        else:
            other.write_bytes(path.read_bytes())
            other.replace(path)

    def test_replacement_between_chunks_pins_reader_but_blocks_consumption(self):
        pread = os.pread
        for name in self.targets:
            with self.subTest(name=name):
                self.workshop(nested=name == 'Set')
                path = self.root / name
                # For parent swaps, preserve the child inodes and interrupt the last file.
                leaf = name
                if path.is_dir():
                    leaf = 'Set/Idle.wav' if name == 'Set' else 'Audio/Idle.wav'
                original = (self.root / leaf).stat()
                chunks = []

                def read(fd, size, offset):
                    data = pread(fd, size, offset)
                    if os.path.samestat(os.fstat(fd), original):
                        if not chunks:
                            self.replace(path)
                        chunks.append(data)
                    return data

                with patch.object(os, 'pread', read):
                    self.refused('binding changed')
                self.assertGreaterEqual(len(chunks), 2)
                self.assertEqual(b''.join(chunks[:2]), self.expected[leaf])

    def test_identical_replacement_at_publication(self):
        for name in self.targets:
            with self.subTest(name=name):
                self.workshop(nested=name == 'Set')
                consumer = Mock(side_effect=lambda _: self.replace(self.root / name))
                with self.assertRaisesRegex(Refusal, 'binding changed'):
                    self.run_review(consumer)
                consumer.assert_called_once_with(self.expected)

    def test_redirect_during_copy_cannot_supply_later_inputs(self):
        self.workshop()
        audio = self.root / 'Audio'
        first = (audio / 'Kick.wav').stat()
        last = (audio / 'Idle.wav').stat()
        decoy = self.base / 'decoy'
        decoy.mkdir()
        for path in audio.iterdir():
            (decoy / path.name).write_bytes(path.read_bytes())
        forbidden = {p.stat().st_ino for p in decoy.iterdir()}
        seen = set()
        pread = os.pread

        def read(fd, size, offset):
            inode = os.fstat(fd).st_ino
            self.assertNotIn(inode, forbidden)
            if inode == first.st_ino and inode not in seen:
                audio.rename(self.root / 'Original')
                audio.symlink_to(decoy)
            seen.add(inode)
            return pread(fd, size, offset)

        with patch.object(os, 'pread', read):
            self.refused('binding changed')
        self.assertIn(last.st_ino, seen)

    def test_same_inode_edit_does_not_mutate_snapshot_or_publish(self):
        self.workshop()
        path = self.root / 'Audio/Idle.wav'
        stamp = path.stat()

        def edit(snapshot):
            path.write_bytes(b'!' * stamp.st_size)
            os.utime(path, ns=(stamp.st_atime_ns, stamp.st_mtime_ns))
            self.assertEqual(snapshot, self.expected)

        with self.assertRaisesRegex(Refusal, 'content changed'):
            self.run_review(edit)

    def test_no_reads_through_links_or_non_regular_inputs(self):
        for name, kind in (('.', 'symlink'), ('Audio', 'symlink'), ('Song.rizz.json', 'symlink'),
                           ('Audio/Idle.wav', 'symlink'), ('Audio/Unused.wav', 'hardlink'),
                           ('Audio/Active.wav', 'fifo')):
            with self.subTest(name=name, kind=kind):
                self.workshop()
                path = self.root / name
                other = path.rename(self.base / 'other')
                if kind == 'symlink':
                    path.symlink_to(other)
                elif kind == 'hardlink':
                    path.hardlink_to(other)
                else:
                    os.mkfifo(path)
                off_limits = {p.stat().st_ino for p in other.rglob('*')} | {other.stat().st_ino}
                pread = os.pread

                def read(fd, *args):
                    self.assertNotIn(os.fstat(fd).st_ino, off_limits)
                    return pread(fd, *args)

                with patch.object(os, 'pread', read):
                    self.refused('unavailable' if kind == 'symlink' else 'file')

    def assert_opens(self, opened, *dependencies):
        # Count every attempt, including failed opens and directory lookups.
        self.assertCountEqual([call.args[0] for call in opened.call_args_list],
                              [self.base, 'Workshop', self.song, *dependencies])

    def test_open_probe_observes_all_dependencies_on_valid_envelope(self):
        self.workshop()
        with patch.object(os, 'open', wraps=os.open) as opened:
            self.assertEqual(self.run_review(Mock()), 'ok')
        self.assert_opens(opened, 'Audio', 'Kick.wav', 'Mute.wav', 'Unused.wav',
                          'Active.wav', 'Idle.wav')

    def test_unsupported_envelopes_before_asset_access(self):
        for change in ('plugin', 'patch', 'unknown', 'future', 'fallback', 'duplicate', 'binary'):
            with self.subTest(change=change):
                self.workshop()
                raw = None
                if change == 'plugin':
                    self.project['master']['devices'].append(dict(enabled=False, type='vst3'))
                elif change == 'patch':
                    self.studio['clap_patch'] = dict(path='module')
                elif change == 'unknown':
                    self.project['tracks'][1]['clips'][0]['future'] = dict(path='Idle.wav')
                elif change == 'future':
                    self.studio['sampler']['version'] = 3
                elif change == 'fallback':
                    self.project['media'][2]['abs_path'] = 'Other.wav'
                elif change == 'duplicate':
                    raw = self.expected[self.song].replace(b'"path":', b'"path":"old","path":')
                else:
                    raw = b'\0binary'
                self.save(raw)
                with patch.object(os, 'open', wraps=os.open) as opened:
                    self.refused('unsupported')
                self.assert_opens(opened)

    def test_stale_revision_unverified_layer_and_total_budget(self):
        self.workshop()
        self.revision = '0' * 64
        self.refused('digest')
        self.save()
        path = self.root / 'Audio/Idle.wav'
        path.write_bytes(b'changed')
        self.refused('digest')
        path.write_bytes(b'x' * (15 << 10))
        self.refused('budget')


if __name__ == '__main__':
    unittest.main()
