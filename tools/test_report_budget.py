"""T-198 L3 byte-boundary fixtures. No bridge, CLI, files or pairing."""
import io
import json
import unittest


def encoded(value):
    return json.dumps(value, allow_nan=False, separators=(',', ':')).encode('ascii')


def result_bytes(report):
    # The inner text is compact Unicode JSON. Only the outer line is ASCII JSON.
    text = json.dumps(report, ensure_ascii=False, allow_nan=False, separators=(',', ':'))
    return encoded(dict(isError=not report['ok'], structuredContent=report,
                        content=[dict(type='text', text=text)]))


class FixtureSession:
    """Single-threaded publication model. Cache immutable buffers in FIFO order."""
    def __init__(self, *, allow_review=False):
        self.enabled = allow_review is True
        self.cache = {}
        self.output = io.BytesIO()

    def revoke(self):
        self.enabled = False
        self.cache.clear()

    def remember(self, key, metadata, result):
        # Make room before inserting. A single uncacheable record must not
        # displace an otherwise usable session.
        remaining = (4 << 20) - len(key) - len(metadata) - len(result)
        if remaining < 0:
            return
        used = sum(len(k) + len(m) + len(r) for k, (m, r) in self.cache.items())
        while len(self.cache) >= 16 or used > remaining:
            oldest = next(iter(self.cache))
            meta, body = self.cache.pop(oldest)
            used -= len(oldest) + len(meta) + len(body)
        self.cache[key] = (metadata, result)

    def publish(self, request_id, identity, report=None, *, source='fixture', before_publish=None):
        if not self.enabled:
            raise PermissionError
        key = encoded(identity)
        hit = key in self.cache
        if hit:
            metadata, result = self.cache[key]
        else:
            metadata = encoded(dict(version=1, source=source))
            result = result_bytes(report)
        line = b'{"jsonrpc":"2.0","id":' + encoded(request_id) + b',"result":' + result + b'}\n'
        if len(line) > 1 << 20:
            raise ValueError('line budget')
        if before_publish:
            before_publish()
        if not self.enabled:
            raise PermissionError
        if not hit and report['ok']:
            self.remember(key, metadata, result)
        self.output.write(line)


def identity(index=0):
    return dict(revision=f'{index:064x}', media={'stem': 'b' * 64}, scope='dry', ids=['track'],
                ticks=[0, 960], rate=48000, block=512, build='fixture', algorithm='v1',
                settings={'tag': 'é🎵'})


def payload(padding=0, *, ok=True):
    return dict(ok=ok, label='é🎵"\\\n' + 'x' * padding)


