"""Saved-project workshop fixtures and T-288 stdio review boundary tests."""
import hashlib
import importlib.util
import io
import json
import math
import os
from pathlib import Path
import stat
import struct
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch
import wave


ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location('bridge', ROOT / 'scripts/rizz-mcp.py')
bridge = importlib.util.module_from_spec(spec)
with patch('sys.stdout'), patch('sys.stderr'):  # Don't reconfigure the test runner.
    spec.loader.exec_module(bridge)


class Refusal(ValueError):
    pass


def digest(data):
    return hashlib.sha256(data).hexdigest()


def capture(root, song, revision):
    """Test double for known JSON fixtures in a private tree, not a safe opener."""
    if not bridge.ordinary(root, directory=True):
        raise Refusal('root')
    path = bridge.workshop_path(root, song, bridge.project_name)
    if not path or not bridge.ordinary(path):
        raise Refusal('project')
    data = path.read_bytes()
    if digest(data) != revision:
        raise Refusal('stale')
    doc = json.loads(data, object_pairs_hook=bridge.unique_object)['project']
    for bus in [doc['master'], *doc['tracks']]:
        if any(not d['type'].startswith('builtin.') for d in bus['devices']):
            raise Refusal('device')
    if doc['extensions']:
        raise Refusal('unknown dependencies')
    # Conservative subset: portable identical spellings, never try a fallback.
    # Count depth from the workshop, not from the project directory.
    prefix = song.rpartition('/')[0]
    assets = []
    for item in doc['media']:
        rel = item.get('rel_path')
        if not rel or rel != item['abs_path']:
            raise Refusal('path')
        wav = bridge.input_wav(root, f'{prefix}/{rel}' if prefix else rel)
        if not wav:
            raise Refusal('path')
        raw = wav.read_bytes()
        # The fake substitutes SHA-256 for both BLAKE3 fields. Never send to CLI.
        if digest(raw) != item['blake3']:
            raise Refusal('media changed')
        assets.append((item['id'], raw))
    return data, tuple(assets)


class FakeSession:
    """Exercise hit/publication ordering. No renderer, file writes or transport."""
    def __init__(self, *, allow_review=False):
        self.cache = {}
        self.enabled = allow_review is True
        self.renders = 0

    def revoke(self):
        self.enabled = False
        self.cache.clear()

    def remember(self, key, report):
        self.cache[key] = report
        while len(self.cache) > 16 or sum(map(len, self.cache.values())) > 4 << 20:
            del self.cache[next(iter(self.cache))]

    def review(self, snapshot, settings, before_publish=lambda: None):
        if not self.enabled:
            raise Refusal('disabled')
        project, media = snapshot()
        key = (digest(project), tuple((mid, digest(raw)) for mid, raw in media), settings)
        result = self.cache.get(key)
        if result is None:
            self.renders += 1
            result = f'fake report {self.renders}'.encode()
        before_publish()
        if not self.enabled:
            raise Refusal('disabled')
        if snapshot() != (project, media):
            raise Refusal('changed')
        self.remember(key, result)
        return result


