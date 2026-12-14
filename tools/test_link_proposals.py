"""CR-009: real loopback framing with a disposable pairing and a fake desktop."""
from concurrent.futures import ThreadPoolExecutor
import importlib.util
import json
from pathlib import Path
import socket
import tempfile
import unittest
import uuid

from link_proposals import Channel

spec = importlib.util.spec_from_file_location('bridge', Path(__file__).resolve().parents[1] / 'scripts/rizz-mcp.py')
bridge = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bridge)


class TestChannel(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name).resolve() / 'pair.json'
        self.sock = socket.socket()
        self.addCleanup(self.sock.close)
        self.sock.bind(('127.0.0.1', 0))
        self.sock.listen()
        self.sock.settimeout(3)
        self.token = uuid.uuid4().hex
        self.path.touch(mode=0o600)
        self.path.write_text(json.dumps(dict(version=1, port=self.sock.getsockname()[1], token=self.token)))
        self.epoch, self.op, self.clip, self.snapshot = (str(uuid.uuid4()) for _ in range(4))
        self.base = dict(version=1, ok=True, epoch=self.epoch, capability='clip_gain.v1')
        self.hello = dict(self.base, max_selected=256, page_size=16, review_seconds=120)
        self.payload = dict(epoch=self.epoch, target=self.clip, operation_id=self.op, expected_generation=7, gain_db=-3)
        self.pending = dict(self.base, operation_id=self.op, state='pending', applied_generation=None, audio=None)

    def transaction(self, reply, call, *, before_reply=None):
        def desktop():
            conn, _ = self.sock.accept()
            with conn:
                conn.settimeout(2)
                with conn.makefile('rb') as stream:
                    raw = stream.read(16385)  # requires EOF before responding
                self.assertLessEqual(len(raw), 16384)
                self.assertTrue(raw.endswith(b'\n'))
                command = json.loads(raw)
                self.assertEqual(command.pop('token'), self.token)
                self.assertEqual(command['capability'], 'clip_gain.v1')
                if before_reply is not None:
                    before_reply()
                conn.sendall(reply if isinstance(reply, bytes) else json.dumps(reply).encode() + b'\n')
                return command
        with ThreadPoolExecutor(1) as pool:
            task = pool.submit(desktop)
            result = call()
            return task.result(), result

    def open(self):
        request, channel = self.transaction(self.hello, lambda: Channel.open(bridge, self.path, enabled=True))
        self.assertEqual(request['action'], 'negotiate')
        self.assertEqual(set(channel.catalog), {'rizz_selection', 'rizz_propose_gain', 'rizz_receipt'})
        return channel

    def test_discovery_and_permissions(self):
        self.assertIsNone(Channel.open(bridge, self.path, enabled=False))
        for reply in (dict(self.hello, page_size=True), dict(self.hello, capability='other'),
                      dict(version=1, ok=False, error=dict(code='proposals_denied', message=self.token))):
            _, channel = self.transaction(reply, lambda: Channel.open(bridge, self.path, enabled=True))
            self.assertIsNone(channel)

    def test_round_trip(self):
        channel = self.open()
        page = dict(self.base, snapshot=self.snapshot, generation=7, next_offset=None, unit='dB',
                    min=-120, max=24, silence='-inf', items=[dict(target=self.clip, track=self.op, gain_db=-2)])
        _, read = self.transaction(page, lambda: channel.call('rizz_selection', {'offset': 0}))
        self.assertEqual(read['items'], page['items'])
        self.assertEqual(read['epoch'], self.epoch)
        command, result = self.transaction(self.pending, lambda: channel.call('rizz_propose_gain', self.payload))
        self.assertEqual(command['params'], self.payload)
        self.assertEqual(result['state'], 'pending')
        receipt = dict(self.pending, state='applied', applied_generation=8, audio='submitted')
        _, result = self.transaction(receipt, lambda: channel.call('rizz_receipt', dict(epoch=self.epoch, operation_id=self.op)))
        self.assertEqual(result['audio'], 'submitted')

    def test_refuses_before_connecting(self):
        channel = self.open()
        for bad in [dict(gain_db=True), dict(gain_db=24.001), dict(expected_generation=False),
                    dict(epoch=self.clip), dict(token=self.token), dict(action='accept')]:
            self.assertFalse(channel.call('rizz_propose_gain', {**self.payload, **bad})['ok'])
        self.assertFalse(channel.call('rizz_selection', dict(offset=16))['ok'])
        self.path.unlink()
        self.assertFalse(channel.call('rizz_propose_gain', self.payload)['ok'])
        self.sock.setblocking(False)
        with self.assertRaises(BlockingIOError):
            self.sock.accept()

    def test_never_trust_peer_text_or_wrong_receipts(self):
        channel = self.open()
        for bad in (dict(self.pending, operation_id=self.clip), dict(self.pending, epoch=self.clip),
                    dict(self.pending, state='applied'), dict(self.pending, audio=self.token),
                    dict(version=1, ok=False, error=dict(code='stale', message=self.token)),
                    json.dumps(self.pending).encode() + b'\nX'):
            _, result = self.transaction(bad, lambda: channel.call('rizz_propose_gain', self.payload))
            self.assertFalse(result['ok'])
            self.assertNotIn(self.token, json.dumps(result))

    def test_reformatted_token_never_becomes_a_public_identifier(self):
        secret = str(uuid.UUID(hex=self.token))
        _, channel = self.transaction(dict(self.hello, epoch=secret),
                                      lambda: Channel.open(bridge, self.path, enabled=True))
        self.assertIsNone(channel)
        channel = self.open()
        page = dict(self.base, snapshot=self.snapshot, generation=7, next_offset=None, unit='dB',
                    min=-120, max=24, silence='-inf', items=[dict(target=self.clip, track=secret, gain_db=0)])
        _, read = self.transaction(page, lambda: channel.call('rizz_selection', {'offset': 0}))
        self.assertFalse(read['ok'])
        self.assertNotIn(secret, json.dumps(read))

    def test_existing_quiet_gain_is_readable_but_not_a_valid_proposal(self):
        channel = self.open()
        page = dict(self.base, snapshot=self.snapshot, generation=7, next_offset=None, unit='dB',
                    min=-120, max=24, silence='-inf', items=[dict(target=self.clip, track=self.op, gain_db=-130)])
        _, read = self.transaction(page, lambda: channel.call('rizz_selection', {'offset': 0}))
        self.assertTrue(read['ok'])
        self.assertEqual(read['items'][0]['gain_db'], -130)
        self.assertFalse(channel.call('rizz_propose_gain', dict(self.payload, gain_db=-130))['ok'])

    def test_permission_loss_invalidates_negotiated_tools(self):
        channel = self.open()
        denied = dict(version=1, ok=False, error=dict(code='proposals_denied', message=self.token))
        _, result = self.transaction(denied, lambda: channel.call('rizz_propose_gain', self.payload))
        self.assertFalse(result['ok'])
        self.assertFalse(channel.catalog)
        self.assertFalse(channel.call('rizz_propose_gain', self.payload)['ok'])

    def test_replacement_while_waiting_discards_receipt_and_revokes_catalog(self):
        channel = self.open()
        replacement = self.path.with_name('replacement.json')
        replacement.touch(mode=0o600)
        replacement.write_text(json.dumps(dict(version=1, port=self.sock.getsockname()[1], token=uuid.uuid4().hex)))
        _, result = self.transaction(self.pending, lambda: channel.call('rizz_propose_gain', self.payload),
                                     before_reply=lambda: replacement.replace(self.path))
        self.assertEqual(result['error']['code'], 'invalid_pairing')
        self.assertFalse(channel.catalog)
        self.assertIsNone(channel.epoch)

    def test_stale_receipt_never_confirms_an_edit(self):
        channel = self.open()
        args = dict(epoch=self.epoch, operation_id=self.op)
        stale = dict(self.pending, state='stale')
        _, result = self.transaction(stale, lambda: channel.call('rizz_receipt', args))
        self.assertEqual(result['state'], 'stale')
        self.assertIsNone(result['applied_generation'])
        self.assertIsNone(result['audio'])
        for reply in (dict(stale, applied_generation=8), dict(stale, audio='submitted'),
                      dict(stale, epoch=self.snapshot), dict(stale, operation_id=self.snapshot)):
            _, result = self.transaction(reply, lambda: channel.call('rizz_receipt', args))
            self.assertEqual(result['error']['code'], 'invalid_reply')


if __name__ == '__main__':
    unittest.main()
