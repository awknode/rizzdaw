"""Offline K4 draft examples. Takes the extension value, not a project or v1 file."""
from copy import deepcopy
import json
from pathlib import Path
import re
import unittest

from jsonschema import Draft202012Validator, ValidationError


HERE = Path(__file__).resolve().parent
LIMIT = 1 << 20
SCHEMA = json.loads((HERE / 'pattern-v2.schema.json').read_bytes())
Draft202012Validator.check_schema(SCHEMA)
SHAPE = Draft202012Validator(SCHEMA)
SLIDE = (HERE / 'pattern-v2-slide.json').read_bytes()
# Static catalog cross-check for this checkout. Rust must resolve Tone itself.
BANKS = HERE.parents[1] / 'crates/rizz-engine/src/inspire/banks.rs'
EDITABLE = set(re.findall(r'^\s*\("([^"]+)",', BANKS.read_text(encoding='utf8'), re.M))
CLASSIC = {'Silk', 'Prism', 'Hollow'}


def unique(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError('duplicate field')
    return obj


def reject(token):
    raise ValueError('expected integer token')


def integer(token):
    if len(token) > 6 or token == '-0':
        reject(token)
    return int(token)


class UnknownPreset(ValueError):
    pass


def depth(obj):
    if isinstance(obj, dict):
        obj = list(obj.values())
    return 1 + max(map(depth, obj), default=0) if isinstance(obj, list) else 0


def read(raw, *, inner=False):
    if len(raw.strip(b' \r\n\t')) > LIMIT:
        raise ValueError('oversize pattern')
    p = json.loads(raw.decode('utf8'), object_pairs_hook=unique, parse_int=integer,
                   parse_float=reject, parse_constant=reject)
    if inner:
        p = {'version': 2, 'instrument': 'synth', 'midi': p}
    if depth(p) > 16 or len(encode(p)) > LIMIT:
        raise ValueError('wrapper bounds')
    SHAPE.validate(p)
    midi = p['midi']
    tone = midi['tone']
    preset = tone if isinstance(tone, str) else tone['preset']
    if isinstance(tone, dict) and preset in CLASSIC:
        raise ValueError('not an editable preset')
    notes = sorted(midi['notes'], key=lambda n: n['start'])
    for i, n in enumerate(notes):
        end = n['start'] + n['duration']
        if end > midi['bars'] * 3840:
            raise ValueError('past pattern end')
        for name in ('pitch', 'pressure'):
            previous = -1
            for point in n.get(name, []):
                if not previous < point['tick'] <= n['duration']:
                    raise ValueError('invalid local tick')
                previous = point['tick']
        if 'slide' in n:
            if (i and notes[i-1]['start'] == n['start']) or i+1 == len(notes):
                raise ValueError('ambiguous or missing slide')
            target = notes[i+1]['start']
            if not n['start'] < target < end or (i+2 < len(notes) and notes[i+2]['start'] == target):
                raise ValueError('expected one overlapping successor')
    if preset not in EDITABLE | CLASSIC:
        raise UnknownPreset(preset)
    return p


def encode(p):
    return json.dumps(p, separators=(',', ':')).encode()


def write_shape(raw, *, inner=False):
    p = read(raw, inner=inner)
    if not any(n.keys() & {'slide', 'pitch', 'pressure'} for n in p['midi']['notes']):
        p['version'] = p['midi']['version'] = 1
    return p['midi'] if inner else p


def project_token(raw):
    """Model the K4 project decision for one isolated candidate token only."""
    raw = raw.strip(b' \t\r\n')
    if len(raw) > LIMIT:
        raise ValueError('oversize token')
    obj = json.loads(raw.decode(), object_pairs_hook=unique, parse_constant=reject)
    if depth(obj) > 16:
        raise ValueError('depth')
    version = obj.get('version') if isinstance(obj, dict) else None
    if type(version) is int and 3 <= version <= 4294967295:
        return 'opaque', raw
    try:
        return 'editable', encode(write_shape(raw))
    except UnknownPreset:
        return 'opaque', raw


def owner_fields(raw, *, forge):
    """Isolated complete Forge entry or frozen extras; no project DTO here."""
    if len(raw) > (131072 if forge else LIMIT):
        raise ValueError('owner too large')
    obj = json.loads(raw, object_pairs_hook=unique)
    fields = obj['passthrough'] if forge else obj
    if depth(fields) > 32:
        raise ValueError('owner too deep')
    return fields['org.rizzdaw.pattern' if forge else 'org.rizzdaw.freeze']


class Contract(unittest.TestCase):
    def setUp(self):
        self.p = read(SLIDE)
        self.midi = self.p['midi']
        self.a, self.b = self.midi['notes']

    def invalid(self, raw=None):
        with self.assertRaises((ValidationError, ValueError)):
            write_shape(encode(self.p) if raw is None else raw)

    def test_catalog_and_versions(self):
        self.assertEqual(len(EDITABLE), 104)
        self.midi['tone'] = {'preset': 'Nova', 'patch': {'cutoff': 0}}
        self.assertEqual(write_shape(encode(self.p)), self.p)
        for tone in ['Unknown', {'preset':'Silk', 'patch':{}}, {'preset':'Nova', 'patch':{'cutoff':101}}]:
            self.midi['tone'] = tone
            self.invalid()
        for outer, inner in [(1, 2), (2, 1), (2, 3), (3, 3), (1, 1)]:
            p = read(SLIDE)
            p['version'], p['midi']['version'] = outer, inner
            self.invalid(encode(p))

    def test_downgrade_only_after_validation(self):
        del self.a['slide'], self.b['pitch'], self.b['pressure']
        self.midi['notes'].reverse()
        expected = deepcopy(self.p)
        expected['version'] = expected['midi']['version'] = 1
        self.assertEqual(write_shape(encode(self.p)), expected)
        self.b['pitch'] = [{'tick':0, 'cents':0}]
        self.assertEqual(write_shape(encode(self.p)), self.p)
        for bad in [[], None, [{'tick':0, 'cents':0, 'future':1}]]:
            self.b['pitch'] = bad
            self.invalid()
        del self.b['pitch']
        self.b['future'] = 42
        self.invalid()

    def test_wire(self):
        compact = encode(self.p)
        for token in [b'-0', b'2.0', b'2e0', b'1e9999', b'NaN', b'Infinity', b'9'*1000, b'true']:
            self.invalid(compact.replace(b'"version":2', b'"version":'+token, 1))
        for key in [b'version', b'midi', b'notes', b'time_ms', b'cents', b'value']:
            field = b'"'+key+b'":'
            duplicate = b'"\\u%04x'%key[0]+key[1:]+b'":null,'
            self.invalid(compact.replace(field, duplicate+field, 1))
        exact = b'{' + b' '*(LIMIT-len(compact)) + compact[1:]
        self.assertEqual(read(exact), self.p)
        self.invalid(b'{ ' + exact[1:])

    def test_points(self):
        for field, unit, low, high in [('pitch','cents',-2400,2400), ('pressure','value',0,127)]:
            self.b[field] = [{'tick':i*128, unit:low if i%2 else high} for i in range(16)]
        self.assertEqual(read(encode(self.p)), self.p)
        for field, unit, lo, hi in [('pitch','cents',-2400,2400), ('pressure','value',0,127)]:
            original = self.b[field]
            self.b[field] = original[:1]+[{'tick':1, unit:lo}]+original[1:]
            self.invalid()
            for bad in [{'tick':0}, {'tick':-1}, {'tick':1921}, {unit:lo-1}, {unit:hi+1}]:
                self.b[field] = deepcopy(original)
                self.b[field][1].update(bad)
                self.invalid()
            self.b[field] = original

    def test_inner_preserves_partial_tone_and_zero_pressure(self):
        del self.a['slide'], self.b['pitch']
        self.b['pressure'] = [{'tick':0, 'value':0}]
        self.assertEqual(write_shape(encode(self.midi), inner=True), self.midi)
        del self.b['pressure']
        for patch in [{}, {'cutoff':0}]:
            self.midi['tone'] = {'preset':'Nova', 'patch':patch}
            expected = dict(self.midi, version=1)
            self.assertEqual(write_shape(encode(self.midi), inner=True), expected)
            self.assertEqual(write_shape(encode(self.p))['midi'], expected)
            self.invalid(encode(self.midi))

    def test_opaque_only_after_wire_checks(self):
        self.midi['tone'] = 'Unknown'
        raw = json.dumps(self.p, indent=3).encode()
        future = b'{"version":3, "new" : ' + b'['*15 + b'0.125' + b']'*15 + b'}'
        for token in [raw, future]:
            self.assertEqual(project_token(token), ('opaque', token))
            self.invalid(token)
        self.a['extra'] = True
        for bad in [encode(self.p), future.replace(b'0.125', b'[0]'),
                    future.replace(b'"version"', b'"v\\u0065rsion":4,"version"'),
                    b'{"version":4294967296}', b'{"version":3.0}']:
            with self.assertRaises((ValueError, ValidationError)):
                project_token(bad)

    def test_dangling_descending_and_numeric_booleans(self):
        self.midi['notes'] = [self.a]
        self.invalid()
        self.midi['notes'] = [self.b, self.a]
        self.assertEqual(write_shape(encode(self.p)), self.p)
        self.b['pressure'].reverse()
        self.invalid()
        self.b['pressure'].reverse()
        for obj, key in [(self.a,'key'), (self.b,'velocity'), (self.b['pitch'][0],'tick'),
                         (self.b['pitch'][1],'cents'), (self.b['pressure'][0],'value')]:
            old, obj[key] = obj[key], True
            self.invalid()
            obj[key] = old

    def test_owner_spans(self):
        # Isolated raw owner examples, not a substitute for project admission.
        for field in [b'id', b'project', b'tracks', b'clips', b'passthrough',
                      b'org.rizzdaw.freeze', b'org.rizzdaw.pattern', b'org.rizzdaw.forge-score']:
            escaped = b'\\u%04x'%field[0] + field[1:]
            raw = b'{"'+field+b'":null,"'+escaped+b'":'+SLIDE+b'}'
            with self.assertRaisesRegex(ValueError, 'duplicate field'):
                json.loads(raw, object_pairs_hook=unique)
        for prefix, suffix, cap in [
            (b'{"vendor":"', b'","org.rizzdaw.freeze":'+SLIDE+b'}', LIMIT),
            (b'{"passthrough":{"vendor":"', b'","org.rizzdaw.pattern":'+SLIDE+b'}}', 131072),
        ]:
            room = cap - len(prefix) - len(suffix)
            forge = prefix.startswith(b'{"passthrough"')
            self.assertEqual(owner_fields(prefix+b'x'*room+suffix, forge=forge), self.p)
            with self.assertRaisesRegex(ValueError, 'owner too large'):
                owner_fields(prefix+b'x'*(room+1)+suffix, forge=forge)

    def test_slide(self):
        self.midi['notes'].reverse()
        for ms in [1, 2000]:
            self.a['slide']['time_ms'] = ms
            self.assertEqual(read(encode(self.p)), self.p)
        for ms in [0, 2001, False]:
            self.a['slide']['time_ms'] = ms
            self.invalid()
        self.a['slide']['time_ms'] = 200
        for start in [0, 1200, 1300]:
            self.b['start'] = start
            self.invalid()
        self.b['start'] = 960
        for note in [self.a, self.b]:
            self.midi['notes'].append(dict(note, key=48))
            self.invalid()
            self.midi['notes'].pop()

    def test_limits(self):
        self.midi['bars'] = 64
        note = dict(start=245759, duration=1, key=127, velocity=1)
        self.midi['notes'] = [note]*4096
        self.assertEqual(write_shape(encode(self.p))['version'], 1)
        self.midi['notes'].append(note)
        self.invalid()
        self.midi['notes'] = [dict(note, duration=2)]
        self.invalid()
        self.midi['notes'] = []
        self.assertEqual(write_shape(encode(self.p))['version'], 1)


if __name__ == '__main__':
    unittest.main()
