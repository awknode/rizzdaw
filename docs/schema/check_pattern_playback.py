"""Offline numerical examples for CR-draft-T-295. No engine or host execution."""
from fractions import Fraction
from math import ceil
import unittest

from check_pattern_v2 import SLIDE, encode, read


def base(segment, frame):
    start, length, source, target = segment
    elapsed = min(length, max(0, frame-start))
    return source + (target-source)*Fraction(elapsed, length)


def compile_chain(pattern, rate=48000):
    """Isolated uninterrupted Legato chain, 120 BPM, tick origin zero."""
    notes = sorted(pattern['midi']['notes'], key=lambda n: n['start'])
    segments = []
    for a, b in zip(notes, notes[1:]):
        start = (b['start'] * rate + 960) // 1920
        length = (a['slide']['time_ms'] * rate + 500) // 1000
        source = base(segments[-1], start) if segments else a['key']
        segments.append((start, length, source, b['key']))
    return segments


def curve(note, unit, elapsed, span):
    points = note['pitch' if unit == 'cents' else 'pressure']
    tick = Fraction(elapsed * note['duration'], span)
    prev = points[0]
    for point in points[1:]:
        if tick <= point['tick']:
            t = max(0, tick-prev['tick']) / (point['tick']-prev['tick'])
            return prev[unit] + t * (point[unit]-prev[unit])
        prev = point
    return prev[unit]


def projects(rows, source, target):
    """Final pre-trim rows (parent identity, onset, off); ignore changed keys."""
    ordered = sorted(rows, key=lambda row: row[1])
    ids = [row[0] for row in ordered]
    if ids.count(source) != 1 or ids.count(target) != 1:
        return False
    i = ids.index(source)
    if ids.index(target) != i+1:
        return False
    _, a, end = ordered[i]
    b = ordered[i+1][1]
    return a < b < end and sum(t in (a, b) for _, t, _ in rows) == 2


def events(start, end, blocks):
    # Input triples are absolute song windows [lo, hi) and discontinuity flag.
    result = []
    for lo, hi, jump in blocks:
        left, right = max(start, lo), min(end, hi)
        if left >= right:
            continue
        if left == start or jump:
            result.append(left)
            left += 1
        result.extend(range((left+15)//16*16, right, 16))
    return result


def budget(frames, segments, edges, parameters):
    # edges already includes recurring gate, expression initialization, reset
    # and parameter events across ALL traversals of the block.
    return (edges + 64*ceil(frames/16) + 256 + 33
            + segments*(32+32+64+1+64+parameters))


class Playback(unittest.TestCase):
    def test_slide_and_chase(self):
        p = read(SLIDE)
        segment, = compile_chain(p)
        self.assertEqual(segment, (24000, 9600, 24, 31))
        # Query independently and out of order, including after A is gone.
        for frame, expected in [(31200, 29.25), (24000, 24), (33600, 31),
                                (28800, 27.5), (24001, 24+Fraction(7,9600))]:
            self.assertEqual(base(segment, frame), expected)
        b = p['midi']['notes'][1]
        self.assertEqual(curve(b, 'value', 12000, 48000), 112)
        self.assertEqual(curve(b, 'cents', 9600, 48000), 0)
        self.assertEqual(curve(b, 'cents', 30000, 48000), -25)
        self.assertEqual(curve(b, 'value', 1, 7), 64)
        p['midi']['notes'][0]['slide']['time_ms'] = 5
        self.assertEqual(compile_chain(p, 44100)[0][1], 221)

    def test_interrupted_chain(self):
        p = read(SLIDE)
        notes = p['midi']['notes']
        notes[1]['slide'] = {'time_ms': 200}
        notes.insert(0, dict(start=1248, duration=2100, key=36, velocity=100))
        _, segment = compile_chain(read(encode(p)))
        self.assertEqual(segment, (31200, 9600, 29.25, 36))
        self.assertEqual(base(segment, 36000), 32.625)
        self.assertEqual(base(segment, 40800), 36)

    def test_binding_survives_reorder_not_redirection(self):
        a, b, c = ('A',0,1200), ('B',960,2100), ('C',1080,2000)
        self.assertTrue(projects([b,c,a], 'A','B'))
        self.assertFalse(projects([a,c], 'A','B'))  # rack drops B
        self.assertTrue(projects([a,c], 'A','C'))   # requires explicit retarget
        self.assertFalse(projects([a,b,('C',480,600)], 'A','B'))
        self.assertFalse(projects([a,b,('B',1100,1200)], 'A','B'))
        self.assertFalse(projects([a,b,('C',960,1200)], 'A','B'))
        self.assertFalse(projects([('A',990,1200),b], 'A','B'))  # inverted
        self.assertFalse(projects([('A',0,960),b], 'A','B'))   # shortened
        self.assertTrue(projects([a,b], 'A','B'))  # pruned to unique final pair

    def test_equal_key_pool_selects_parent_not_pitch(self):
        # Ratchet second cell of A and first cell of B, then Arp octaves.
        # Two key-72 choices carry different parents despite identical edges.
        active = [('A',60,240,480), ('B',72,240,480)]
        pool = sorted([(parent, key+octave, on, off) for octave in (0,12)
                       for parent,key,on,off in active], key=lambda row: row[1])
        values = {'A':17, 'B':93}
        self.assertEqual([(k,values[p]) for p,k,_,_ in pool],
                         [(60,17),(72,93),(72,17),(84,93)])

    def test_host_partition_chase_and_error(self):
        expected = [7,16,32,48,64]
        self.assertEqual(events(7,80,[(0,96,False)]), expected)
        self.assertEqual(events(7,80,[(0,16,False),(16,43,False),(43,96,False)]), expected)
        self.assertEqual(events(7,80,[(32,50,True),(35,50,True)]), [32,48,35,48])
        b = read(SLIDE)['midi']['notes'][1]
        for unit in ('cents','value'):
            for span, admitted in [(48000,True),(480,False)]:
                # Measure worst actual hold error in this fixture, excluding off.
                held = curve(b, unit, 0, span)
                worst = 0
                for t in range(span):
                    now = curve(b, unit, t, span)
                    if t % 16 == 0:
                        held = now
                    worst = max(worst, abs(now-held))
                self.assertEqual(worst <= 1, admitted)

    def test_host_reserve(self):
        self.assertEqual(budget(480,1,1694,0), 4096)
        self.assertGreater(budget(480,1,1695,0), 4096)
        self.assertGreater(budget(480,1+ceil(480/16),0,0), 4096)
        self.assertGreater(budget(480,2,0,1024), 4096)


if __name__ == '__main__':
    unittest.main()