class Workshop(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=ROOT)
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / 'Workshop'
        self.root.mkdir()
        self.song = self.root / 'Demo.rizz.json'
        self.doc = json.loads((ROOT / 'tests/fixtures/projects/sample-v1.rizz.json').read_bytes())
        self.project = self.doc['project']
        self.plugin = self.project['tracks'][0]['devices'].pop()
        self.media = self.project['media']
        for item, name in zip(self.media, ('Kick.wav', 'Pads.wav')):
            data = b'fixture:' + name.encode()
            (self.root / name).write_bytes(data)
            item.update(rel_path=name, abs_path=name, blake3=digest(data))
        self.save()
        self.session = FakeSession(allow_review=True)
        self.settings = ('master+dry', (self.project['tracks'][0]['id'],), 0, 960,
                         44100, 512, 'build-A', 'range-v1.1', 'dry-centered')

    def save(self):
        data = bridge.encode(self.doc).encode()
        self.song.write_bytes(data)
        self.revision = digest(data)

    def snapshot(self):
        return capture(self.root, self.song.relative_to(self.root).as_posix(), self.revision)

    def test_existing_permissions_do_not_advertise_review(self):
        for write in (False, True):
            for live in (False, True):
                for transport in (False, True):
                    config = SimpleNamespace(allow_write=write, live_session=live,
                                             allow_transport=transport)
                    with patch.object(bridge, 'pairing', return_value=object()):
                        server = bridge.Server(config)
                    self.assertIn('rizz_inspect', server.catalog)
                    self.assertNotIn('rizz_review', server.catalog)
                    self.assertNotIn('rizz_render', server.catalog)
                    server.phase = 'ready'
                    request = dict(jsonrpc='2.0', id=1, method='tools/call',
                                   params=dict(name='rizz_review', arguments={}))
                    with patch.object(bridge, 'execute') as execute:
                        self.assertEqual(server.handle(request)['error']['code'], -32602)
                        execute.assert_not_called()

    def test_direct_review_denied_by_default_before_read(self):
        session = FakeSession()
        snapshot = Mock(wraps=self.snapshot)
        with self.assertRaisesRegex(Refusal, 'disabled'):
            session.review(snapshot, self.settings)
        snapshot.assert_not_called()
        self.assertFalse(session.cache)
        self.assertEqual(session.renders, 0)

    def test_direct_review_requires_separate_explicit_opt_in(self):
        snapshot = Mock(wraps=self.snapshot)
        for flag in (False, None, 1, 'yes'):
            with self.subTest(flag=flag), self.assertRaisesRegex(Refusal, 'disabled'):
                FakeSession(allow_review=flag).review(snapshot, self.settings)
        snapshot.assert_not_called()
        session = FakeSession(allow_review=True)
        self.assertEqual(session.review(snapshot, self.settings), b'fake report 1')
        self.assertEqual(snapshot.call_count, 2)
        session.revoke()
        with self.assertRaisesRegex(Refusal, 'disabled'):
            session.review(snapshot, self.settings)
        self.assertEqual(snapshot.call_count, 2)

    def test_nested_paths_and_depth_from_root(self):
        folder = self.root / 'Takes'
        folder.mkdir()
        (self.root / 'Pads.wav').rename(folder / 'Pads.wav')
        self.media[1].update(rel_path='Takes/Pads.wav', abs_path='Takes/Pads.wav')
        self.save()
        self.assertEqual(self.snapshot()[1][1][1], b'fixture:Pads.wav')
        for name in ('../Pads.wav', '/Pads.wav', 'Takes/../Pads.wav', 'Takes//Pads.wav',
                     'Takes/./Pads.wav', 'Takes/deep/Pads.wav', r'C:\Pads.wav',
                     r'\\host\Pads.wav', 'Takes/NUL.wav', 'Takes/Pads.wav:x', '.hidden.wav'):
            with self.subTest(name=name):
                self.media[1].update(rel_path=name, abs_path=name)
                self.save()
                # Even if every file and directory existed and was ordinary,
                # reject the spelling before probing the filesystem.
                with patch.object(bridge, 'ordinary', return_value=True) as probe:
                    self.assertIsNone(bridge.input_wav(self.root, name))
                    probe.assert_not_called()
                with self.assertRaisesRegex(Refusal, 'path'):
                    self.snapshot()
        self.song = self.song.rename(folder / self.song.name)
        (self.root / 'Kick.wav').rename(folder / 'Kick.wav')
        self.media[1].update(rel_path='Pads.wav', abs_path='Pads.wav')
        self.save()
        self.assertEqual(len(self.snapshot()[1]), 2)
        (folder / 'Extra').mkdir()
        (folder / 'Pads.wav').rename(folder / 'Extra/Pads.wav')
        self.media[1].update(rel_path='Extra/Pads.wav', abs_path='Extra/Pads.wav')
        self.save()
        with self.assertRaisesRegex(Refusal, 'path'):
            self.snapshot()

    def test_even_unused_absolute_fallback_refused(self):
        self.project['tracks'][1]['clips'].clear()
        self.media[1]['abs_path'] = str(self.root.parent / 'Pads.wav')
        self.save()
        with self.assertRaisesRegex(Refusal, 'path'):
            self.snapshot()

    def test_external_disabled_and_unknown_dependencies_before_media(self):
        (self.root / 'Kick.wav').unlink()
        for bus in [self.project['master'], *self.project['tracks']]:
            bus['devices'].append(self.plugin)
            self.save()
            with self.assertRaisesRegex(Refusal, 'device'):
                self.snapshot()
            bus['devices'].pop()
        self.project['extensions']['unknown'] = {'sample': {'path': '../Pads.wav'}}
        self.save()
        with self.assertRaisesRegex(Refusal, 'unknown'):
            self.snapshot()

    def test_project_and_muted_media_links_even_with_identical_bytes(self):
        for path, reason in [(self.song, 'project'), (self.root / 'Pads.wav', 'path')]:
            other = path.rename(self.root.parent / path.name)
            for link in (path.hardlink_to, path.symlink_to):
                with self.subTest(path=path.name, kind=link.__name__):
                    link(other)
                    with self.assertRaisesRegex(Refusal, reason):
                        self.snapshot()
                    path.unlink()
            other.rename(path)

    def test_redirected_parent_and_simulated_reparse(self):
        folder = self.root / 'Takes'
        (self.root / 'Pads.wav').rename(self.root.parent / 'Pads.wav')
        folder.symlink_to(self.root.parent, target_is_directory=True)
        self.media[1].update(rel_path='Takes/Pads.wav', abs_path='Takes/Pads.wav')
        self.save()
        with self.assertRaisesRegex(Refusal, 'path'):
            self.snapshot()
        redirected = SimpleNamespace(st_mode=stat.S_IFDIR, st_nlink=1,
                                     st_file_attributes=stat.FILE_ATTRIBUTE_REPARSE_POINT)
        with patch.object(type(folder), 'lstat', return_value=redirected):
            self.assertFalse(bridge.ordinary(folder, directory=True))

    def review(self, **kwargs):
        return self.session.review(self.snapshot, self.settings, **kwargs)

    def test_hits_rehash_same_size_same_timestamp_and_check_moved_files(self):
        for path, reason in [(self.song, 'stale'), (self.root / 'Pads.wav', 'media changed')]:
            with self.subTest(path=path.name):
                self.review()
                original, stamp = path.read_bytes(), path.stat()
                path.write_bytes(original[:-1] + b'!')
                os.utime(path, ns=(stamp.st_atime_ns, stamp.st_mtime_ns))
                self.assertEqual(path.stat().st_mtime_ns, stamp.st_mtime_ns)
                with self.assertRaisesRegex(Refusal, reason):
                    self.review()
                path.write_bytes(original)
        (self.root / 'Pads.wav').rename(self.root / 'Moved.wav')
        with self.assertRaisesRegex(Refusal, 'path'):
            self.review()
        self.assertEqual(self.session.renders, 1)

    def test_revalidate_before_publication_on_miss_and_hit(self):
        wav = self.root / 'Pads.wav'
        original = wav.read_bytes()
        with self.assertRaisesRegex(Refusal, 'media changed'):
            self.review(before_publish=lambda: wav.write_bytes(b'changed'))
        self.assertFalse(self.session.cache)
        wav.write_bytes(original)
        self.review()
        with self.assertRaisesRegex(Refusal, 'stale'):
            self.review(before_publish=lambda: self.song.write_bytes(b'new revision'))
        self.assertEqual(self.session.renders, 2)

    def test_new_link_blocks_cached_report_even_if_bytes_match(self):
        self.review()
        wav = self.root / 'Pads.wav'
        alias = self.root.parent / 'alias.wav'
        with self.assertRaisesRegex(Refusal, 'path'):
            self.review(before_publish=lambda: alias.hardlink_to(wav))
        with self.assertRaisesRegex(Refusal, 'path'):
            self.review()
        self.assertEqual(self.session.renders, 1)

    def test_revocation_and_cancellation_discard_work(self):
        def cancel():
            raise Refusal('cancelled')

        with self.assertRaisesRegex(Refusal, 'cancelled'):
            self.review(before_publish=cancel)
        self.assertFalse(self.session.cache)
        self.review()
        with self.assertRaisesRegex(Refusal, 'disabled'):
            self.review(before_publish=self.session.revoke)
        self.assertFalse(self.session.cache)
        with self.assertRaisesRegex(Refusal, 'disabled'):
            self.review()

    def test_cache_key_and_session_isolation(self):
        first = self.review()
        self.assertEqual(self.review(), first)
        changes = ('mix', (), 1, 1920, 48000, 256, 'build-B', 'range-v2', 'other')
        for i, value in enumerate(changes):
            variant = self.settings[:i] + (value,) + self.settings[i + 1:]
            self.assertNotEqual(self.session.review(self.snapshot, variant), first)
        self.project['title'] = 'New mix'
        self.save()
        self.assertNotEqual(self.review(), first)
        self.session = FakeSession(allow_review=True)
        self.review()
        self.assertEqual(self.session.renders, 1)

    def test_cache_count_and_payload_bytes_evict_oldest(self):
        for i in range(17):
            self.session.remember(i, b'ok')
        self.assertEqual(list(self.session.cache), list(range(1, 17)))
        for i in range(17, 25):
            self.session.remember(i, b'x' * (512 << 10))
        self.assertEqual(list(self.session.cache), list(range(17, 25)))
        self.session.remember(25, b'x')
        self.assertEqual(list(self.session.cache), list(range(18, 26)))


