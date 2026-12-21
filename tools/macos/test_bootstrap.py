"""Command, policy and evidence checks, with no signing identity or SDK."""
import json
from pathlib import Path
import tempfile
import tomllib
import unittest
from unittest.mock import patch

import bootstrap
import distribute


class Contracts(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_two_targets_without_changing_windows_policy(self):
        rune = self.root / 'experimental/rune'
        rune.mkdir(parents=True)
        windows = 'targets = ["x86_64-pc-windows-msvc"]\n'
        (rune / 'about.toml').write_text(windows)
        (self.root / 'about.toml').write_text('accepted = ["MIT"]\n')
        configs = []

        def generate(*cmd, cwd):
            configs.append(tomllib.loads(cmd[cmd.index('--config') + 1].read_text()))
            cmd[cmd.index('--output-file') + 1].write_text(
                'midir 0.11.2 coremidi 0.9.2 coreaudio-rs 0.14.2 Anomaly Patrick Reisert')

        with patch.object(bootstrap, 'run', generate):
            bootstrap.notices(self.root, self.root, ['arm64', 'x86_64'])
        self.assertEqual(len(configs), 2)
        for config in configs:
            self.assertEqual(config['targets'], ['aarch64-apple-darwin', 'x86_64-apple-darwin'])
        self.assertEqual((rune / 'about.toml').read_text(), windows)

    def test_reject_local_dependency_even_after_valid_system_link(self):
        deps = 'studio:\n\t/usr/lib/libSystem.B.dylib\n\t/opt/homebrew/lib/libuntracked.dylib\n'
        with patch.object(bootstrap.macho, 'inspect', return_value={'architecture': 'arm64'}), \
                patch.object(bootstrap, 'run', return_value=deps), self.assertRaisesRegex(ValueError, 'unbundled'):
            bootstrap.binary(self.root / 'studio', False, 'arm64')

    def test_no_stapling_after_notary_rejection(self):
        def rejected(cmd, stdout, check):
            stdout.write(json.dumps({'status': 'Invalid', 'id': 'synthetic'}).encode())

        with patch.object(distribute.subprocess, 'run', rejected), patch.object(distribute, 'run') as run:
            with self.assertRaisesRegex(ValueError, 'not accepted'):
                distribute.notarize(self.root / 'test.zip', self.root / 'test.app', 'synthetic', self.root / 'result')
            run.assert_not_called()


if __name__ == '__main__':
    unittest.main()
