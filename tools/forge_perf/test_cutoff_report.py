"""Synthetic positive and negative controls for the cutoff report."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

if __package__:
    from .cutoff_report import parse
else:
    from cutoff_report import parse


def log(i):
    rows = []
    for case in ('Stock', 'Cohort', 'Keyed'):
        for dense in ('false', 'true'):
            prefix = f'trial=LocalCutoff({case}) parts=8 dense={dense} cached='
            rows.append(prefix + f'false n=1125 mean_us={4000 if i < 4 else 3800}.00 '
                        'p50=3900.00 p95=4800.00 p99=6000.00 max=9000.00 misses=30 longest=3')
            rows.append(prefix + f'true n=1125 mean_us={3600 + 50*i}.00 '
                        f'p50=3800.00 p95=4560.00 p99=6300.00 max=9000.00 misses={20+i} longest=2')
    return ('warning: unrelated cargo output\nrunning 1 test\n'
            'test forge_live::control_probe::local_cutoff_service_time ... '
            + '\n'.join(rows) + '\nok\n\ntest result: ok. 1 passed; 0 failed; '
            '0 ignored; 0 measured; 316 filtered out; finished in 85.32s\n')


class ReportTests(unittest.TestCase):
    def test_cli(self):
        with tempfile.TemporaryDirectory() as tmp:
            paths = [Path(tmp, f'{i}.log') for i in range(8)]
            for i, path in enumerate(paths):
                path.write_text(log(i), encoding='utf-8')

            def run(files):
                script = Path(__file__).with_name('cutoff_report.py')
                return subprocess.run([sys.executable, '-B', script, *files],
                                      capture_output=True, text=True)

            result = run(paths)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout.count('0.9688 [0.9000, 1.0395]'), 6)
            self.assertIn('|Keyed|true|', result.stdout)
            self.assertIn('|0.9500 [0.9500, 0.9500]|1.0500 [1.0500, 1.0500]|', result.stdout)
            self.assertIn(' '.join(f'30/3→{20+i}/2' for i in range(8)), result.stdout)
            paths[-1].write_text('different preamble\n' + log(0), encoding='utf-8')
            for invalid in (paths, paths[:-1], paths + paths[:1], paths[:1] * 8):
                result = run(invalid)
                self.assertEqual(result.returncode, 2)
                self.assertEqual(result.stdout, '')

    def test_invalid_runs(self):
        text = log(0)
        for old, new in [
            ('running 1 test', 'running 2 tests'), ('service_time', 'other_test'),
            ('1 passed', '0 passed'), ('0 failed', '1 failed'), ('Stock', 'Unknown'),
            ('cached=false', 'cached=true'), ('n=1125', 'n=1124'), ('parts=8', 'parts=2'),
            ('mean_us=4000.00', 'mean_us=NaN'), ('4000.00', '80.00'),
            ('3900.00', '0.00'), ('4800.00', '6100.00'), ('6000.00', '5000.00'),
            ('misses=30', 'misses=1126'), ('longest=3', 'longest=0'),
            ('longest=3', 'longest=31'), ('longest=3', 'longest=3 extra=x'),
        ]:
            with self.subTest(new=new), self.assertRaises(ValueError):
                parse(text.replace(old, new, 1))
        for bad in (text + text, text.split('test result:')[0], text[:-6],
                    text.replace(text.splitlines()[4] + '\n', '')):
            with self.assertRaises(ValueError):
                parse(bad)

    def test_split_prefix_and_deadline_rounding(self):
        text = log(0).replace('... ', '...\n').replace('4800.00', '5333.33')
        self.assertEqual(len(parse(text.replace('\n', '\r\n'))), 12)
        self.assertEqual(len(parse(text.replace('misses=30', 'misses=57'))), 12)

    def test_zero_and_all_misses(self):
        text = log(0).replace('6000.00', '4900.00').replace('9000.00 misses=30 longest=3',
                                                           '5100.00 misses=0 longest=0')
        text = text.replace('3600.00', '5950.00').replace('3800.00', '5600.00')
        text = text.replace('4560.00', '6250.00').replace('misses=20 longest=2',
                                                         'misses=1125 longest=1125')
        self.assertEqual(len(parse(text)), 12)
        with self.assertRaises(ValueError):
            parse(text.replace('longest=1125', 'longest=1124'))


if __name__ == '__main__':
    unittest.main()