# Selected CLI fields from docs/evidence/T-202-musical-linux.md (six decimals).
# These are observations, not complete CLI responses or new render results.
TRACK = '5b23d5cd-5ee4-5a18-81be-a8968a04c103'
OBSERVATIONS = (
    ('144fe8dadcb8aea626b3fa2f4c801c51ad24e2fa5f13506f335adb2841bc0903', -2,
     (-5.756011, -18.561187, -17.572530), (-7.989719, -21.578091, -18.965080)),
    ('5552df1d10bafbaf44caedd0089ee0d38319f5c47797a7a5c4eaef896f106c4c', -3,
     (-5.804706, -18.666235, -17.724585), (-8.989719, -22.578091, -19.965080)),
)
METERS = ('sample_peak_dbfs', 'rms_dbfs', 'integrated_lufs')


def observed_report(observation):
    revision, _, master, dry = observation
    return dict(ok=True, version=1, revision=revision, block_frames=512, report=dict(
        version=1, sample_rate_hz=48000, ppq=960, ticks=dict(start=3840, end=15360),
        frames=dict(start=96000, end=384000), audio=[
            dict(tap={'source': 'master'}, **dict(zip(METERS, master))),
            dict(tap={'source': 'independent_dry', 'track_id': TRACK}, **dict(zip(METERS, dry))),
        ]))


