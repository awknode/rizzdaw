"""Draft T-195: in-memory recovery scenarios above the authenticated exchange."""
from dataclasses import dataclass
import unittest
from uuid import UUID


PAIR, EPOCH, OP, CLIP, OTHER = (UUID(int=n, version=4) for n in range(1, 6))
INTENT = dict(epoch=EPOCH, operation_id=OP, expected_generation=42, target=CLIP, gain_db=-3)
QUERY = dict(epoch=EPOCH, operation_id=OP)
TOOLS = ('selection', 'propose', 'receipt')


@dataclass(frozen=True)
class Unknown:
    """Local result, not a desktop state. Retain only the original lookup IDs."""
    epoch: UUID
    operation_id: UUID


class Unavailable(Exception):
    pass


def deliver(reply):
    return reply


class FakeSession:
    """Single in-memory desktop. The test controls local decisions and delivery."""
    def __init__(self):
        self.pair = PAIR  # Synthetic identity, independent of the editor epoch.
        self.epoch = EPOCH
        self.now = 0
        self.capability = 'clip_gain.v1'
        self.generation = 42
        self.calls = []
        self.intents = {}
        self.receipts = {}
        self.deliver = deliver

    def dispatch(self, action, params):
        # Record attempts before any deduplication so even harmless retries fail tests.
        self.calls.append((action, params.copy()))
        if action == 'selection':
            return self.deliver({'generation': self.generation})
        key = params['epoch'], params['operation_id']
        if action == 'propose':
            if key not in self.intents:
                self.intents[key] = params.copy()
                state = 'pending' if params['expected_generation'] == self.generation else 'stale'
                self.receipts[key] = dict(epoch=key[0], operation_id=key[1], state=state,
                                          applied_generation=None, audio=None)
            elif self.intents[key] != params:
                raise AssertionError('operation ID reused with a different intent')
        return self.deliver(self.receipts[key].copy())


class RecoveryModel:
    """One already-negotiated launch. Session changes are observable fake inputs."""
    def __init__(self, session):
        self.session = session
        self.pin = session.pair, session.epoch
        self.revoked = False

    def discover(self):
        session = self.session
        if (self.pin != (session.pair, session.epoch) or session.now >= 1800
                or session.capability != 'clip_gain.v1'):
            self.revoked = True
        return () if self.revoked else TOOLS

    def call(self, action, **params):
        if action not in self.discover() or params['epoch'] != self.pin[1]:
            raise Unavailable
        try:
            reply = self.session.dispatch(action, params)
        except InterruptedError:
            reply = None
        if not self.discover():
            reply = None
        if action == 'selection':
            if reply is None:
                raise Unavailable
        elif (reply is None or reply['epoch'] != params['epoch']
              or reply['operation_id'] != params['operation_id']):
            return Unknown(params['epoch'], params['operation_id'])
        return reply


def interrupt(_reply):
    raise InterruptedError


