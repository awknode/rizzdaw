"""Export a six-bar Floor score plus one silent tail bar as type 0 MIDI."""
from io import BytesIO
from pathlib import Path
import struct

from forge_lab_midi import chunk, meta


def export(path, score, title):
    """Keep absolute ticks (including leading rests) and use one channel per lane."""
    length, rows = score
    if type(length) is not int or length != 7 * 4 * 960:
        raise ValueError('Expected seven bars at 960 PPQ')
    events = [(0, 0, meta(3, title)),
              (0, 1, b'\xff\x51\x03' + (600_000).to_bytes(3, 'big')),
              (0, 2, b'\xff\x58\x04\x04\x02\x18\x08')]
    previous = 0
    ends = {}
    for row in rows:
        on, off, key, velocity, lane = row
        if not (all(type(n) is int for n in row) and previous <= on < off <= 6 * 4 * 960
                and 0 <= key <= 127 and 1 <= velocity <= 127 and 0 <= lane <= 3
                and ends.get((lane, key), 0) <= on):
            raise ValueError(f'Invalid, unordered or overlapping Floor note: {row}')
        previous = on
        ends[lane, key] = off
        events.extend([(off, 3, bytes([0x80 + lane, key, 0])),
                       (on, 4, bytes([0x90 + lane, key, velocity]))])
    data = struct.pack('>4sIHHH', b'MThd', 6, 0, 1, 960) + chunk(events, length)
    with Path(path).open('xb') as f:
        f.write(data)
    _verify(Path(path).read_bytes(), rows, title)


def _verify(data, rows, title):
    """Read just our explicit-status subset, independent of the writer helpers."""
    stream = BytesIO(data)

    def vlq():
        value = 0
        for _ in range(4):
            byte, = stream.read(1)
            value = (value << 7) | (byte & 127)
            if byte < 128:
                return value
        raise ValueError('Invalid MIDI variable-length quantity')

    if (stream.read(18) != bytes.fromhex('4d546864 00000006 0000 0001 03c0 4d54726b')
            or int.from_bytes(stream.read(4), 'big') != len(data) - 22):
        raise ValueError('Expected one type 0 track at 960 PPQ')
    for kind, expected in [(3, title.encode('ascii')), (81, b'\x09\x27\xc0'), (88, bytes([4, 2, 24, 8]))]:
        if vlq() != 0 or stream.read(2) != bytes([255, kind]) or stream.read(vlq()) != expected:
            raise ValueError('Wrong MIDI title, tempo or meter')
    active = {}
    notes = []
    tick = 0
    while True:
        tick += vlq()
        status, key, velocity = stream.read(3)
        if (status, key, velocity) == (255, 47, 0):
            break
        lane = status & 15
        if 0x90 <= status <= 0x93 and (lane, key) not in active:
            active[lane, key] = tick, velocity
        elif 0x80 <= status <= 0x83 and velocity == 0 and (lane, key) in active:
            on, attack = active.pop((lane, key))
            notes.append((on, tick, key, attack, lane))
        else:
            raise ValueError(f'Unexpected MIDI event at tick {tick}')
    if tick != 26880 or stream.read(1) or active or sorted(notes) != sorted(map(tuple, rows)):
        raise ValueError('Floor MIDI notes or end tick did not round trip')


def self_test():
    from tempfile import TemporaryDirectory
    from unittest import TestCase

    check = TestCase()
    rows = [[0, 960, 60, 100, 0], [0, 720, 64, 91, 0], [0, 1440, 60, 72, 1],
            [960, 1920, 60, 127, 0], [19201, 23040, 43, 1, 2], [22900, 23040, 72, 88, 3]]
    with TemporaryDirectory() as tmp:
        path = Path(tmp) / 'floor.mid'
        export(path, [26880, rows], 'Floor')
        original = path.read_bytes()
        with check.assertRaises(FileExistsError):
            export(path, [26880, rows], 'Replacement')
        check.assertEqual(path.read_bytes(), original)
        export(Path(tmp) / 'late.mid', [26880, rows[-2:]], 'Late cut')
        for bad in (rows[::-1], rows + [[23040, 23041, 42, 88, 0]],
                    [rows[0], rows[0]], [[0, 1, 60, 0, 0]], [[0, 1, 60, 70, 4]]):
            with check.assertRaises(ValueError):
                export(Path(tmp) / 'invalid.mid', [26880, bad], 'Invalid')
        for corrupt in (original.replace(b'\x90\x3c\x64', b'\x90\x3c\x63'),
                        original[:-4] + b'\x01' + original[-3:]):
            with check.assertRaises(ValueError):
                _verify(corrupt, rows, 'Floor')
    print('Floor MIDI self-test passed')


if __name__ == '__main__':
    self_test()
