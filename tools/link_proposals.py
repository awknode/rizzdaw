"""CR-009 client for the proposed MCP launch option. No desktop decision verb."""
from collections import deque
import re
import socket
import time

CAPABILITY = 'clip_gain.v1'
IDENTIFIER = r'[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}'
U64 = (1 << 64) - 1
ERRORS = ('busy', 'timeout', 'unauthorized', 'proposals_denied', 'wrong_epoch', 'read_only',
          'selection_limit', 'unavailable', 'unchanged', 'stale', 'queue_full', 'not_found',
          'id_conflict', 'invalid_request', 'expired')


def valid_id(value):
    return isinstance(value, str) and bool(re.fullmatch(IDENTIFIER, value))


def generation(value):
    return type(value) is int and 0 <= value <= U64


def gain(value, *, existing=False):
    # CR-011 limits new edits. A loaded clip can be quieter than the edit floor.
    floor = -3.4028235e38 if existing else -120
    return value == '-inf' or (type(value) in (int, float) and floor <= value <= 24)


def catalog(bridge):
    uid = {'type': 'string', 'pattern': '^' + IDENTIFIER + '$'}
    level = {'oneOf': [{'type': 'number', 'minimum': -120, 'maximum': 24}, {'const': '-inf'}]}
    page = bridge.object_schema(optional=('snapshot',), snapshot=uid,
                                offset={'type': 'integer', 'minimum': 0, 'maximum': 240, 'multipleOf': 16})
    page.update({'if': {'properties': {'offset': {'const': 0}}},
                 'then': {'not': {'required': ['snapshot']}}, 'else': {'required': ['snapshot']}})
    intent = bridge.object_schema(epoch=uid, operation_id=uid, target=uid, gain_db=level,
                                  expected_generation={'type': 'integer', 'minimum': 0, 'maximum': U64})
    status = bridge.object_schema(epoch=uid, operation_id=uid)
    entries = [('rizz_selection', 'Read selected clip gains. Start at offset 0; include snapshot on later pages.', page),
               ('rizz_propose_gain', 'Suggest absolute dB or -inf for local approval. Use a fresh operation UUID.', intent),
               ('rizz_receipt', 'Check one proposal. Submitted audio does not confirm playback.', status)]
    return {name: dict(name=name, description=text, inputSchema=schema,
                       annotations=dict(readOnlyHint=name != 'rizz_propose_gain', destructiveHint=False,
                                        openWorldHint=False)) for name, text, schema in entries}


def validate(name, args, epoch):
    if not isinstance(args, dict):
        raise ValueError
    if name == 'rizz_selection':
        offset = args.get('offset')
        if type(offset) is not int or not 0 <= offset <= 240 or offset % 16:
            raise ValueError
        if offset == 0 and args.keys() == {'offset'}:
            return 'selection'
        if offset and args.keys() == {'offset', 'snapshot'} and valid_id(args['snapshot']):
            return 'selection'
        raise ValueError
    if args.get('epoch') != epoch or not valid_id(args.get('operation_id')):
        raise ValueError
    if name == 'rizz_receipt' and args.keys() == {'epoch', 'operation_id'}:
        return 'receipt'
    if (name == 'rizz_propose_gain' and args.keys() == {'epoch', 'operation_id', 'target', 'expected_generation', 'gain_db'}
            and valid_id(args['target']) and generation(args['expected_generation']) and gain(args['gain_db'])):
        return 'propose'
    raise ValueError


def selection(response, args):
    items = response['items']
    nxt = response['next_offset']
    snap = response['snapshot']
    if (not generation(response['generation']) or not valid_id(snap) or snap != args.get('snapshot', snap)
            or response['unit'] != 'dB' or response['min'] != -120 or response['max'] != 24
            or response['silence'] != '-inf' or not isinstance(items, list) or len(items) > 16
            or (nxt is not None and (type(nxt) is not int or nxt != args['offset'] + 16 or nxt > 240))):
        raise ValueError
    result = []
    seen = set()
    for item in items:
        if (not isinstance(item, dict) or not valid_id(item['target']) or not valid_id(item['track'])
                or not gain(item['gain_db'], existing=True) or item['target'] in seen):
            raise ValueError
        seen.add(item['target'])
        result.append({key: item[key] for key in ('target', 'track', 'gain_db')})
    return dict(ok=True, epoch=response['epoch'], generation=response['generation'], snapshot=snap,
                unit='dB', min=-120, max=24, silence='-inf', items=result, next_offset=nxt)


