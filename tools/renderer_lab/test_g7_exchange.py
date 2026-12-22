"""Synthetic evidence controls for the exchange runner; no native execution."""

from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import g7_exchange as exchange
from device_reopen import encode, parse, sha
from test_device_reopen import fixture


def catalog():
    params = [
        dict(
            id=i,
            key=f'param_{i}',
            label=f'Parameter {i}',
            min=-2,
            max=2,
            default=0,
            discrete=False,
            scale=None,
            unit=None,
            smoothingMs=None,
            step=None,
            choices=None,
            automatable=None,
        )
        for i in (0, 1)
    ]
    node = dict(
        typeId='modulated-gain', version='1', displayName='Gain', inputs=[], outputs=[], parameters=params
    )
    return encode(dict(schemaVersion=1, nodes=[node]))


def simulate(binary, mode, folder):
    index = int(binary.name)
    build = bytes([1 + index]) * 32
    if mode == 'write':
        folder.mkdir()
        wire = fixture()
        (folder / 'package.json').write_bytes(wire)
        (folder / 'catalog.json').write_bytes(catalog())
        digest = bytes.fromhex(parse(wire)['control']['sha256'])
        (folder / 'session.bin').write_bytes(b'MFJSSES2' + digest + build + b'test-only')
    saved = (folder / 'session.bin').read_bytes()
    return dict(
        mode=mode,
        build=list(build),
        features=exchange.FEATURES[index],
        version='0.2.38',
        source=exchange.SOURCE,
        revision='git:' + exchange.PIN,
        vm=exchange.VM,
        target='lab',
        rustc='rustc 1.99.1 (fixture)',
        profile='release',
        session_sha256=sha(saved),
    )


class Exchange(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.bins = [self.root / str(i) for i in range(2)]
        for path in self.bins:
            path.write_bytes(path.name.encode())

    def test_both_directions_and_local_review(self):
        out = self.root / 'new'
        with patch.object(exchange, 'invoke', side_effect=simulate) as probe:
            report = exchange.run(*self.bins, out)
        self.assertEqual(report, parse((out / 'report.json').read_bytes()))
        self.assertEqual(
            [(p.name, mode, d.name) for (p, mode, d), _ in probe.call_args_list],
            [
                ('0', 'write', 'default'),
                ('1', 'write', 'scripting'),
                ('0', 'resume', 'default'),
                ('1', 'resume', 'scripting'),
                ('1', 'refuse', 'default'),
                ('0', 'refuse', 'scripting'),
            ],
        )
        for item in report['producers']:
            self.assertEqual(item['inspections']['expanded'], 'review-required')
            self.assertEqual(item['inspections']['revoked'], 'revoked')
        with self.assertRaises(FileExistsError):
            exchange.run(*self.bins, out)

    def test_no_report_for_drift_or_false_refusal(self):
        for index, (mode, field, bad) in enumerate(
            [
                ('write', 'source', '0' * 64),
                ('write', 'features', 'scripting'),
                ('write', 'vm', 'psychoscript-unpinned'),
                ('write', 'build', [0] * 32),
                ('resume', 'revision', 'wrong'),
                ('refuse', 'session_sha256', '0' * 64),
                ('refuse', 'mode', 'resume'),
            ]
        ):

            def changed(binary, action, folder):
                row = simulate(binary, action, folder)
                if action == mode:
                    row[field] = bad
                return row

            out = self.root / f'bad-{index}'
            with self.subTest(field=field), patch.object(exchange, 'invoke', side_effect=changed):
                with self.assertRaises(ValueError):
                    exchange.run(*self.bins, out)
                self.assertFalse((out / 'report.json').exists())

    def test_duplicate_catalog_binding_refused(self):
        doc = parse(catalog())
        doc['nodes'] *= 2
        with self.assertRaises(ValueError):
            exchange.check_panel(encode(doc))


if __name__ == '__main__':
    unittest.main()
