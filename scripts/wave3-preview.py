"""Create a new disposable Wave 3 test worktree from the reviewed task diffs."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
BASE = 'a728ee8'
PATCHES = [
    (BASE, '2838e14'),  # T-33
    (BASE, '2ebb6c9'),  # T-32
    (BASE, 'e748a3e'),  # T-35
    (BASE, 'b14d507'),  # T-36
    (BASE, '378a989'),  # notices
    (BASE, '6c63773'),  # T-37
    ('21e6632', '4d5efff'),  # T-40
    (BASE, 'b9275ae'),  # T-38
    ('21e6632', '62acff6'),  # T-39
    ('e49d6f3', '9b73ad7'),  # T-42
    ('8c5bd29', '2d9c31f'),  # T-43
    ('8c5bd29', 'e2fd482'),  # T-41
]
EXPECTED_TREE = 'cd5471357c04d0937ebe0fd4ac956d02d852e48b'


def assemble(index):
    # Binary-safe patch application in a private index. Never touch a builder's
    # staging area, even if a prerequisite is missing or a patch conflicts.
    def git(*args, data=None):
        return subprocess.check_output(
            ['git', *args], cwd=ROOT, input=data, env=dict(os.environ, GIT_INDEX_FILE=str(index))
        )

    git('read-tree', BASE)
    for base, tip in PATCHES:
        diff = git('diff', '--no-ext-diff', '--no-textconv', '--binary', '--full-index',
                   '--src-prefix=a/', '--dst-prefix=b/', base, tip, '--')
        git('apply', '--cached', '--whitespace=nowarn', '-', data=diff)
    tree = git('write-tree').decode().strip()
    if tree != EXPECTED_TREE:
        raise SystemExit(f'Unexpected preview tree: {tree}')
    return tree


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('destination', type=Path, help='new worktree directory')
    dest = parser.parse_args().destination.absolute()
    if dest.exists() or dest.is_symlink():
        raise SystemExit(f'Destination already exists: {dest}')
    with tempfile.TemporaryDirectory() as temp:
        tree = assemble(Path(temp) / 'index')
    subprocess.run(['git', 'worktree', 'add', '--detach', str(dest), BASE], cwd=ROOT, check=True)
    subprocess.run(['git', 'restore', '--worktree', '--source=' + tree, '--', '.'],
                   cwd=dest, check=True)
    print(f'Wave 3 at {dest} (tree {tree}). The task overlays are intentionally uncommitted.')


if __name__ == '__main__':
    main()
