"""Synthetic J2 scoring regressions. No executable, model or audio files needed."""
from copy import deepcopy
import io
import math
import struct
import unittest

import check_j2 as j2


PACK = j2.load((j2.HERE / 'style.json').read_bytes())
SOURCES = {t['role']: t['source'] for t in PACK['tracks']}
RATES = [s['rate'] for s in SOURCES['bass']['forge']['set']['lfo1.pattern']['steps']]
HZ = {'1/4': 140/60, '1/8': 280/60, '1/8T': 7, '1/16': 560/60}
KICK_STEPS = [2, 6, 18, 27, 34, 38, 44, 50, 60]
PHRASES = [['1/4']*4, ['1/8']*4, ['1/8T']*4, ['1/16']*4,
           ['1/8T', '1/16']*2, ['1/16', '1/8T']*2]


def reports(first=25):
    last, start, end = {25: (40, 1974857, 3291429), 57: (64, 4608000, 5266286)}[first]
    grid = [round((bar * 16 + i) * 720000 / 140) for bar in range(first-1, last, 4)
            for i in KICK_STEPS]
    master = dict(version=1, tap='master', track=None, grid_bpm=140, sample_rate_hz=48000,
                  start_sample=start, end_sample=end, per_bar=[], per_beat=[],
                  summary=dict(tempo_bpm=139.5, integrated_lufs=-11, sub_correlation_ratio=.95,
                               true_peak_estimate_dbtp=-1, clipped_samples=0),
                  kicks=[dict(at_sample=t, dip_db=None) for t in grid])
    for b in range(first, last + 1):
        # Only a uniform bar gets a usable bar reading. The opposite scope
        # deliberately disagrees, including on the first bar of Drop 2.
        phrase = PHRASES[(b - 1) % 6]
        uniform = len(set(phrase)) == 1
        master['per_bar'].append(dict(bar=b, snare_on_three=True,
                                      journey=dict(division=phrase[0], rate_hz=HZ[phrase[0]]) if uniform else None))
        for beat, rate in enumerate(phrase, 1):
            reading = dict(division=rate, rate_hz=HZ[rate]) if not uniform else None
            master['per_beat'].append(dict(bar=b, beat=beat, journey=reading))
    bass = deepcopy(master)
    bass.update(tap='track_post_fader', track='bass', summary={})
    for k in bass['kicks']:
        k['dip_db'] = 3
    for row in bass['per_bar']:
        row['snare_on_three'] = False
    return first, last, master, bass, RATES, grid


