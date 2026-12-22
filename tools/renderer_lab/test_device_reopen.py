import unittest
from dataclasses import replace
from unittest.mock import patch

from device_reopen import LocalReview, encode, inspect, parse, sha


def fixture():
    bundle = 'throw new Error("must never run on reopen");'
    return encode(
        dict(
            format='manifold.package',
            schemaVersion=1,
            packageId='lab.synthetic',
            packageVersion='1.0',
            control=dict(language='javascript', format='iife', bundle=bundle, sha256=sha(bundle.encode())),
            presentation=dict(view=[], webView=dict(version=1, source=bundle)),
            state=dict(
                format='manifold.project',
                schemaVersion=1,
                projectId='manifold.graph-workspace',
                signal=dict(inputs=[], outputs=[], nodes=[], connections=[], initialParameters=[]),
            ),
        )
    )


class Reopen(unittest.TestCase):
    def setUp(self):
        self.wire = fixture()
        pin = sha(self.wire)
        self.packages = {pin: self.wire}
        self.ref = dict(
            schema='rizz-device-inspection/v1',
            instance='10101010-1000-4000-8800-000000000001',
            publisher='lab',
            packageId='lab.synthetic',
            version='1.0',
            package_sha256=pin,
            engine='a' * 64,
            catalog='b' * 64,
            dependencies=['c' * 64],
            capabilities=['event', 'parameter'],
            storage='referenced',
            locator='../ignored',
            approved=True,
            latency=385,
            opaque={'lane': [2, 1], 'preset': 'opaque', 'routes': [[1, 2]]},
        )
        self.local = LocalReview('a' * 64, 'b' * 64, frozenset(['c' * 64, 'd' * 64]))
        self.review = self.check('review-required')
        self.local = replace(self.local, approved=frozenset([self.review]))

    def check(self, expected, **updates):
        raw = b'  ' + encode(self.ref | updates) + b'\n'
        with patch('builtins.open', side_effect=AssertionError('unexpected disk resolution')):
            result = inspect(raw, self.packages, self.local)
        self.assertEqual(result.status, expected)
        self.assertEqual(result.may_prepare(), expected == 'review-matched')
        self.assertEqual(result.save_copy(), raw)
        return result.review_key

    def test_review_scope(self):
        self.assertEqual(self.check('review-matched', capabilities=['parameter', 'event']), self.review)
        self.check('review-required', capabilities=['parameter', 'event', 'route'])
        self.check('review-required', dependencies=['d' * 64])
        self.check('review-required', instance='10101010-1000-4000-8800-000000000002')
        self.check('review-required', publisher='changed')
        self.check('unsupported-scope', capabilities=['replaceGraph'])
        self.check('incompatible', catalog='d' * 64)
        self.check('incompatible', engine='d' * 64)
        self.check('identity-changed', version='2')

    def test_revocation_precedes_cached_approval(self):
        for token in [self.review, sha(self.wire), 'c' * 64]:
            self.local = replace(self.local, revoked=frozenset([token]))
            self.check('revoked')
            self.check('revoked', storage='embedded', embedded=self.wire.decode())

    def test_missing_and_relink(self):
        self.packages.clear()
        self.check('missing-package')
        self.check(
            'missing-dependency', dependencies=['f' * 64], storage='embedded', embedded=self.wire.decode()
        )
        self.check('review-matched', storage='embedded', embedded=self.wire.decode())
        self.packages[sha(self.wire)] = self.wire + b' '
        self.check('content-changed')
        self.check(
            'review-required',
            storage='embedded',
            embedded=self.wire.decode() + ' ',
            package_sha256=sha(self.wire + b' '),
        )

    def test_bundle_integrity_and_unknown_schema(self):
        bad = parse(self.wire)
        bad['control']['bundle'] = 'changed'
        for schema, status in [(1, 'bundle-mismatch'), (True, 'incompatible'), (2, 'incompatible')]:
            wire = encode(bad | dict(schemaVersion=schema))
            self.check(status, storage='embedded', embedded=wire.decode(), package_sha256=sha(wire))

    def test_malformed_and_limits(self):
        self.check('invalid', dependencies=[sha(self.wire)])
        self.check('invalid', dependencies=['c' * 64] * 2)
        self.check('invalid', instance=None)
        for prefix in [
            b'"schema":"older"',
            b'"bad":1e999',
            b'"bad":"\\ud800"',
            b'"bad":' + b'[' * 30 + b']' * 30,
            b'"bad":' + b'[' * 2000 + b']' * 2000,
        ]:
            raw = b'{' + prefix + b',' + encode(self.ref)[1:]
            outcome = inspect(raw, self.packages, self.local)
            self.assertEqual(outcome.status, 'invalid')
            self.assertEqual(outcome.save_copy(), raw)


if __name__ == '__main__':
    unittest.main()