def public_levels(reply, revision):
    """Model a narrow projection: only validated numeric readings, no peer text."""
    if reply.get('ok') is not True or reply.get('revision') != revision:
        raise Refusal('unavailable')
    # Bind this projection to the exact Night Market request. JSON booleans
    # and floats must not alias integers (notably True == 1 in Python).
    def require_ints(obj, **expected):
        if not isinstance(obj, dict) or any(type(obj.get(k)) is not int or obj[k] != v
                                            for k, v in expected.items()):
            raise Refusal('context')

    require_ints(reply, version=1, block_frames=512)
    report = reply.get('report')
    require_ints(report, version=1, sample_rate_hz=48000, ppq=960)
    require_ints(report.get('ticks'), start=3840, end=15360)
    require_ints(report.get('frames'), start=96000, end=384000)
    taps = report['audio']
    if [row['tap'] for row in taps] != [{'source': 'master'},
                                        {'source': 'independent_dry', 'track_id': TRACK}]:
        raise Refusal('tap')
    levels = [{k: row[k] for k in METERS} for row in taps]
    for row in levels:
        for value in row.values():
            if value is not None and (type(value) not in (float, int) or not math.isfinite(value)):
                raise Refusal('reading')
    return dict(ok=True, master=levels[0], independent_dry=levels[1])


def night_market(name):
    # Read tracked bytes without expanding sparse worktrees.
    path = 'examples/night-market/' + name
    if (ROOT / path).is_file():
        return (ROOT / path).read_bytes()
    return subprocess.check_output(['git', 'cat-file', 'blob', 'HEAD:' + path], cwd=ROOT, timeout=30)


