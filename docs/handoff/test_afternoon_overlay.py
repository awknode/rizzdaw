"""Isolated Git objects, no branch updates or native acceptance claims."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import check_091_overlay as c


class Convergence(unittest.TestCase):
    def test_reviewed_inputs(self):
        with self.assertRaises(ValueError):
            c.location_inputs(c.REJECTED_LOCATION, 'a36af9da29873e4434c108e76cfeaac420a6d1a1')
        with self.assertRaises(ValueError):
            c.with_device_memory(c.R4_INPUTS, '8c81d2f61dd578a7e347b38b52664d3bb24aef40',
                                 '41f681394f801e9611ebe3bd5e0b8f47f876b5d1')
        with self.assertRaises(ValueError):
            c.with_menu_hints(c.R4_INPUTS, c.MENU_HINTS, c.DEVICE_TREE)
        for pin in c.REJECTED:
            with self.assertRaises(ValueError):
                c.reviewed_welcome(pin, c.git('rev-parse', pin+'^{tree}').decode().strip(),
                                   c.git('rev-parse', pin+':'+c.WELCOME).decode().strip())

    def test_exact_delta(self):
        base = c.REJECTED[-1]
        objects = c.git('rev-parse', '--path-format=absolute', '--git-path', 'objects').decode().strip()
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, {
                'GIT_OBJECT_DIRECTORY': tmp, 'GIT_ALTERNATE_OBJECT_DIRECTORIES': objects,
                'GIT_INDEX_FILE': str(Path(tmp)/'index'), 'GIT_AUTHOR_NAME': 'fixture',
                'GIT_COMMITTER_NAME': 'fixture', 'GIT_AUTHOR_EMAIL': 'local@example.invalid',
                'GIT_COMMITTER_EMAIL': 'local@example.invalid'}):
            def fixture(text, extra=False):
                c.git('read-tree', base)
                blob = c.git('hash-object', '-w', '--stdin', data=text).decode().strip()
                for path in [c.WELCOME] + (['Cargo.toml'] if extra else []):
                    c.git('update-index', '--cacheinfo', '100644', blob, path)
                tree = c.git('write-tree').decode().strip()
                pin = c.git('commit-tree', tree, '-p', base, '-m', 'offline control').decode().strip()
                return pin, tree, blob

            original = c.git('show', base+':'+c.WELCOME)
            with self.assertRaises(ValueError):
                c.reviewed_welcome(*fixture(original + b'// tests only\n'))
            text = b'const TEST_SURFACE: bool = true;\n' + original
            with self.assertRaises(ValueError):
                c.reviewed_welcome(*fixture(text, extra=True))
            pin, tree, blob = fixture(text)
            with self.assertRaises(ValueError):
                c.reviewed_welcome(pin, tree, '0'*40)
            args = [sys.executable, '-B', c.__file__, pin, tree, '--r4-inputs',
                    '--location-successor', c.LOCATION, c.LOCATION_TREE,
                    '--device-memory', c.DEVICE_MEMORY, c.DEVICE_TREE,
                    '--menu-hints', c.MENU_HINTS, c.MENU_TREE,
                    '--welcome-successor', pin, tree, blob]
            result = json.loads(subprocess.check_output(args))
            self.assertTrue(result['passed'])
            self.assertEqual(result['reference_entries'], 2545)
            self.assertTrue(all(result['ancestors'].values()))
            args[3:5] = fixture(text, extra=True)[:2]
            rejected = subprocess.run(args, capture_output=True)
            self.assertEqual(rejected.returncode, 1)
            self.assertEqual(json.loads(rejected.stdout)['mismatches'], ['Cargo.toml'])