class TestRecovery(unittest.TestCase):
    def lost_proposal(self):
        session = FakeSession()
        client = RecoveryModel(session)
        session.deliver = interrupt
        result = client.call('propose', **INTENT)
        self.assertEqual(result, Unknown(EPOCH, OP))
        self.assertEqual(session.intents, {(EPOCH, OP): INTENT})
        self.assertEqual(session.calls, [('propose', INTENT)])
        session.deliver = deliver
        return client, session, result

    def test_explicit_lookup_after_lost_proposal_and_lost_receipt(self):
        client, session, lost = self.lost_proposal()
        self.assertEqual(client.discover(), ('selection', 'propose', 'receipt'))
        session.deliver = interrupt
        self.assertEqual(client.call('receipt', **vars(lost)), lost)
        self.assertEqual(session.calls, [('propose', INTENT), ('receipt', QUERY)])
        session.deliver = deliver
        self.assertEqual(client.call('receipt', **vars(lost)),
                         dict(**QUERY, state='pending', applied_generation=None, audio=None))
        self.assertEqual(session.calls, [('propose', INTENT), ('receipt', QUERY), ('receipt', QUERY)])

    def test_other_epoch_or_misbound_receipt_cannot_resolve_missing_reply(self):
        client, session, lost = self.lost_proposal()
        with self.assertRaises(Unavailable):
            client.call('receipt', epoch=OTHER, operation_id=OP)
        self.assertEqual(session.calls, [('propose', INTENT)])
        for field in ('epoch', 'operation_id'):
            with self.subTest(field=field):
                session.deliver = lambda reply: {**reply, field: OTHER}
                self.assertEqual(client.call('receipt', **vars(lost)), lost)
        self.assertEqual(session.calls, [('propose', INTENT), ('receipt', QUERY), ('receipt', QUERY)])

    def test_new_selection_generation_does_not_rebase_stale_intent(self):
        client, session, lost = self.lost_proposal()
        session.generation = 44  # Local edit and undo; same content, newer generation.
        session.receipts[EPOCH, OP]['state'] = 'stale'
        self.assertEqual(client.call('selection', epoch=EPOCH, offset=0), {'generation': 44})
        self.assertEqual(client.call('receipt', **vars(lost)),
                         dict(**QUERY, state='stale', applied_generation=None, audio=None))
        self.assertEqual(session.calls, [('propose', INTENT), ('selection', dict(epoch=EPOCH, offset=0)),
                                         ('receipt', QUERY)])
        self.assertEqual(session.intents[EPOCH, OP]['expected_generation'], 42)

    def test_stale_submission_is_not_rewritten_or_resubmitted(self):
        session = FakeSession()
        client = RecoveryModel(session)
        session.generation = 44
        self.assertEqual(client.call('selection', epoch=EPOCH, offset=0), {'generation': 44})
        self.assertEqual(client.call('propose', **INTENT),
                         dict(**QUERY, state='stale', applied_generation=None, audio=None))
        self.assertEqual(session.calls, [('selection', dict(epoch=EPOCH, offset=0)), ('propose', INTENT)])

    def test_applied_document_does_not_confirm_audio_adoption(self):
        for audio in ('pending', 'submitted', 'rebuild_failed', 'unconfirmed'):
            with self.subTest(audio=audio):
                client, session, lost = self.lost_proposal()
                session.generation = 43
                session.receipts[EPOCH, OP].update(state='applied', applied_generation=43, audio=audio)
                self.assertEqual(client.call('receipt', **vars(lost)),
                                 dict(**QUERY, state='applied', applied_generation=43, audio=audio))
                self.assertEqual(session.calls, [('propose', INTENT), ('receipt', QUERY)])

    def test_terminal_loss_revokes_discovery_and_cached_calls_independently(self):
        for field, value in (('pair', OTHER), ('epoch', OTHER), ('now', 1800), ('capability', None)):
            for first in ('discover', 'selection', 'propose', 'receipt'):
                with self.subTest(loss=field, first=first):
                    client, session, lost = self.lost_proposal()
                    session.now = 1799
                    self.assertEqual(client.discover(), ('selection', 'propose', 'receipt'))
                    previous = getattr(session, field)
                    setattr(session, field, value)
                    if first == 'discover':
                        self.assertEqual(client.discover(), ())
                    else:
                        args = {'selection': dict(epoch=EPOCH, offset=0), 'propose': INTENT,
                                'receipt': vars(lost)}
                        with self.assertRaises(Unavailable):
                            client.call(first, **args[first])
                    self.assertEqual(client.discover(), ())
                    # Restoring the old inputs must not revive this launch.
                    setattr(session, field, previous)
                    self.assertEqual(client.discover(), ())
                    with self.assertRaises(Unavailable):
                        client.call('receipt', **vars(lost))
                    self.assertEqual(session.calls, [('propose', INTENT)])

    def test_revocation_during_submission_discards_even_a_valid_reply(self):
        session = FakeSession()
        client = RecoveryModel(session)

        def revoke(reply):
            session.capability = None
            return reply

        session.deliver = revoke
        self.assertEqual(client.call('propose', **INTENT), Unknown(EPOCH, OP))
        session.capability = 'clip_gain.v1'
        self.assertEqual(client.discover(), ())
        with self.assertRaises(Unavailable):
            client.call('receipt', **QUERY)
        self.assertEqual(session.calls, [('propose', INTENT)])


if __name__ == '__main__':
    unittest.main()