class SavedReview(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=ROOT)
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.song = self.root / 'Song.rizz'
        self.wav = self.root / 'Loop.wav'
        self.song.write_bytes(b'project')
        self.wav.write_bytes(b'audio')
        self.config = SimpleNamespace(folder=self.root, cli='fixture', allow_review=True,
                                      allow_write=False, live_session=None, allow_transport=False)

    def run_bridge(self, child, *, request_id='meter'):
        server = bridge.Server(self.config)
        server.phase = 'ready'
        request = dict(jsonrpc='2.0', id=request_id, method='tools/call', params=dict(
            name='rizz_listen', arguments=dict(song=self.song.name)))
        incoming = io.BytesIO((bridge.encode(request) + '\n').encode())
        outgoing = io.BytesIO()
        with patch.object(bridge.sys, 'stdin', SimpleNamespace(buffer=incoming)), \
             patch.object(bridge.sys, 'stdout', SimpleNamespace(buffer=outgoing)), \
             patch.object(bridge.subprocess, 'run', side_effect=child):
            bridge.serve(server)
        line = outgoing.getvalue()
        self.assertEqual(line.count(b'\n'), 1)
        self.assertLessEqual(len(line), bridge.MAX_LINE)
        reply = json.loads(line)
        self.assertEqual(reply['id'], request_id)
        if 'result' in reply:
            content = reply['result']
            self.assertEqual(json.loads(content['content'][0]['text']), content['structuredContent'])
        return reply

    def child(self, during):
        def run(argv, stdout, **kwargs):
            private = Path(argv[2])
            self.assertNotEqual(private.parent, self.root)
            self.assertEqual(private.read_bytes(), b'project')
            info = dict(ok=True, version=1, revision='a' * 64)
            if argv[1] == 'inspect':
                info.update(read_only=False, warnings=[], media=[dict(
                    path_absolute=self.wav.name, path_relative=self.wav.name)])
            else:
                self.assertEqual(argv[1], 'workshop-report')
                self.assertEqual(private.with_name(self.wav.name).read_bytes(), b'audio')
                info['report'] = dict(summary={'reading': 5})
                during(info)
            stdout.write(bridge.encode(info).encode())
            return SimpleNamespace(returncode=0)
        return run

    def test_same_bytes_new_identity_during_review(self):
        result = self.run_bridge(self.child(lambda _: None))['result']
        self.assertEqual(result['structuredContent']['report']['summary']['reading'], 5)
        for path in (self.song, self.wav):
            def replace(_):
                sibling = path.with_suffix('.replacement')
                sibling.write_bytes(path.read_bytes())
                sibling.replace(path)
            reply = self.run_bridge(self.child(replace))['result']
            self.assertEqual(reply['structuredContent']['error']['code'], 'review_refused')
            self.assertNotIn('reading', bridge.encode(reply))

    def test_deadline_and_report_budget_drop_partial_results(self):
        def cancel(_):
            raise subprocess.TimeoutExpired('private-command', 30, stderr=b'private-error')

        def oversize(info):
            info['report']['padding'] = 'x' * (400 << 10)

        for during, code in [(cancel, 'timeout'), (oversize, 'review_refused')]:
            reply = self.run_bridge(self.child(during))['result']
            self.assertTrue(reply['isError'])
            self.assertEqual(reply['structuredContent']['error']['code'], code)
            for secret in ('private-command', 'private-error', 'reading', str(self.root)):
                self.assertNotIn(secret, bridge.encode(reply))

    def test_shared_deadline_stops_a_real_report_child_and_discards_snapshot(self):
        # Only replace the CLI executable. Exercise subprocess.run's own
        # timeout/kill/reap path, including a partially written report.
        launch = subprocess.run
        calls = []
        marker = self.root / 'started'

        def child(argv, **kwargs):
            calls.append((argv[1], Path(argv[2]), kwargs['timeout']))
            if argv[1] == 'inspect':
                return self.child(self.fail)(argv, **kwargs)
            program = ('import pathlib, sys, time\n'
                       'sys.stdout.write("private unfinished bytes")\n'
                       'sys.stdout.flush()\n'
                       'pathlib.Path(sys.argv[1]).touch()\n'
                       'time.sleep(10)\n')
            return launch([sys.executable, '-I', '-c', program, str(marker)], **kwargs)

        with patch.object(bridge, 'TIMEOUT', 1):
            reply = self.run_bridge(child)['result']
        self.assertEqual([verb for verb, _, _ in calls], ['inspect', 'workshop-report'])
        self.assertTrue(marker.exists())
        self.assertTrue(0 < calls[1][2] < calls[0][2] <= 1)
        self.assertFalse(calls[1][1].parent.exists())
        self.assertEqual(reply['structuredContent']['error']['code'], 'timeout')
        self.assertNotIn('unfinished', bridge.encode(reply))
        self.assertNotIn(str(self.root), bridge.encode(reply))

    @unittest.skipUnless(os.environ.get('RIZZ_TEST_CLI'), 'set RIZZ_TEST_CLI for real saved-copy checks')
    def test_real_suggestion_rejected_after_same_path_replacement(self):
        self.config.cli = str(Path(os.environ['RIZZ_TEST_CLI']).resolve(strict=True))
        self.config.allow_write = True
        home = self.root / 'Study'
        subprocess.run([self.config.cli, 'new-song', '--style', 'minimal', '--bars', '2',
                        '--seed', '7', '--out', home], check=True, capture_output=True, timeout=30)
        server = bridge.Server(self.config)
        server.phase = 'ready'

        def call(tool, song, *, error=None, **options):
            reply = server.handle(dict(jsonrpc='2.0', id=42, method='tools/call', params=dict(
                name='rizz_' + tool, arguments=dict(song=song, **options))))
            result = reply['result']
            value = result['structuredContent']
            self.assertEqual(json.loads(result['content'][0]['text']), value)
            self.assertEqual(result['isError'], error is not None, value)
            if error:
                self.assertEqual(value['error']['code'], error)
            return value

        path = 'Study/Song.rizz'
        original = call('inspect', path)['revision']
        fast = call('apply', path, output='Faster.rizz', recipe=dict(
            version=1, revision=original, actions=[dict(op='tempo', bpm=132)]))
        saved = self.root / fast['output']
        before = saved.read_bytes()
        call('critique', fast['output'], style='unknown-test-id', range='1:1', error='review_refused')
        advice = call('critique', fast['output'], style='minimal', range='1:1')
        self.assertEqual(advice['revision'], fast['revision'])
        tempo, = [f for f in advice['report']['findings'] if f['id'] == 'tempo_bpm']
        repair = dict(tempo['fix'], revision=advice['revision'])
        self.assertTrue(call('plan', fast['output'], recipe=repair)['dry_run'])
        self.assertEqual(saved.read_bytes(), before)
        replacement = home / 'Replacement.rizz'
        replacement.write_bytes((self.root / path).read_bytes())
        replacement.replace(saved)
        self.assertEqual(call('inspect', fast['output'])['revision'], original)
        call('plan', fast['output'], recipe=repair, error='stale_revision')
        call('apply', fast['output'], recipe=repair, output='Stale.rizz', error='stale_revision')
        self.assertFalse((home / 'Stale.rizz').exists())
        self.assertEqual(saved.read_bytes(), (self.root / path).read_bytes())

    def test_dual_representation_overflow_keeps_correlation(self):
        def quoted(info):
            # Under 400 KiB in CLI JSON, over 1 MiB after double escaping.
            info['report']['quoted'] = '"' * 200000
        for key in (17, 'métrique'):
            self.assertEqual(self.run_bridge(self.child(quoted), request_id=key)['error']['code'], -32603)


