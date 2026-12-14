import runpy
import unittest
from pathlib import Path

check = runpy.run_path(str(Path(__file__).with_name('check-soak.py')))['check']


def fixture():
    return dict(actual=dict(null=False, device='fixture', rate=48000, channels=2,
                            fixed_buffer=256, buffer=256),
                callback_frames=dict(count=112500, bins=[[256, 112500]], min=256, max=256,
                                     overflow=0, skipped=0),
                frames=28800000, elapsed_s=600, service_ns=240000000000,
                counter_deltas=dict(backend_xruns=0, engine_xruns=0, bridge_deadline_misses=0,
                                    missed_plans=0), xrun_count=0, engine_load_percent=40)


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


if __name__ == '__main__':
    unittest.main()
