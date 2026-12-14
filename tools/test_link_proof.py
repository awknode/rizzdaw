"""Draft T-195 only: two disposable peers, no bridge imports or pairing files."""
import base64
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, replace
import hmac
import json
import secrets
import socket
import time
import unittest


MAGIC = b'RL2\0'  # Fixture framing, not a negotiated Link format.
LIMIT = 16384
REQUEST = (b'{"version":2,"capability":"clip_gain.v1","action":"receipt",'
           b'"params":{"epoch":"E","operation_id":"I"}}')
REPLY = (b'{"version":2,"ok":true,"capability":"clip_gain.v1","epoch":"E",'
         b'"operation_id":"I","state":"pending","applied_generation":null,"audio":null}')


class Refused(Exception):
    pass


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


class TestVectors(unittest.TestCase):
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

    def record(self):
        raw = self.read()  # EOF is mandatory even if LF has arrived.
        body = raw[32:-1]
        require(body and raw.endswith(b'\n') and b'\n' not in body and b'\r' not in body)
        return raw[:32], body


@dataclass(frozen=True)
class Pair:
    key: bytes
    expires: float
    version: int = 2
    epoch: str = 'E'
    allowed: bool = True

    def check(self, current, now):
        require(self == current and self.version == 2 and len(self.key) == 32)
        require(self.allowed and now < self.expires)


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
        self.dispatched = []

    def connect(self):
        # Only ever connect to the listener allocated by this test.
        sock = socket.socket()
        self.addCleanup(sock.close)
        wire = Wire(sock, time.monotonic() + 2)
        wire.arm()
        sock.connect(self.listener.getsockname())
        return wire

    def accept(self, handler):
        sock, _ = self.listener.accept()
        with sock:
            peer = Wire(sock, time.monotonic() + 0.750)
            handler(peer)
            return peer

    def call(self, request=REQUEST):
        self.pin.check(self.local, self.now)
        key = self.pin.key
        wire = self.connect()
        with wire.sock:
            c = secrets.token_bytes(32)
            wire.send(MAGIC + c)
            proof = wire.read(68)
            require(proof[:4] == MAGIC)
            s = proof[4:36]
            verify(proof[36:], tag(key, b'S', c, s))
            self.pin.check(self.local, self.now)
            wire.send(tag(key, b'C', c, s, request) + request + b'\n', final=True)
            received, reply = wire.record()
            verify(received, tag(key, b'R', c, s, request, reply))
            require(json.loads(reply.decode()) == json.loads(REPLY))
            self.pin.check(self.local, self.now)
            wire.arm()
            return wire

    def serve(self, wire, reply=REPLY):
        # The challenge lives only in this handler, called once per accepted socket.
        session = self.desktop
        session.check(self.desktop, self.now)
        hello = wire.read(36)
        require(hello[:4] == MAGIC)
        c, s = hello[4:], secrets.token_bytes(32)
        wire.send(MAGIC + s + tag(session.key, b'S', c, s))
        received, request = wire.record()
        verify(received, tag(session.key, b'C', c, s, request))
        command = json.loads(request.decode())
        require(command == json.loads(REQUEST) and command['params']['epoch'] == session.epoch)
        session.check(self.desktop, self.now)
        wire.arm()
        self.dispatched.append(command)
        wire.send(tag(session.key, b'R', c, s, request, reply) + reply + b'\n', final=True)

    def test_round_trip_exact_aggregate_limits_and_no_key(self):
        req, rep = REQUEST.ljust(16384 - 69), REPLY.ljust(16384 - 101)
        task = self.pool.submit(self.accept, lambda w: self.serve(w, rep))
        client = self.call(req)
        server = task.result()
        self.assertEqual(self.dispatched, [json.loads(REQUEST)])
        self.assertEqual(client.received, server.sent)
        self.assertEqual(server.received, client.sent)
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
        for change in (dict(version=1), dict(expires=self.now), dict(key=b'short')):
            self.local = self.pin = replace(self.desktop, **change)
            with self.assertRaises(Refused):
                self.call()
        self.listener.setblocking(False)
        with self.assertRaises(BlockingIOError):
            self.listener.accept()

    def test_orphan_wrong_key_and_replayed_proof_get_only_nonce(self):
        seen = set()
        old_proof = None

        def impostor(wire):
            nonlocal old_proof
            hello = wire.read(36)
            self.assertEqual(hello[:4], b'RL2\0')
            c, s = hello[4:], secrets.token_bytes(32)
            self.assertNotIn(c, seen)
            seen.add(c)
            proof = MAGIC + s + tag(self.key, b'S', c, s)
            if case == 'orphan':
                old_proof = proof
                wire.send(b'', final=True)
            elif case == 'replay':
                wire.send(old_proof)
            elif case == 'wrong key':
                wire.send(MAGIC + s + tag(secrets.token_bytes(32), b'S', c, s))
            elif case == 'rotation':
                self.local = replace(self.pin, key=secrets.token_bytes(32))
                wire.send(proof)
            elif case == 'short':
                wire.send(proof[:-1], final=True)
            else:
                wire.send(MAGIC + bytes(32) + proof[36:])
            self.assertEqual(wire.read(), b'')
            self.assertNotIn(self.key, hello)

        for case in ('orphan', 'replay', 'wrong key', 'short', 'changed nonce', 'rotation'):
            with self.subTest(case=case):
                task = self.pool.submit(self.accept, impostor)
                with self.assertRaises(Refused):
                    self.call()
                task.result()

    def challenge(self, c):
        task = self.pool.submit(self.accept, self.serve)
        wire = self.connect()
        wire.send(MAGIC + c)
        proof = wire.read(68)
        s = proof[4:36]
        self.assertEqual(proof, MAGIC + s + tag(self.key, b'S', c, s))
        return task, wire, s

    def test_abandoned_challenge_cannot_move_to_replacement_connection(self):
        c = secrets.token_bytes(32)
        task, first, s = self.challenge(c)
        first.sock.close()
        with self.assertRaises(Refused):
            task.result()
        task, second, fresh = self.challenge(c)  # even with identical client nonce
        self.assertNotEqual(s, fresh)
        second.send(tag(self.key, b'C', c, s, REQUEST) + REQUEST + b'\n', final=True)
        with self.assertRaises(Refused):
            task.result()
        self.assertEqual(self.dispatched, [])

    def test_expiry_at_dispatch_without_rotation(self):
        self.now = 1799
        c = secrets.token_bytes(32)
        task, wire, s = self.challenge(c)
        self.now = 1800
        wire.send(tag(self.key, b'C', c, s, REQUEST) + REQUEST + b'\n', final=True)
        with self.assertRaises(Refused):
            task.result()
        self.assertEqual(self.dispatched, [])

    def test_dispatch_rechecks_after_proof(self):
        for change in (dict(allowed=False), dict(epoch='reopened'),
                       dict(key=secrets.token_bytes(32))):
            self.desktop = self.pin
            c = secrets.token_bytes(32)
            task, wire, s = self.challenge(c)
            self.desktop = replace(self.pin, **change)
            wire.send(tag(self.key, b'C', c, s, REQUEST) + REQUEST + b'\n', final=True)
            with self.assertRaises(Refused):
                task.result()
        self.assertEqual(self.dispatched, [])

    def test_valid_request_without_write_eof_times_out(self):
        c = secrets.token_bytes(32)
        task, wire, s = self.challenge(c)
        wire.send(tag(self.key, b'C', c, s, REQUEST) + REQUEST + b'\n')
        with self.assertRaises(TimeoutError):
            task.result()
        self.assertEqual(self.dispatched, [])

    def test_request_integrity_and_framing(self):
        for case in ('bytes', 'tag', 'reflection', 'wrong epoch', 'extra LF',
                     'missing LF', 'tail', 'duplicate', 'over'):
            with self.subTest(case=case):
                c = secrets.token_bytes(32)
                task, wire, s = self.challenge(c)
                body = {
                    'over': REQUEST.ljust(16384 - 68),
                    'wrong epoch': REQUEST.replace(b'"E"', b'"F"'),
                    'extra LF': REQUEST + b'\n',
                }.get(case, REQUEST)
                auth = tag(self.key, b'C', c, s, body)
                record = auth + body + b'\n'
                raw = {
                    'bytes': auth + b' ' + body + b'\n',
                    'tag': bytes(32) + body + b'\n',
                    'reflection': tag(self.key, b'S', c, s) + body + b'\n',
                    'missing LF': record[:-1], 'tail': record + b' ',
                    'duplicate': record * 2,
                }.get(case, record)
                wire.sock.sendall(raw)  # deliberately bypass sender budget
                wire.sock.shutdown(socket.SHUT_WR)
                with self.assertRaises(Refused):
                    task.result()
                self.assertEqual(self.dispatched, [])

    def test_reply_integrity_request_binding_and_framing(self):
        def respond(wire):
            c, s = wire.read(36)[4:], secrets.token_bytes(32)
            wire.send(MAGIC + s + tag(self.key, b'S', c, s))
            auth, req = wire.record()
            self.assertEqual(req, REQUEST)
            self.assertEqual(auth, tag(self.key, b'C', c, s, req))
            body = REPLY.ljust(16384 - 100) if case == 'over' else REPLY
            if case == 'wrong ID':
                body = body.replace(b'"I"', b'"J"')
            if case == 'different request':
                req += b' '
            signature = tag(self.key, b'R', c, s, req, body)
            record = signature + body + b'\n'
            raw = {
                'bytes': signature + body + b' \n', 'tag': auth + body + b'\n',
                'missing LF': record[:-1], 'tail': record + b'x', 'extra LF': record + b'\n',
            }.get(case, record)
            wire.sock.sendall(raw)

        for case in ('bytes', 'tag', 'different request', 'wrong ID', 'missing LF',
                     'tail', 'extra LF', 'over'):
            with self.subTest(case=case):
                task = self.pool.submit(self.accept, respond)
                with self.assertRaises(Refused):
                    self.call()
                task.result()


if __name__ == '__main__':
    unittest.main()