class Reports(unittest.TestCase):
    def test_refuse_mismatched_report_context(self):
        for field, bad in (('version', 2), ('version', True), ('block_frames', 256),
                           ('report.version', 2), ('report.sample_rate_hz', 44100),
                           ('report.ppq', 480), ('report.ticks.start', 3841),
                           ('report.ticks.end', 15359), ('report.frames.start', 96001),
                           ('report.frames.end', 383999), ('report.frames', None)):
            with self.subTest(field=field, bad=bad):
                reply = observed_report(OBSERVATIONS[0])
                obj = reply
                *parents, key = field.split('.')
                for part in parents:
                    obj = obj[part]
                obj[key] = bad
                with self.assertRaisesRegex(Refusal, 'context'):
                    public_levels(reply, OBSERVATIONS[0][0])

    def test_existing_timeout_is_sanitized_without_retry(self):
        command = ['fixture', '/private/hidden.wav']
        timeout = subprocess.TimeoutExpired(command, 30, stderr=b'secret-token')
        with patch.object(bridge.subprocess, 'run', side_effect=timeout) as run:
            with patch.object(bridge, 'execute', side_effect=lambda *_: bridge.invoke(command)):
                result = bridge.call(None, 'fixture', {})
        run.assert_called_once_with(command, input=b'', capture_output=True, timeout=30)
        self.assertTrue(result['isError'])
        self.assertEqual(result['structuredContent']['error']['code'], 'timeout')
        for secret in (command[1], 'secret-token'):
            self.assertNotIn(secret, bridge.encode(result))

    def test_real_project_and_independent_pcm_levels(self):
        source = night_market('Night Market.rizz.json')
        self.assertEqual(digest(source), '37ca8816bb0d8f980e212ce43ce771388ad50b0a4d2639e900714841d165b996')
        project = json.loads(source)['project']
        track, = [t for t in project['tracks'] if t['id'] == TRACK]
        clip = track['clips'][0]
        media, = [m for m in project['media'] if m['id'] == clip['media']]
        self.assertEqual(media['rel_path'], 'glass-tide.wav')
        self.assertEqual([clip[k] for k in ('gain_db', 'start_ticks', 'length_ticks',
                         'source_offset_frames', 'fade_in_ticks', 'fade_out_ticks')], [-2, 0, 15360, 0, 0, 0])
        self.assertEqual((project['tempo_bpm'], project['ppq']), (120, 960))
        with wave.open(io.BytesIO(night_market('glass-tide.wav'))) as wav:
            self.assertEqual((wav.getnchannels(), wav.getframerate(), wav.getsampwidth(),
                              wav.getnframes()), (2, 48000, 2, 384000))
            wav.setpos(96000)
            pcm = wav.readframes(288000)
        self.assertEqual(len(pcm), 288000 * 4)
        peak = power = 0
        for sample, in struct.iter_unpack('<h', pcm):
            peak = max(peak, abs(sample))
            power += sample * sample
        # Stereo PCM16, centre balance sends each channel at 1/sqrt(2).
        for obs in OBSERVATIONS:
            dry = public_levels(observed_report(obs), obs[0])['independent_dry']
            self.assertAlmostEqual(dry['sample_peak_dbfs'], 20 * math.log10(peak / 32768 / math.sqrt(2))
                                   + obs[1], delta=0.0001)
            self.assertAlmostEqual(dry['rms_dbfs'], 10 * math.log10(power / 576000 / 32768**2 / 2)
                                   + obs[1], delta=0.0001)

    def test_redact_both_representations_and_refuse_untrusted_readings(self):
        revision = OBSERVATIONS[0][0]
        reply = observed_report(OBSERVATIONS[0])
        secret = '/private/hidden.wav'
        reply['report']['audio'][1].update(samples=[123456789], warnings=[secret], integrated_lufs=None)
        reply.update(path=secret, plugin_state='secret-token')
        clean = public_levels(reply, revision)
        with patch.object(bridge, 'execute', return_value=clean):
            result = bridge.call(None, 'fixture', {})
        self.assertEqual(json.loads(result['content'][0]['text']), result['structuredContent'])
        self.assertIsNone(result['structuredContent']['independent_dry']['integrated_lufs'])
        for marker in (secret, '123456789', 'secret-token'):
            self.assertNotIn(marker, bridge.encode(result))
        with self.assertRaisesRegex(Refusal, 'unavailable'):
            public_levels(observed_report(OBSERVATIONS[1]), revision)
        with self.assertRaisesRegex(Refusal, 'unavailable'):
            public_levels(bridge.failure('io', secret), revision)
        for bad in (secret, False, float('nan'), float('inf'), [0, 1]):
            reply['report']['audio'][0]['rms_dbfs'] = bad
            with self.assertRaisesRegex(Refusal, 'reading'):
                public_levels(reply, revision)

    def test_line_limit_counts_both_copies_and_newline(self):
        self.assertEqual((bridge.MAX_LINE, bridge.TIMEOUT), (1048576, 30))

        def wire_size(size):
            with patch.object(bridge, 'execute', return_value=dict(ok=True, padding='x' * size)):
                result = bridge.call(None, 'fixture', {})
            envelope = dict(jsonrpc='2.0', id=1, result=result)
            return len(json.dumps(envelope, separators=(',', ':')).encode('ascii') + b'\n')

        room = (1048576 - wire_size(0)) // 2
        self.assertLessEqual(wire_size(room), 1048576)
        self.assertGreater(wire_size(room + 1), 1048576)


if __name__ == '__main__':
    unittest.main()
