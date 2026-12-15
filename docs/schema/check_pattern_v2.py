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


def read(raw):
    if len(raw.strip(b' \r\n\t')) > LIMIT:
        raise ValueError('oversize pattern')
    p = json.loads(raw.decode('utf8'), object_pairs_hook=unique, parse_int=integer,
                   parse_float=reject, parse_constant=reject)
    SHAPE.validate(p)
    midi = p['midi']
    tone = midi['tone']
    if isinstance(tone, str):
        if tone not in EDITABLE | CLASSIC:
            raise ValueError('unknown preset')
    elif tone['preset'] not in EDITABLE:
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
    return p


def encode(p):
    return json.dumps(p, separators=(',', ':')).encode()


def write_shape(raw):
    p = read(raw)
    if not any(n.keys() & {'slide', 'pitch', 'pressure'} for n in p['midi']['notes']):
        p['version'] = p['midi']['version'] = 1
    return p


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