def receipt(response, args):
    state = response['state']
    applied = response['applied_generation']
    audio = response['audio']
    if response['operation_id'] != args['operation_id']:
        raise ValueError
    if state == 'applied':
        if not generation(applied) or audio not in ('pending', 'submitted', 'rebuild_failed', 'unconfirmed'):
            raise ValueError
    elif state not in ('pending', 'rejected', 'expired', 'stale') or applied is not None or audio is not None:
        raise ValueError
    return dict(ok=True, epoch=response['epoch'], operation_id=args['operation_id'], state=state,
                applied_generation=applied, audio=audio)


class Channel:
    def __init__(self, bridge, path, pair):
        self.bridge = bridge
        self.path = path
        self.pair = pair
        self.recent = deque()
        self.catalog = {}
        self.epoch = None

    @classmethod
    def open(cls, bridge, path, *, enabled):
        if enabled is not True or not path or not (pair := bridge.pairing(path)):
            return None
        channel = cls(bridge, path, pair)
        try:
            hello = channel.exchange('negotiate')
            if (hello.get('ok') is not True or hello.get('capability') != CAPABILITY
                    or not valid_id(hello.get('epoch')) or bridge.pairing(path) != pair
                    or any(type(hello.get(k)) is not int or hello[k] != n for k, n in
                           [('max_selected', 256), ('page_size', 16), ('review_seconds', 120)])):
                return None
        except (OSError, ValueError, RecursionError):
            return None
        channel.epoch = hello['epoch']
        channel.catalog = catalog(bridge)
        return channel

    def exchange(self, action, params=None):
        message = dict(version=1, token=self.pair['token'], capability=CAPABILITY, action=action)
        if params is not None:
            message['params'] = params
        request = self.bridge.encode(message).encode('utf-8') + b'\n'
        limit = self.bridge.LINK_LIMIT
        if len(request) > limit:
            raise ValueError
        deadline = time.monotonic() + self.bridge.LINK_TIMEOUT
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as peer:
            def arm():
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise TimeoutError
                peer.settimeout(remaining)
            arm()
            peer.connect(('127.0.0.1', self.pair['port']))
            arm()
            peer.sendall(request)
            peer.shutdown(socket.SHUT_WR)
            reply = bytearray()
            while len(reply) <= limit:
                arm()
                chunk = peer.recv(limit + 1 - len(reply))
                if not chunk:
                    if reply.endswith(b'\n') and reply.count(b'\n') == 1:
                        value = self.bridge.link_object(reply)
                        # Check after decoding escapes and normalizing UUID separators.
                        # Error replies go through a closed code list; their
                        # messages are ignored even on permission revocation.
                        if (value.get('ok') is True
                                and self.pair['token'] in self.bridge.encode(value).lower().replace('-', '')):
                            raise ValueError
                        return value
                    break
                reply.extend(chunk)
        raise ValueError

    def call(self, name, args):
        failure = self.bridge.failure
        if not self.epoch or self.bridge.pairing(self.path) != self.pair:
            self.epoch = None
            self.catalog.clear()
            return failure('invalid_pairing', 'Restart with a fresh desktop pairing.')
        try:
            action = validate(name, args, self.epoch)
        except ValueError:
            return failure('invalid_request', 'Check the selection, IDs and requested gain.')
        now = time.monotonic()
        while self.recent and now - self.recent[0] >= 1:
            self.recent.popleft()
        if len(self.recent) >= 16:
            return failure('busy', 'At most 16 proposal-channel calls per second.')
        self.recent.append(now)
        try:
            reply = self.exchange(action, {**args, 'epoch': self.epoch})
            if self.bridge.pairing(self.path) != self.pair:
                self.epoch = None
                self.catalog.clear()
                return failure('invalid_pairing', 'Pairing changed during the request.')
            if reply.get('ok') is False and isinstance(reply.get('error'), dict):
                code = reply['error'].get('code')
                if code in ('unauthorized', 'wrong_epoch', 'proposals_denied', 'expired'):
                    self.epoch = None
                    self.catalog.clear()
                return failure(code if code in ERRORS else 'link_rejected', 'Check the pairing and selection.')
            if (reply.get('ok') is not True or reply.get('capability') != CAPABILITY
                    or reply.get('epoch') != self.epoch):
                raise ValueError
            return selection(reply, args) if action == 'selection' else receipt(reply, args)
        except TimeoutError:
            return failure('timeout', 'Check the operation receipt before retrying.')
        except OSError:
            return failure('link_unavailable', 'Check the desktop and operation receipt.')
        except (KeyError, ValueError, RecursionError):
            return failure('invalid_reply', 'Check the desktop and operation receipt.')
