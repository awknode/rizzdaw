import copy
import json
from pathlib import Path
import unittest

from private_receipt import check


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
