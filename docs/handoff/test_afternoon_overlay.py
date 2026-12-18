"""Exercise the admission envelope; synthetic trees do not constitute a build."""
import unittest
from unittest.mock import patch

import check_091_overlay as overlay


class LocationReview(unittest.TestCase):
    def test_menu_hint_parent_and_identity(self):
        checked = overlay.with_menu_hints(overlay.R4_INPUTS, overlay.MENU_HINTS, overlay.MENU_TREE)
        self.assertEqual(checked['ui-zoom'], overlay.MENU_HINTS)
        for pin, tree in [(overlay.DEVICE_MEMORY, overlay.DEVICE_TREE),
                          (overlay.MENU_HINTS, overlay.DEVICE_TREE)]:
            with self.assertRaises(ValueError):
                overlay.with_menu_hints(overlay.R4_INPUTS, pin, tree)

    def test_actual_rejected_inputs_and_device_binding(self):
        for pin in (overlay.R4_INPUTS['template-location'], overlay.REJECTED_LOCATION):
            tree = overlay.git('rev-parse', pin + '^{tree}').decode().strip()
            with self.assertRaises(ValueError):
                overlay.location_inputs(pin, tree)
        verified = overlay.with_device_memory(overlay.R4_INPUTS, overlay.DEVICE_MEMORY, overlay.DEVICE_TREE)
        self.assertEqual(verified['audio-default'], overlay.DEVICE_MEMORY)
        for commit, tree in [(overlay.DEVICE_MEMORY, '0'*40), ('f'*40, overlay.DEVICE_TREE)]:
            with self.assertRaises(ValueError):
                overlay.with_device_memory(overlay.R4_INPUTS, commit, tree)

    def test_respin_must_address_both_surfaces_and_keep_dependencies(self):
        pin, tree = '1'*40, '2'*40
        entry = 'experimental/rune/src/bin/studio.rs'
        welcome = 'experimental/rune/src/studio/welcome.rs'
        prior = overlay.entries(overlay.REJECTED_LOCATION)
        base = overlay.entries(overlay.R4_INPUTS['template-location'])
        revised = {**prior, entry: b'100644 blob ' + b'a'*40, welcome: b'100644 blob ' + b'b'*40}
        actual_git, actual_entries = overlay.git, overlay.entries

        def git(*args):
            if args[0] == 'cat-file':
                return b'commit\n'
            if args[0] == 'rev-parse':
                return tree.encode()
            if args[0] == 'merge-base':
                return args[1].encode()
            return actual_git(*args)

        def compare(candidate):
            def entries(rev):
                return candidate if rev == pin else actual_entries(rev)
            with patch.object(overlay, 'git', git), patch.object(overlay, 'entries', entries):
                return overlay.location_inputs(pin, tree)

        self.assertEqual(compare(revised)['template-location'], pin)
        for path in (entry, welcome):
            for invalid in (base[path], prior[path], b'120000 blob ' + b'f'*40):
                with self.assertRaises(ValueError):
                    compare({**revised, path: invalid})
        for path in ('experimental/rune/Cargo.lock', 'experimental/rune/Cargo.toml',
                     'experimental/rune/src/studio/session.rs', 'Cargo.lock'):
            with self.assertRaises(ValueError):
                compare({**revised, path: b'100644 blob ' + b'3'*40})
