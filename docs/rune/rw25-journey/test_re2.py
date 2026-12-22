"""Control experiments for the Linux operator harness, without Studio or audio."""
import io
import unittest
from unittest.mock import Mock, patch

import re2


class Reopen(unittest.TestCase):
    def test_receipt_identity(self):
        pin = dict(commit='A', tree='B', parent='C', sha256='digest',
                   features='workspace-experimental,manifold-experimental')
        with patch.object(re2.sp, 'check_output', side_effect=['A B C', ''] * 5), \
                patch.object(re2.os, 'access', return_value=True), \
                patch.object(re2, 'digest', return_value='digest'):
            re2.guard(pin, Mock())
            for bad in [dict(parent='D'), dict(features='default'),
                        dict(features='workspace-experimental'),
                        dict(features=pin['features'] + ',journey-capture')]:
                with self.assertRaises(SystemExit):
                    re2.guard({**pin, **bad}, Mock())

    def confirm(self, statuses, answer='opened\n', ready=True):
        child = Mock(pid=456)
        child.poll.side_effect = statuses
        with patch.object(re2.sys, 'stdin', io.StringIO(answer)), \
                patch.object(re2.select, 'select', return_value=([1] if ready else [], [], [])):
            re2.confirm_live(child, 'opened', 'Control')

    def test_exit_before_prompt(self):
        with self.assertRaisesRegex(SystemExit, 'exited 0 before opened'):
            self.confirm([0])

    def test_exit_without_terminal_input(self):
        with self.assertRaisesRegex(SystemExit, 'exited 0 before opened'):
            self.confirm([None, 0], ready=False)

    def test_exit_during_confirmation(self):
        with self.assertRaisesRegex(SystemExit, 'exited -9 before opened'):
            self.confirm([None, -9])

    def test_stale_answer(self):
        with self.assertRaisesRegex(SystemExit, 'Stopped'):
            self.confirm([None, None], 'exported\n')

    def test_live_confirmation(self):
        self.confirm([None, None])


if __name__ == '__main__':
    unittest.main()