class ReportBudget(unittest.TestCase):
    def setUp(self):
        self.session = FixtureSession(allow_review=True)

    def test_full_line_exact_limit_and_new_id_on_hit(self):
        # 214 bytes with id 1 before padding; each ASCII x occurs twice.
        report = payload(524181)
        self.session.publish(1, identity(), report)
        line = self.session.output.getvalue()
        self.assertEqual(len(line), 1048576)
        self.assertEqual(line.count(b'\n'), 1)
        self.assertTrue(line.endswith(b'\n'))
        self.assertEqual(line.count(br'\u00e9\ud83c\udfb5'), 2)
        reply = json.loads(line)
        self.assertEqual((reply['jsonrpc'], reply['id']), ('2.0', 1))
        result = reply['result']
        self.assertFalse(result['isError'])
        self.assertEqual(result['structuredContent'], report)
        self.assertEqual(json.loads(result['content'][0]['text']), report)
        with self.assertRaisesRegex(ValueError, 'line budget'):
            self.session.publish(10, identity())  # 1,048,577 including LF
        self.assertEqual(self.session.output.getvalue(), line)
        self.session.publish(2, identity())
        self.assertEqual(json.loads(self.session.output.getvalue()[1048576:])['id'], 2)

    def test_one_byte_over_on_miss_emits_and_retains_nothing(self):
        # Error has two false fields and one true, reversing success's lengths.
        for ok, request_id in [(True, 10), (False, 1)]:
            with self.subTest(ok=ok):
                with self.assertRaisesRegex(ValueError, 'line budget'):
                    self.session.publish(request_id, identity(), payload(524181, ok=ok))
                self.assertEqual(self.session.output.getvalue(), b'')
                self.assertFalse(self.session.cache)

    def test_error_at_limit_can_be_sent_but_never_cached(self):
        self.session.publish(10, identity(), payload(524180, ok=False))
        line = self.session.output.getvalue()
        self.assertEqual(len(line), 1048576)
        self.assertTrue(json.loads(line)['result']['isError'])
        self.assertFalse(self.session.cache)

    def test_unicode_request_id_uses_outer_escaping(self):
        # Quoted supplementary character takes 14 wire bytes, not 6 UTF-8 bytes.
        with self.assertRaisesRegex(ValueError, 'line budget'):
            self.session.publish('🎵', identity(), payload(524175))
        self.assertFalse(self.session.cache)
        self.assertEqual(self.session.output.getvalue(), b'')

    def hit_oldest(self, session, expected):
        start = session.output.tell()
        session.publish('hit', identity(0))  # No replacement report supplied.
        reply = json.loads(session.output.getvalue()[start:])
        self.assertEqual(reply['id'], 'hit')
        self.assertEqual(reply['result']['structuredContent'], expected)

    def test_four_mib_exact_then_one_extra_key_or_metadata_byte(self):
        # Per entry: 309 key + 32 metadata + 179 result + 2 * 524028 padding.
        for extra in ('none', 'key', 'metadata'):
            with self.subTest(extra=extra):
                session = FixtureSession(allow_review=True)
                report = payload(524028)
                for i in range(3):
                    session.publish(i, identity(i), report)
                key = identity(3)
                if extra == 'key':
                    key['settings']['tag'] += 'x'
                source = 'fixturex' if extra == 'metadata' else 'fixture'
                if extra != 'none':
                    self.hit_oldest(session, report)
                session.publish(3, key, report, source=source)
                rows = session.cache
                expected = [0, 1, 2, 3] if extra == 'none' else [1, 2, 3]
                self.assertEqual([int(json.loads(k)['revision'], 16) for k in rows], expected)
                retained = b''.join(k + m + r for k, (m, r) in rows.items())
                self.assertEqual(len(retained), 4194304 if extra == 'none' else 3145729)

    def test_seventeenth_small_entry_evicts_oldest_even_after_hit(self):
        for i in range(16):
            self.session.publish(i, identity(i), payload())
        self.assertEqual(len(self.session.cache), 16)
        self.hit_oldest(self.session, payload())
        self.session.publish(16, identity(16), payload())
        self.assertEqual(list(self.session.cache), [encoded(identity(i)) for i in range(1, 17)])

    def test_single_oversized_record_bypasses_without_flushing(self):
        self.session.publish(1, identity(), payload())
        before = self.session.cache.copy()
        key = identity(1)
        key['settings']['tag'] = '🎵' * 350000  # 4,200,000 ASCII escape bytes alone
        self.session.publish(2, key, payload())
        self.assertEqual(self.session.cache, before)
        self.assertEqual([json.loads(line)['id'] for line in
                          self.session.output.getvalue().splitlines()], [1, 2])

    def test_nonfinite_never_reaches_output_or_cache(self):
        for value in (float('nan'), float('inf'), float('-inf')):
            for field in ('id', 'key', 'metadata', 'report'):
                with self.subTest(value=value, field=field):
                    key, report = identity(), payload()
                    if field == 'key':
                        key['settings']['gain'] = value
                    if field == 'report':
                        report['audio'] = [{'peak': value}]
                    source = value if field == 'metadata' else 'fixture'
                    with self.assertRaises(ValueError):
                        self.session.publish(value if field == 'id' else 1, key, report, source=source)
                    self.assertEqual(self.session.output.getvalue(), b'')
                    self.assertFalse(self.session.cache)

    def test_revoke_after_encoding_before_publish_on_miss_and_hit(self):
        for hit in (False, True):
            with self.subTest(hit=hit):
                session = FixtureSession(allow_review=True)
                session.publish(1, identity(), payload())
                first = session.output.getvalue()
                with self.assertRaises(PermissionError):
                    session.publish(2, identity(0 if hit else 1), None if hit else payload(),
                                    before_publish=session.revoke)
                with self.assertRaises(PermissionError):
                    session.publish(3, identity(), payload())
                self.assertEqual(session.output.getvalue(), first)
                self.assertFalse(session.cache)


if __name__ == '__main__':
    unittest.main()
