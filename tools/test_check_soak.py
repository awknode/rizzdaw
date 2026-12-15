import math
import runpy
import unittest
from pathlib import Path

soak = runpy.run_path(str(Path(__file__).with_name('check-soak.py')))
check = soak['check']
evaluate = soak['evaluate']
MB = 1024 * 1024


def samples(step_bytes=0, base=64 * MB):
    return [dict(elapsed_ms=i * 10000, memory_bytes=base + i * step_bytes,
                 handles=20 + i % 3) for i in range(61)]


def fixture(step_bytes=0):
    return dict(actual=dict(null=False, device='fixture', rate=48000, channels=2,
                            fixed_buffer=256, buffer=256),
                callback_frames=dict(count=112500, bins=[[256, 112500]], min=256, max=256,
                                     overflow=0, skipped=0),
                frames=28800000, elapsed_s=600, service_ns=240000000000,
                counter_deltas=dict(backend_xruns=0, engine_xruns=0, bridge_deadline_misses=0,
                                    missed_plans=0), xrun_count=0, engine_load_percent=40,
                process_metrics=dict(platform='linux', memory_metric='rss',
                                     handle_metric='open_fds', interval_ms=10000,
                                     samples=samples(step_bytes)))


class Soak(unittest.TestCase):
    def test_boundaries(self):
        self.assertEqual(check(fixture()), [])
        for key, value in [('elapsed_s', 599.999), ('frames', 28799744),
                           ('service_ns', 240000000001), ('engine_load_percent', 3.4)]:
            case = fixture()
            case[key] = value
            self.assertTrue(check(case), key)

    def test_last_period_and_aggregate_do_not_prove_success(self):
        for group, key, value in [('actual', 'null', True), ('callback_frames', 'skipped', 1),
                                  ('callback_frames', 'bins', [[128, 1], [384, 1], [256, 112498]]),
                                  ('counter_deltas', 'bridge_deadline_misses', 1)]:
            case = fixture()
            case[group][key] = value
            self.assertTrue(check(case), key)

    def test_missing_or_invalid_values(self):
        case = fixture()
        case['elapsed_s'] = float('nan')
        with self.assertRaises(ValueError):
            check(case)
        with self.assertRaises(KeyError):
            check({})

    def test_process_metric_fields_required(self):
        for key in ('process_metrics',):
            case = fixture()
            del case[key]
            with self.assertRaises(KeyError):
                check(case)
        for key in ('platform', 'memory_metric', 'handle_metric', 'interval_ms', 'samples'):
            case = fixture()
            del case['process_metrics'][key]
            with self.assertRaises(KeyError):
                check(case)
        for key in ('elapsed_ms', 'memory_bytes', 'handles'):
            case = fixture()
            del case['process_metrics']['samples'][3][key]
            with self.assertRaises(KeyError):
                check(case)
        for platform, memory, handles in [('linux', 'PrivateUsage', 'process_handles'),
                                          ('windows', 'rss', 'open_fds'),
                                          ('windows', 'PrivateUsage', 'open_fds'),
                                          ('other', 'rss', 'open_fds')]:
            case = fixture()
            case['process_metrics'].update(platform=platform, memory_metric=memory,
                                           handle_metric=handles)
            self.assertTrue(check(case), platform)
        for memory in ('PrivateUsage', 'PagefileUsage'):
            case = fixture()
            case['process_metrics'].update(platform='windows', memory_metric=memory,
                                           handle_metric='process_handles')
            self.assertEqual(check(case), [])

    def test_ten_second_sample_cadence(self):
        self.assertEqual(check(fixture()), [])
        for mutate in (
            lambda s: s.__setitem__(slice(None), [
                dict(x, elapsed_ms=i * 5000) for i, x in enumerate(s)]),
            lambda s: s.__setitem__(slice(None), [
                dict(x, elapsed_ms=i * 20000) for i, x in enumerate(s)]),
            lambda s: s[30].__setitem__('elapsed_ms', 290000),
            lambda s: s.pop(),
            lambda s: s.insert(0, dict(s[0], elapsed_ms=2000)),
        ):
            case = fixture()
            mutate(case['process_metrics']['samples'])
            self.assertTrue(check(case))

    def test_nan_rejection(self):
        for key in ('elapsed_ms', 'memory_bytes', 'handles'):
            for value in (float('nan'), float('inf'), float('-inf'), -1, 1.5, True, False):
                case = fixture()
                case['process_metrics']['samples'][5][key] = value
                with self.assertRaises(ValueError, msg=(key, value)):
                    check(case)

    def test_explicit_zero_and_known_nonzero_slope(self):
        flat = fixture(0)
        self.assertEqual(check(flat), [])
        self.assertEqual(evaluate(flat)['memory_slope_mb_per_hour'], 0.0)
        zero = fixture()
        for sample in zero['process_metrics']['samples']:
            sample.update(memory_bytes=0, handles=0)
        self.assertEqual(check(zero), [])
        self.assertEqual(evaluate(zero)['memory_slope_mb_per_hour'], 0.0)
        rising = fixture(MB)
        self.assertEqual(check(rising), [])
        self.assertAlmostEqual(evaluate(rising)['memory_slope_mb_per_hour'], 360.0, places=9)
        case = fixture()
        case['actual']['null'] = True
        result = evaluate(case)
        self.assertFalse(result['numeric_gate'])
        self.assertIn('physical device required', result['reasons'])
        self.assertEqual(result['memory_slope_mb_per_hour'], 0.0)


if __name__ == '__main__':
    unittest.main()
