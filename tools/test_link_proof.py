"""Draft T-195 only: two disposable peers, no bridge imports or pairing files."""
import base64
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, replace
import hmac
import json
import re
import secrets
import socket
from threading import Event
import time
import unittest


LIMIT = 16384
REQUEST = (b'{"version":2,"capability":"clip_gain.v1","action":"receipt",'
           b'"params":{"epoch":"E","operation_id":"I"}}')
REPLY = (b'{"version":2,"ok":true,"capability":"clip_gain.v1","epoch":"E",'
         b'"operation_id":"I","state":"pending","applied_generation":null,"audio":null}')
DENIED = (b'{"version":2,"ok":false,"error":{"code":"proposals_denied",'
          b'"message":"synthetic peer text"}}')


class Refused(Exception):
    pass


class OutcomeUnknown(Exception):
    """An unverified reply is not evidence of rejection."""


def require(condition):
    if not condition:
        raise Refused


def mac(key, data):
    return hmac.digest(key, data, 'sha256')


def tag(key, role, client, server, *bodies):
    require(len(key) == len(client) == len(server) == 32)
    require({b'S': 0, b'C': 1, b'R': 2}.get(role) == len(bodies))
    data = b'rizzdaw.link.v2\0' + role + client + server
    for body in bodies:
        data += len(body).to_bytes(4, 'big') + body
    return mac(key, data)


def verify(received, expected):
    require(len(received) == 32 and hmac.compare_digest(received, expected))


def line(role, value, tail=None):
    prefix = b'V2 ' + role + b' ' + value.hex().encode('ascii')
    return prefix + (b'' if tail is None else b' ' + tail) + b'\n'


def proof_line(key, c, s):
    return line(b'S', s, tag(key, b'S', c, s).hex().encode('ascii'))


def unhex(field):
    require(re.fullmatch(b'[0-9a-f]{64}', field))
    return bytes.fromhex(field.decode('ascii'))


def envelope(body):
    def unique(pairs):
        obj = dict(pairs)
        require(len(obj) == len(pairs))
        return obj

    def invalid_number(_):
        # The receipt and error schemas in this fixture have no floating fields.
        raise Refused

    try:
        obj = json.loads(body.decode('utf-8'), object_pairs_hook=unique,
                         parse_constant=invalid_number, parse_float=invalid_number)
    except (ValueError, RecursionError):
        raise Refused from None
    require(isinstance(obj, dict) and type(obj.get('version')) is int and obj['version'] == 2)
    return obj


def result(body):
    obj = envelope(body)
    if obj.get('ok') is True:
        require(obj == json.loads(REPLY))
        return obj['state']
    require(obj.get('ok') is False and set(obj) == {'version', 'ok', 'error'})
    error = obj['error']
    require(isinstance(error, dict) and set(error) == {'code', 'message'})
    require(isinstance(error['message'], str) and error['code'] in ('proposals_denied', 'busy'))
    return error['code']  # Never relay even authenticated peer text.


class TestVectors(unittest.TestCase):
    def test_exact_hex(self):
        self.assertEqual(unhex(b'ab' * 32), b'\xab' * 32)
        for field in (b'AB' * 32, b'a' * 63, b'a' * 65, b'0' * 63 + b'g', b'00 ' * 32):
            with self.assertRaises(Refused):
                unhex(field)

    def test_rfc4231_sha256(self):
        # RFC Editor, RFC 4231 §§4.2–4.8. Only case 5 specifies truncation.
        vectors = [
            (b'\x0b' * 20, b'Hi There',
             'b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7'),
            (b'Jefe', b'what do ya want for nothing?',
             '5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843'),
            (b'\xaa' * 20, b'\xdd' * 50,
             '773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe'),
            (bytes(range(1, 26)), b'\xcd' * 50,
             '82558a389a443c0ea4cc819899f2083a85f0faa3e578f8077a2e3ff46729665b'),
            (b'\x0c' * 20, b'Test With Truncation', 'a3b6167473100ee06e0c796c2955552b'),
            (b'\xaa' * 131, b'Test Using Larger Than Block-Size Key - Hash Key First',
             '60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54'),
            (b'\xaa' * 131, b'This is a test using a larger than block-size key and a '
             b'larger than block-size data. The key needs to be hashed before being '
             b'used by the HMAC algorithm.',
             '9b09ffa71b942fcb27635fbcd5b0e944bfdc63644f0713938a7f51535c3a35e2'),
        ]
        for case, (key, data, expected) in enumerate(vectors, 1):
            with self.subTest(case=case):
                digest = mac(key, data)
                self.assertEqual(len(digest), 32)
                self.assertEqual((digest[:16] if case == 5 else digest).hex(), expected)
                if case == 5:
                    with self.assertRaises(Refused):
                        verify(bytes.fromhex(expected), digest)

    def test_draft_transcript(self):
        # Separate, hand-framed inputs; see T-195-proof-linux.md for derivation.
        key, c, s = bytes(range(32)), bytes(range(32, 64)), bytes(range(64, 96))
        req, rep = '{"x":"é"}'.encode(), b'{"ok": true}'
        self.assertEqual(tag(key, b'S', c, s).hex(),
                         '094d390f55e68d07cd58ae200873c1153b9f069b4662e2e324fe6049bed7f26b')
        self.assertEqual(tag(key, b'C', c, s, req).hex(),
                         '86854ee524fddea4ce9fab41d9b27da2ab92d36d11867c55a9d56f3ce939d4de')
        self.assertEqual(tag(key, b'R', c, s, req, rep).hex(),
                         '1098b178b37b58d99fdbd4049bd595ecb31bd20f1d3fbec286dd72540bdb4ee8')
        for n in (0, 16, 31, 33):
            for args in ((bytes(n), c, s), (key, bytes(n), s), (key, c, bytes(n))):
                with self.assertRaises(Refused):
                    tag(args[0], b'S', *args[1:])


