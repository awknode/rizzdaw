"""Exercise Linux checkout and build isolation in a disposable repository."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import build_slot
import retire_tree
import task_tree


class Storage(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.home = Path(temp.name)
        self.source = self.home / 'repo'
        self.source.mkdir()
        self.tasks = self.home / 'rizzdaw-wt'
        self.tasks.mkdir()
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(self.source)
        self.git('init', '-q')
        for name in ['src/code.rs', 'website/index.html', 'examples/large/song.wav',
                     'examples/afterglow/kick.wav', 'examples/night-market/melody.wav']:
            p = Path(name)
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(name)
        self.git('add', '.')
        self.git('-c', 'user.name=Test', '-c', 'user.email=test@example.invalid',
                 'commit', '-qm', 'fixture')

    def git(self, *args):
        return subprocess.check_output(['git', *args], text=True)

    def test_private_checkout(self):
        command = ['task_tree.py', 'T-1000', 'B0', 'HEAD', '--app']
        space = shutil.disk_usage('.')._replace(free=12 * build_slot.GIB)
        with patch('shutil.disk_usage', return_value=space), patch.object(sys, 'argv', command):
            task_tree.main()
        tree = self.tasks / 'T-1000'
        self.assertFalse((tree / 'examples/large/song.wav').exists())
        self.assertTrue((tree / 'examples/afterglow/kick.wav').exists())
        self.assertTrue((tree / 'examples/night-market/melody.wav').exists())
        self.assertFalse((tree / 'website').exists())
        self.assertFalse((tree / 'src/code.rs').samefile('src/code.rs'))
        self.assertEqual(self.git('-C', str(tree), 'status', '--porcelain'), '')
        (tree / 'src/code.rs').write_text('in progress')
        with patch('shutil.disk_usage', return_value=space), patch.object(sys, 'argv', command), \
                patch('sys.stderr'), self.assertRaises(SystemExit):
            task_tree.main()
        self.assertEqual((tree / 'src/code.rs').read_text(), 'in progress')
        self.assertEqual(Path('src/code.rs').read_text(), 'src/code.rs')

    def test_target_cleanup_and_failure_status(self):
        targets = set()
        for code in [0, 17]:
            command = [sys.executable, '-c', 'import os,sys,pathlib; '
                       'd=pathlib.Path(os.environ["CARGO_TARGET_DIR"]); '
                       'assert d.is_dir(); pathlib.Path("where").write_text(str(d)); '
                       f'sys.exit({code})']
            space = shutil.disk_usage('.')._replace(free=12 * build_slot.GIB)
            with patch('shutil.disk_usage', return_value=space):
                self.assertEqual(build_slot.run(command), code)
            target = Path('where').read_text()
            self.assertFalse(Path(target).exists())
            targets.add(target)
        self.assertEqual(len(targets), 2)

    def test_admission_refuses_low_space(self):
        low = shutil.disk_usage('.')._replace(free=build_slot.BUILD + build_slot.RESERVE - 1)
        with patch('shutil.disk_usage', return_value=low):
            with self.assertRaisesRegex(SystemExit, 'deferred'):
                build_slot.run(['must-never-start'])

    def test_workspace_compiler_receives_hyphenated_binary_paths(self):
        wrapper = Path(build_slot.__file__).with_name('cache_registry.sh')
        key = 'CARGO_BIN_EXE_rizzdaw-cli'
        env = dict(os.environ, CARGO_MANIFEST_DIR=str(self.source))
        env[key] = '/private/debug/rizzdaw-cli'
        path = subprocess.check_output([wrapper, sys.executable, '-c',
                                        f'import os;print(os.environ[{key!r}])'],
                                       env=env, text=True)
        self.assertEqual(path.strip(), env[key])

    def test_quick_lane_reserves_a_cpu_and_falls_back_on_low_space(self):
        for free, locks in [(17, ['quick.lock', 'build.lock']), (12, ['build.lock', 'build.lock'])]:
            space = shutil.disk_usage('.')._replace(free=free * build_slot.GIB)
            with patch('shutil.disk_usage', return_value=space), \
                    patch('os.sched_getaffinity', return_value=set(range(4))), \
                    patch('fcntl.flock') as lock, patch('build_slot.supervise') as launch:
                build_slot.run(['--quick', 'small'])
                build_slot.run(['large'])
                self.assertEqual([Path(c.args[0].name).name for c in lock.call_args_list], locks)
                self.assertEqual([c.args[1]['CARGO_BUILD_JOBS'] for c in launch.call_args_list],
                                 ['1', '3'])

    def published(self, state='accepted'):
        self.git('config', 'user.email', 'test@example.invalid')
        self.git('config', 'user.name', 'Test')
        self.git('branch', '-m', 'preview/next-level-nl1')
        ledger = Path('docs/next-level/ledger.md')
        ledger.parent.mkdir(parents=True)
        ledger.write_text(f'| B0 | T-1000 | A | A | {state} | fixture |\n')
        Path('.gitignore').write_text('target/\n')
        self.git('add', '.')
        self.git('commit', '-qm', 'ledger')
        tree = self.tasks / 'T-1000'
        branch = 'task/T-1000-nl-b0'
        self.git('worktree', 'add', '-q', '-b', branch, str(tree))
        remote = str(self.home / 'origin.git')
        self.git('init', '-q', '--bare', remote)
        self.git('remote', 'add', 'origin', remote)
        self.git('push', '-q', 'origin', 'HEAD', branch)
        return tree, self.git('rev-parse', 'HEAD').strip()

    def test_retire_preserves_branch_and_requires_explicit_tip(self):
        tree, tip = self.published()
        retire_tree.retire(tree.name)
        self.assertTrue(tree.exists())
        with self.assertRaisesRegex(ValueError, 'different commit'):
            retire_tree.retire(tree.name, '0' * 40)
        retire_tree.retire(tree.name, tip)
        self.assertFalse(tree.exists())
        self.assertEqual(self.git('rev-parse', 'task/T-1000-nl-b0').strip(), tip)

    def test_keep_unpushed_even_with_stale_tracking_ref(self):
        tree, tip = self.published()
        self.git('-C', str(tree), 'commit', '--allow-empty', '-qm', 'unpublished')
        new = self.git('-C', str(tree), 'rev-parse', 'HEAD').strip()
        self.git('update-ref', 'refs/remotes/origin/task/T-1000-nl-b0', new)
        self.assertNotEqual(tip, new)
        with self.assertRaisesRegex(ValueError, 'live origin'):
            retire_tree.retire(tree.name, new)
        self.assertTrue(tree.exists())

    def test_keep_unaccepted_and_locked(self):
        tree, tip = self.published('review')
        with self.assertRaisesRegex(ValueError, 'not accepted'):
            retire_tree.retire(tree.name, tip)
        self.git('worktree', 'lock', str(tree))
        with self.assertRaisesRegex(ValueError, 'locked'):
            retire_tree.check_local(tree, 'refs/heads/task/T-1000-nl-b0', tip)

    def test_keep_local_files_and_open_checkout(self):
        tree, tip = self.published()
        with (tree / 'src/code.rs').open():
            with self.assertRaisesRegex(ValueError, 'in use'):
                retire_tree.retire(tree.name, tip)
        for name in ['target/take.wav', 'notes', 'src/code.rs']:
            path = tree / name
            path.parent.mkdir(exist_ok=True)
            path.write_text('local')
            with self.assertRaisesRegex(ValueError, 'changes'):
                retire_tree.retire(tree.name, tip)
            self.assertEqual(path.read_text(), 'local')
            path.unlink()
        self.git('-C', str(tree), 'update-index', '--assume-unchanged', 'website/index.html')
        with self.assertRaisesRegex(ValueError, 'index flags'):
            retire_tree.retire(tree.name, tip)


if __name__ == '__main__':
    unittest.main()
