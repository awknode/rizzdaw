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
        self.pairing_deadline = 1800
        self.capability = 'clip_gain.v1'
        self.error = None  # Simulate an authenticated, validated desktop error.
        self.generation = 42
        self.calls = []
        self.intents = {}
        self.receipts = {}
        self.review_deadlines = {}
        self.deliver = deliver

    def dispatch(self, action, params):
        # Record attempts before any deduplication so even harmless retries fail tests.
        self.calls.append((action, params.copy()))
        if self.error is not None:
            return self.deliver({'error': self.error})
        if action == 'selection':
            return self.deliver({'generation': self.generation})
        key = params['epoch'], params['operation_id']
        if action == 'propose':
            if key not in self.intents:
                if params['expected_generation'] != self.generation:
                    return self.deliver({'error': 'stale'})
                self.intents[key] = params.copy()
                self.review_deadlines[key] = min(self.pairing_deadline, self.now + 120)
                self.receipts[key] = dict(epoch=key[0], operation_id=key[1], state='pending',
                                          applied_generation=None, audio=None)
            elif self.intents[key] != params:
                return self.deliver({'error': 'id_conflict'})
        if key not in self.receipts:
            return self.deliver({'error': 'not_found'})
        receipt = self.receipts[key]
        if receipt['state'] == 'pending':
            if self.now >= self.review_deadlines[key]:
                receipt['state'] = 'expired'
            elif self.intents[key]['expected_generation'] != self.generation:
                receipt['state'] = 'stale'
        return self.deliver(receipt.copy())


class RecoveryModel:
    """One already-negotiated launch. Session changes are observable fake inputs."""
    def __init__(self, session):
        self.session = session
        self.pin = session.pair, session.epoch
        self.revoked = False

    def discover(self):
        session = self.session
        if (self.pin != (session.pair, session.epoch) or session.now >= session.pairing_deadline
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
        if reply is not None and 'error' in reply:
            if reply['error'] in ('proposals_denied', 'wrong_epoch'):
                self.revoked = True
            return reply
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
        self.assertEqual(client.call('propose', **INTENT), {'error': 'stale'})
        self.assertEqual(session.intents, {})
        self.assertEqual(session.receipts, {})
        self.assertEqual(client.call('receipt', **QUERY), {'error': 'not_found'})
        self.assertEqual(session.calls, [('selection', dict(epoch=EPOCH, offset=0)),
                                         ('propose', INTENT), ('receipt', QUERY)])

    def test_authenticated_session_errors_revoke_even_with_unchanged_pin(self):
        for code in ('proposals_denied', 'wrong_epoch'):
            with self.subTest(code=code):
                client, session, lost = self.lost_proposal()
                session.error = code
                self.assertEqual(client.call('receipt', **vars(lost)), {'error': code})
                session.error = None
                self.assertEqual(client.discover(), ())
                for action, args in (('selection', dict(epoch=EPOCH, offset=0)),
                                     ('propose', INTENT), ('receipt', QUERY)):
                    with self.assertRaises(Unavailable):
                        client.call(action, **args)
                self.assertEqual(session.calls, [('propose', INTENT), ('receipt', QUERY)])

    def test_authenticated_busy_allows_only_explicit_retry(self):
        client, session, lost = self.lost_proposal()
        session.error = 'busy'
        self.assertEqual(client.call('receipt', **vars(lost)), {'error': 'busy'})
        self.assertEqual(session.calls, [('propose', INTENT), ('receipt', QUERY)])
        session.error = None
        self.assertEqual(client.discover(), ('selection', 'propose', 'receipt'))
        self.assertEqual(client.call('receipt', **vars(lost))['state'], 'pending')
        self.assertEqual(session.calls, [('propose', INTENT), ('receipt', QUERY), ('receipt', QUERY)])

    def test_review_expires_at_120_seconds_and_keeps_the_id(self):
        session = FakeSession()
        client = RecoveryModel(session)
        session.now = 30
        self.assertEqual(client.call('propose', **INTENT)['state'], 'pending')
        session.now = 30 + 119
        self.assertEqual(client.call('receipt', **QUERY)['state'], 'pending')
        self.assertEqual(client.call('propose', **INTENT)['state'], 'pending')
        session.now = 30 + 120
        expired = dict(**QUERY, state='expired', applied_generation=None, audio=None)
        self.assertEqual(client.call('receipt', **QUERY), expired)
        self.assertEqual(client.call('propose', **INTENT), expired)
        self.assertEqual(client.call('propose', **{**INTENT, 'gain_db': -6}), {'error': 'id_conflict'})
        self.assertEqual(client.call('receipt', **QUERY), expired)
        self.assertEqual(session.intents, {(EPOCH, OP): INTENT})

    def test_pairing_deadline_shortens_review(self):
        session = FakeSession()
        client = RecoveryModel(session)
        session.now = 1750
        self.assertEqual(client.call('propose', **INTENT)['state'], 'pending')
        session.now = 1799
        self.assertEqual(client.call('receipt', **QUERY)['state'], 'pending')
        session.now = 1800
        self.assertEqual(client.discover(), ())
        with self.assertRaises(Unavailable):
            client.call('receipt', **QUERY)
        self.assertEqual(session.calls, [('propose', INTENT), ('receipt', QUERY)])
        self.assertEqual(session.review_deadlines[EPOCH, OP], 1800)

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