class Wire:
    """One fixed header then one EOF-delimited record in each direction."""
    def __init__(self, sock, deadline):
        self.sock = sock
        self.deadline = deadline
        self.sent = b''
        self.received = b''

    def arm(self):
        remaining = self.deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError
        self.sock.settimeout(remaining)

    def send(self, data, *, final=False):
        require(len(self.sent) + len(data) <= LIMIT)
        self.arm()
        self.sock.sendall(data)
        self.sent += data
        if final:
            self.sock.shutdown(socket.SHUT_WR)

    def read(self, size=None):
        data = bytearray()
        while size is None or len(data) < size:
            self.arm()
            room = LIMIT - len(self.received) - len(data)
            chunk = self.sock.recv(room + 1 if size is None else size - len(data))
            require(len(chunk) <= room)
            if not chunk:
                require(size is None)
                break
            data.extend(chunk)
        self.received += data
        return bytes(data)

    def hello(self):
        raw = self.read(70)
        require(raw.startswith(b'V2 H ') and raw.endswith(b'\n'))
        return unhex(raw[5:-1])

    def proof(self):
        raw = self.read(135)
        require(raw.startswith(b'V2 S ') and raw[69:70] == b' ' and raw.endswith(b'\n'))
        return unhex(raw[5:69]), unhex(raw[70:-1])

    def record(self, role):
        raw = self.read()  # EOF is mandatory even if LF has arrived.
        require(raw.startswith(b'V2 ' + role + b' ') and raw[69:70] == b' ')
        body = raw[70:-1]
        require(body and raw.endswith(b'\n') and b'\n' not in body and b'\r' not in body)
        return unhex(raw[5:69]), body


@dataclass(frozen=True)
class Pair:
    key: bytes
    expires: float
    version: int = 2
    epoch: str = 'E'
    allowed: bool = True

    def check(self, current, now):
        require(self == current and type(self.version) is int and self.version == 2)
        require(len(self.key) == 32 and now < self.expires)


