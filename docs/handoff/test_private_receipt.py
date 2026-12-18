import copy
import hashlib
import json
from pathlib import Path
import tempfile
import unittest

from private_receipt import check, check_acceptance


class ReceiptTests(unittest.TestCase):
    def setUp(self):
        self.r = json.loads(Path(__file__).with_name('091-r4-sender.json').read_text())
        self.a = self.r['artifact']
        self.e = self.r['events']

    def add(self, stage, **kw):
        self.e.append(dict(stage=stage, actor=self.r['receiver'], evidence='fixture',
                           sha256=self.a['sha256'], **kw))

    def receive(self):
        self.add('AVAILABLE_TO_RECEIVER')
        self.add('RECEIVER_HASH_VERIFIED', observed_bytes=self.a['bytes'],
                 observed_sha256=self.a['sha256'])

    def test_relay_and_attachment_are_not_receipts(self):
        self.assertFalse(check(self.r)['independently_delivered'])
        self.add('AVAILABLE_TO_RECEIVER')
        self.assertFalse(check(self.r)['independently_delivered'])
        self.add('VERIFICATION_CLAIMED', scope='matrix')
        with self.assertRaises(ValueError):
            check(self.r)

    def test_replacement_and_wrong_receiver(self):
        self.receive()
        for field, value in [('observed_bytes', self.a['bytes'] - 1), ('observed_sha256', 'a'*64),
                             ('actor', self.r['delivery_owner']), ('evidence', ' ')]:
            bad = copy.deepcopy(self.r)
            bad['events'][-1][field] = value
            with self.assertRaises(ValueError):
                check(bad)

    def test_scope_and_outcome(self):
        self.receive()
        self.assertTrue(check(self.r)['independently_delivered'])
        for event in ['VERIFICATION_CLAIMED', 'VERIFICATION_COMPLETE']:
            self.add(event, scope='matrix')
            self.assertIsNone(check(self.r)['verdict'])
        self.add('ACCEPTED', scope='smoke')
        with self.assertRaises(ValueError):
            check(self.r)
        self.e[-1]['scope'] = 'matrix'
        for verdict in ['REJECTED', 'ACCEPTED']:
            self.e[-1]['stage'] = verdict
            self.assertEqual(check(self.r)['verdict'], verdict)

    def test_frozen_sender_and_requested_matrix(self):
        payload = b'fixture'
        self.a.update(bytes=len(payload), sha256=hashlib.sha256(payload).hexdigest())
        for event in self.e:
            event['sha256'] = self.a['sha256']
        sender = copy.deepcopy(self.r)
        self.r['mechanism'] = 'private attachment'
        self.receive()
        for stage in ('VERIFICATION_CLAIMED', 'VERIFICATION_COMPLETE', 'ACCEPTED'):
            self.add(stage, scope='full matrix')
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / self.a['name']
            path.write_bytes(payload)

            def final(record):
                return check_acceptance(record, sender, 'full matrix', 'private attachment', path)

            self.assertTrue(final(self.r)['local_match'])
            for key in ('profile', 'platform', 'product', 'delivery_owner', 'mechanism',
                        'scope', 'transfer', 'rejected', 'pending'):
                with self.subTest(key=key):
                    bad = copy.deepcopy(self.r)
                    if key in self.a:
                        bad['artifact'][key] = 'different'
                    elif key == 'scope':
                        for event in bad['events'][5:]:
                            event['scope'] = 'smoke only'
                    elif key == 'transfer':
                        bad['events'][2]['evidence'] = 'substitute'
                    elif key == 'rejected':
                        bad['events'][-1]['stage'] = 'REJECTED'
                    elif key == 'pending':
                        bad['events'].pop()
                    else:
                        bad[key] = 'different'
                    check(bad, path)  # Consistent by itself, but not the declared acceptance.
                    with self.assertRaises(ValueError):
                        final(bad)
            path.write_bytes(b'changed')
            with self.assertRaisesRegex(ValueError, 'digest'):
                final(self.r)