class Score(unittest.TestCase):
    def test_sounding_sub_rejects_wrong_register_silence_and_stereo(self):
        def tone(hz, stereo=1):
            samples = (.1 * math.sin(2 * math.pi * hz * i / 48000) for i in range(24000))
            return b''.join(struct.pack('<ff', x, stereo * x) for x in samples)

        self.assertAlmostEqual(j2.sub_frequency(tone(65.406), 36), 65.406, places=3)
        self.assertAlmostEqual(j2.sub_frequency(tone(69.296), 37), 69.296, places=3)
        for bad in (tone(87.307), tone(0), tone(65.406, -1), tone(65.406)[:-8]):
            with self.assertRaises(ValueError):
                j2.sub_frequency(bad, 36)

    def test_roll_interior_accents_expression_and_rest(self):
        racks = [deepcopy(SOURCES['perc']['rack']) for _ in range(2)]
        early, late = [r['pads'][0] for r in racks]
        early.update(steps=[48] + [0]*7 + [48] + [0]*7,
                     extra=[[58, 0, 0, 0, 0, 0, 0, 0]*2, [69, 0, 0, 0]*4, [80, 0, 0, 0]*4])
        late.update(steps=[91, 0]*8, extra=[[102, 0]*8, [113]*16, [124]*13 + [0]*3],
                    expression=[{}, {}, {}, dict(ratchets=[2]*13 + [1]*3)])
        j2.validate_roll(racks)
        for row, step in [(early['extra'][1], 4), (late['steps'], 0), (late['extra'][2], 15),
                          (late['expression'][3]['ratchets'], 12)]:
            saved, row[step] = row[step], 1
            with self.assertRaises(ValueError):
                j2.validate_roll(racks)
            row[step] = saved
        early['expression'] = [{}, dict(probability=[70]*16), {}, {}]
        with self.assertRaises(ValueError):
            j2.validate_roll(racks)

    def test_two_ranges_and_oracle(self):
        self.assertEqual(RATES, [rate for phrase in PHRASES for rate in phrase])
        results = [j2.score(*reports(first)) for first in (25, 57)]
        self.assertTrue(all(r['passed'] for r in results))
        self.assertEqual([row['bar'] for r in results for row in r['journey'] if row['scope'] == 'bar'],
                         [25, 26, 27, 28, 31, 32, 33, 34, 37, 38, 39, 40, 57, 58, 61, 62, 63, 64])
        self.assertEqual([r['matched_kicks'] for r in results], [36, 18])
        self.assertEqual(j2.pooled(results)['rate_bars'], 24)

    def test_every_changing_beat_and_uniform_bar(self):
        args = reports(57)
        bass = args[3]
        bass['per_bar'][0]['journey']['rate_hz'] = 7.21
        self.assertTrue(j2.score(*args)['passed'])
        bass['per_bar'][0]['journey']['rate_hz'] = 7.211
        bass['per_beat'][11].update(journey={'division':'none', 'rate_hz':None},
                                   wobble={'division':'1/4', 'rate_hz':140/60})
        result = j2.score(*args)
        self.assertEqual(result['rate_bars'], 6)
        self.assertTrue(result['passed'])
        del bass['per_beat'][12]['journey']
        self.assertFalse(j2.score(*args)['checks']['rate'])

    def test_master_thresholds(self):
        args = reports()
        master = args[2]
        master['summary'].update(tempo_bpm=140.5, integrated_lufs=-7)
        master['per_bar'][0]['snare_on_three'] = False
        self.assertTrue(j2.score(*args)['passed'])
        master['per_bar'][1]['snare_on_three'] = False
        master['summary'].update(tempo_bpm=140.501, integrated_lufs=-6.99, sub_correlation_ratio=.949,
                                 true_peak_estimate_dbtp=-.999, clipped_samples=False)
        checks = j2.score(*args)['checks']
        self.assertEqual({k for k, ok in checks.items() if not ok},
                         {'tempo', 'snare', 'mono', 'loudness', 'estimated_peak', 'clean'})
        for k in master['summary']:
            master['summary'][k] = None
        self.assertFalse(j2.score(*args)['passed'])

    def test_bad_capture(self):
        for field, bad in [('tap', 'master'), ('track','sub'), ('version',True), ('grid_bpm',139),
                           ('sample_rate_hz',44100), ('start_sample',0), ('end_sample',3291430)]:
            args = reports()
            args[3][field] = bad
            with self.assertRaises(ValueError, msg=field):
                j2.score(*args)
        args = reports()
        args[2]['per_bar'][0]['snare_on_three'] = 1
        with self.assertRaises(ValueError):
            j2.score(*args)

    def test_every_kick(self):
        args = reports()
        hits = args[3]['kicks']
        for dip in (None, 2.999, True):
            hits[0]['dip_db'] = dip
            self.assertFalse(j2.score(*args)['checks']['dip'])
        hits.pop(0)
        result = j2.score(*args)
        self.assertFalse(result['passed'])
        self.assertIsNone(result['kicks'][0]['detected_sample'])
        self.assertEqual(result['matched_kicks'], 35)
        args = reports()
        for tap in args[2:4]:
            tap['kicks'].insert(0, dict(at_sample=1974858, dip_db=None))
        result = j2.score(*args)
        self.assertFalse(result['checks']['dip'])
        self.assertEqual(result['unmatched_detections'][0]['at_sample'], 1974858)
        args = reports()
        for tap in args[2:4]:
            tap['kicks'][0]['at_sample'] += 1440
        self.assertTrue(j2.score(*args)['passed'])
        for tap in args[2:4]:
            tap['kicks'][0]['at_sample'] += 1
        self.assertFalse(j2.score(*args)['checks']['kick_coverage'])

    def test_current_rack_and_expression_guard(self):
        rack = deepcopy(SOURCES['kick']['rack'])
        self.assertEqual(j2.kick_steps(rack), KICK_STEPS)
        rack['pads'][0]['mute'] = True
        with self.assertRaises(ValueError):
            j2.kick_steps(rack)

    def test_pcm_geometry_without_payload(self):
        n = 5266286 * 6
        for channels in (2, 1):
            fmt = struct.pack('<HHIIHH', 1, channels, 48000, 288000, 6, 24)
            header = struct.pack('<4sI8sI', b'RIFF', n+36, b'WAVEfmt ', 16) + fmt + struct.pack('<4sI', b'data', n)
            if channels == 2:
                self.assertEqual(j2.pcm_offset(io.BytesIO(header), n+44), 44)
            else:
                with self.assertRaises(ValueError):
                    j2.pcm_offset(io.BytesIO(header), n+44)


if __name__ == '__main__':
    unittest.main()