class TestProof(unittest.TestCase):
    def setUp(self):
        self.listener = socket.socket()
        self.addCleanup(self.listener.close)
        self.listener.bind(('127.0.0.1', 0))
        self.listener.listen()
        self.listener.settimeout(3)
        self.pool = ThreadPoolExecutor(1)
        self.addCleanup(self.pool.shutdown)
        self.key = secrets.token_bytes(32)
        self.now = 0  # Simulated session clock, independent of real socket deadlines.
        self.pin = self.local = self.desktop = Pair(self.key, self.now + 1800)
        self.live = self.proposals = self.negotiated = True
        self.dispatched = []

    def connect(self, deadline=None):
        # Only ever connect to the listener allocated by this test.
        sock = socket.socket()
        self.addCleanup(sock.close)
        wire = Wire(sock, deadline if deadline is not None else time.monotonic() + 2)
        wire.arm()
        sock.connect(self.listener.getsockname())
        return wire

    def accept(self, handler):
        sock, _ = self.listener.accept()
        with sock:
            peer = Wire(sock, time.monotonic() + 0.750)
            handler(peer)
            return peer

    def check_access(self):
        self.pin.check(self.local, self.now)
        require(self.live and self.proposals and self.negotiated and self.pin.allowed)
        require(self.pin.epoch == 'E')

    def call(self, request=REQUEST):
        deadline = time.monotonic() + 2
        self.check_access()
        key = self.pin.key
        self.client = wire = self.connect(deadline)
        with wire.sock:
            c = secrets.token_bytes(32)
            wire.send(line(b'H', c))
            s, proof = wire.proof()
            verify(proof, tag(key, b'S', c, s))
            self.check_access()
            wire.send(line(b'C', tag(key, b'C', c, s, request), request), final=True)
            try:
                received, reply = wire.record(b'R')
                verify(received, tag(key, b'R', c, s, request, reply))
                outcome = result(reply)
                self.check_access()
                wire.arm()
                return outcome
            except (Refused, OSError):
                raise OutcomeUnknown from None

    def serve(self, wire, reply=REPLY):
        # The challenge lives only in this handler, called once per accepted socket.
        session = self.desktop
        session.check(self.desktop, self.now)
        c, s = wire.hello(), secrets.token_bytes(32)
        wire.send(proof_line(session.key, c, s))
        received, request = wire.record(b'C')
        verify(received, tag(session.key, b'C', c, s, request))
        command = envelope(request)
        require(command == json.loads(REQUEST) and command['params']['epoch'] == session.epoch)
        session.check(self.desktop, self.now)
        wire.arm()
        if session.allowed:
            self.dispatched.append(command)
        else:
            reply = DENIED
        wire.send(line(b'R', tag(session.key, b'R', c, s, request, reply), reply), final=True)

    def test_round_trip_exact_aggregate_limits_and_no_key(self):
        req, rep = REQUEST.ljust(16243), REPLY.ljust(16178)
        task = self.pool.submit(self.accept, lambda w: self.serve(w, rep))
        self.assertEqual(self.call(req), 'pending')
        client = self.client
        server = task.result()
        self.assertEqual(self.dispatched, [json.loads(REQUEST)])
        self.assertEqual(client.received, server.sent)
        self.assertEqual(server.received, client.sent)
        self.assertRegex(client.sent, rb'\AV2 H [0-9a-f]{64}\nV2 C [0-9a-f]{64} .{16243}\n\Z')
        self.assertRegex(server.sent, rb'\AV2 S [0-9a-f]{64} [0-9a-f]{64}\nV2 R [0-9a-f]{64} .{16178}\n\Z')
        for raw in (client.received, server.received):
            self.assertEqual(len(raw), 16384)
            for secret in (self.key, self.key.hex().encode(), base64.b64encode(self.key)):
                self.assertNotIn(secret, raw)

    def test_recheck_pin_before_connect(self):
        for local in (None, replace(self.pin, key=secrets.token_bytes(32)),
                      replace(self.pin, epoch='new'), replace(self.pin, allowed=False)):
            self.local = local
            with self.assertRaises(Refused):
                self.call()
        for change in (dict(version=1), dict(version=2.0), dict(expires=self.now),
                       dict(key=b'short'), dict(allowed=False), dict(epoch='old')):
            self.local = self.pin = replace(self.desktop, **change)
            with self.assertRaises(Refused):
                self.call()
        self.local = self.pin = self.desktop
        for permission in ('live', 'proposals', 'negotiated'):
            with self.subTest(missing=permission):
                setattr(self, permission, False)
                with self.assertRaises(Refused):
                    self.call()
                setattr(self, permission, True)
        self.listener.setblocking(False)
        with self.assertRaises(BlockingIOError):
            self.listener.accept()

    def test_desktop_denial_is_authenticated_and_redacted(self):
        self.desktop = replace(self.pin, allowed=False)
        task = self.pool.submit(self.accept, self.serve)
        self.assertEqual(self.call(), 'proposals_denied')
        self.assertTrue(task.result().sent.endswith(b' ' + DENIED + b'\n'))
        self.assertEqual(self.dispatched, [])

    def test_bad_hello_closes_silently(self):
        hello = b'V2 H ' + b'ab' * 32 + b'\n'
        for malformed in (hello.replace(b'V2', b'V1'), hello.replace(b'H', b'C'),
                          hello.replace(b'ab', b'AB'), hello.replace(b' H', b'\tH'),
                          hello[:-2] + b'\n', hello[:-1] + b'0', hello[:-1] + b'\r'):
            task = self.pool.submit(self.accept, self.serve)
            wire = self.connect()
            wire.send(malformed, final=True)
            with self.assertRaises(Refused):
                task.result()
            self.assertEqual(wire.read(), b'')
        self.assertEqual(self.dispatched, [])

    def test_orphan_wrong_key_and_replayed_proof_get_only_nonce(self):
        seen = set()
        old_proof = None

        def impostor(wire):
            nonlocal old_proof
            c, s = wire.hello(), secrets.token_bytes(32)
            self.assertNotIn(c, seen)
            seen.add(c)
            proof = proof_line(self.key, c, s)
            if case == 'orphan':
                old_proof = proof
                wire.send(b'', final=True)
            elif case == 'replay':
                wire.send(old_proof)
            elif case == 'wrong key':
                wire.send(proof_line(secrets.token_bytes(32), c, s))
            elif case == 'rotation':
                self.local = replace(self.pin, key=secrets.token_bytes(32))
                wire.send(proof)
            elif case == 'short':
                wire.send(proof[:-2] + b'\n', final=True)
            elif case == 'wrong version':
                wire.send(b'V1' + proof[2:])
            elif case == 'bad separator':
                wire.send(proof[:69] + b'\t' + proof[70:])
            elif case == 'uppercase':
                wire.send(proof[:70] + b'A' + proof[71:])
            else:
                wire.send(line(b'S', bytes(32), proof[70:-1]))
            self.assertEqual(wire.read(), b'')
            self.assertEqual(wire.received, b'V2 H ' + c.hex().encode() + b'\n')
            self.assertNotIn(self.key.hex().encode(), wire.received)

        for case in ('orphan', 'replay', 'wrong key', 'short', 'wrong version',
                     'bad separator', 'uppercase', 'changed nonce', 'rotation'):
            with self.subTest(case=case):
                task = self.pool.submit(self.accept, impostor)
                with self.assertRaises(Refused):
                    self.call()
                task.result()

    def challenge(self, c):
        task = self.pool.submit(self.accept, self.serve)
        wire = self.connect()
        wire.send(line(b'H', c))
        s, proof = wire.proof()
        verify(proof, tag(self.key, b'S', c, s))
        return task, wire, s

    def request_line(self, c, s, body=REQUEST):
        return line(b'C', tag(self.key, b'C', c, s, body), body)

    def test_abandoned_challenge_cannot_move_to_replacement_connection(self):
        c = secrets.token_bytes(32)
        task, first, s = self.challenge(c)
        first.sock.close()
        with self.assertRaises(Refused):
            task.result()
        task, second, fresh = self.challenge(c)  # even with identical client nonce
        self.assertNotEqual(s, fresh)
        second.send(self.request_line(c, s), final=True)
        with self.assertRaises(Refused):
            task.result()
        self.assertEqual(self.dispatched, [])

    def test_expiry_at_dispatch_without_rotation(self):
        self.now = 1799
        c = secrets.token_bytes(32)
        task, wire, s = self.challenge(c)
        self.now = 1800
        wire.send(self.request_line(c, s), final=True)
        with self.assertRaises(Refused):
            task.result()
        self.assertEqual(self.dispatched, [])

    def test_dispatch_rechecks_after_proof(self):
        for change in (dict(allowed=False), dict(epoch='reopened'), dict(version=1),
                       dict(key=secrets.token_bytes(32))):
            self.desktop = self.pin
            c = secrets.token_bytes(32)
            task, wire, s = self.challenge(c)
            self.desktop = replace(self.pin, **change)
            wire.send(self.request_line(c, s), final=True)
            with self.assertRaises(Refused):
                task.result()
        self.assertEqual(self.dispatched, [])

    def test_valid_request_without_write_eof_times_out(self):
        c = secrets.token_bytes(32)
        task, wire, s = self.challenge(c)
        wire.send(self.request_line(c, s))
        with self.assertRaises(TimeoutError):
            task.result()
        self.assertEqual(self.dispatched, [])

    def test_authenticated_reply_without_eof_stays_unknown(self):
        release = Event()

        def hold_open(wire):
            c, s = wire.hello(), secrets.token_bytes(32)
            wire.send(proof_line(self.key, c, s))
            auth, req = wire.record(b'C')
            verify(auth, tag(self.key, b'C', c, s, req))
            wire.send(line(b'R', tag(self.key, b'R', c, s, req, REPLY), REPLY))
            self.assertTrue(release.wait(3))  # No EOF until the client finishes.

        task = self.pool.submit(self.accept, hold_open)
        try:
            with self.assertRaises(OutcomeUnknown) as caught:
                self.call()
            self.assertIsInstance(caught.exception.__context__, TimeoutError)
        finally:
            release.set()
            task.result()

    def test_request_integrity_and_framing(self):
        for case in ('bytes', 'tag', 'reflection', 'wrong epoch', 'extra LF', 'CR',
                     'wrong version', 'float version', 'wrong prefix', 'wrong role',
                     'token', 'duplicate key', 'short tag', 'missing LF', 'tail', 'duplicate', 'over'):
            with self.subTest(case=case):
                c = secrets.token_bytes(32)
                task, wire, s = self.challenge(c)
                body = {
                    'over': REQUEST.ljust(16244),
                    'wrong epoch': REQUEST.replace(b'"E"', b'"F"'),
                    'wrong version': REQUEST.replace(b':2,', b':1,'),
                    'float version': REQUEST.replace(b':2,', b':2.0,'),
                    'token': b'{"token":"dummy",' + REQUEST[1:],
                    'duplicate key': REQUEST.replace(b'"epoch":', b'"epoch":"X","epoch":'),
                    'extra LF': REQUEST + b'\n',
                    'CR': REQUEST + b'\r',
                }.get(case, REQUEST)
                record = self.request_line(c, s, body)
                raw = {
                    'bytes': record[:70] + b' ' + record[70:],
                    'tag': line(b'C', bytes(32), body),
                    'short tag': record[:68] + record[69:],
                    'reflection': line(b'C', tag(self.key, b'S', c, s), body),
                    'wrong prefix': b'V1' + record[2:],
                    'wrong role': b'V2 R' + record[4:],
                    'missing LF': record[:-1], 'tail': record + b' ',
                    'duplicate': record * 2,
                }.get(case, record)
                wire.sock.sendall(raw)  # deliberately bypass sender budget
                wire.sock.shutdown(socket.SHUT_WR)
                with self.assertRaises(Refused):
                    task.result()
                self.assertEqual(wire.read(), b'')
                self.assertEqual(self.dispatched, [])

    def reject_reply(self, case, body):
        def respond(wire):
            c, s = wire.hello(), secrets.token_bytes(32)
            wire.send(proof_line(self.key, c, s))
            auth, req = wire.record(b'C')
            self.assertEqual(req, REQUEST)
            self.assertEqual(auth, tag(self.key, b'C', c, s, req))
            if case == 'different request':
                req += b' '
            record = line(b'R', tag(self.key, b'R', c, s, req, body), body)
            raw = {
                'missing': b'', 'unsigned': body + b'\n',
                'bytes': record[:-1] + b' \n', 'tag': line(b'R', auth, body),
                'wrong prefix': b'V1' + record[2:], 'wrong role': b'V2 C' + record[4:],
                'long tag': record[:69] + b'0' + record[69:],
                'bad separator': record[:69] + b'\t' + record[70:],
                'missing LF': record[:-1], 'tail': record + b'x', 'extra LF': record + b'\n',
            }.get(case, record)
            if case == 'rotated pin':
                self.local = None
            wire.sock.sendall(raw)

        task = self.pool.submit(self.accept, respond)
        with self.assertRaises(OutcomeUnknown):
            self.call()
        task.result()

    def test_reply_integrity_request_binding_and_framing(self):
        for case in ('missing', 'bytes', 'tag', 'different request', 'wrong prefix',
                     'wrong role', 'long tag', 'bad separator', 'missing LF', 'tail', 'extra LF'):
            with self.subTest(case=case):
                self.reject_reply(case, REPLY)
        self.reject_reply('over', REPLY.ljust(16179))
        self.reject_reply('wrong ID', REPLY.replace(b'"I"', b'"J"'))
        self.reject_reply('wrong version', REPLY.replace(b':2,', b':1,'))
        self.reject_reply('wrong type', REPLY.replace(b'true', b'1'))
        self.reject_reply('rotated pin', REPLY)

    def test_invalid_errors_are_unknown_not_denials(self):
        for case in ('unsigned', 'bytes', 'tag', 'different request', 'tail'):
            with self.subTest(case=case):
                self.reject_reply(case, DENIED)
        for invalid in (DENIED.replace(b':2,', b':1,'), DENIED.replace(b'false', b'0'),
                        DENIED.replace(b'proposals_denied', b'unknown'),
                        DENIED.replace(b'"message":', b'"message":0,"message":'),
                        DENIED.replace(b'"synthetic peer text"', b'NaN'),
                        DENIED.replace(b'synthetic', b'\xff'),
                        DENIED[:-1] + b',"token":"dummy"}'):
            self.reject_reply('invalid schema', invalid)


if __name__ == '__main__':
    unittest.main()
