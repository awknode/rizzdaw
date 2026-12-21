"""Produce the release inventory from `git ls-remote --heads origin` on stdin.

Read only Git objects. Never use local worktree state or dates to infer inclusion.
Run from a complete repository with the snapshot objects fetched, without --depth.
"""
import csv
from pathlib import Path
import subprocess
import sys

FROZEN = '251cba2fcef174b59c52d2cba01e2ea59245409e'
MUSIC = '05c1b29b8f28283f3b5de97799b96e2beb0df102'
COMPOSED = '0bfa26bd33f5b6add90d1001e69c6caf3b3cabc4'
HERE = Path(__file__).parent


def git(*args, data=None):
    return subprocess.check_output(['git', *args], input=data, text=True).strip()


def history(tip):
    return set(git('rev-list', tip).splitlines())


def write(filename, rows):
    with (HERE / filename).open('w', newline='', encoding='utf-8') as file:
        csv.writer(file, lineterminator='\n').writerows(rows)
    print(filename, len(rows) - 1)


def main():
    refs = {}
    for line in sys.stdin:
        sha, ref = line.split()
        if not ref.startswith('refs/heads/') or ref in refs:
            raise ValueError(ref)
        refs[ref] = sha
    assert refs['refs/heads/task/092-integration'] == COMPOSED
    assert refs['refs/heads/task/rune-r8-integration'] == MUSIC
    legacy, music, merged = map(history, (FROZEN, MUSIC, COMPOSED))
    assert legacy <= merged and music <= merged
    commits = {}
    for row in git('log', '--format=%H%x09%T%x09%ct%x09%s', '--stdin',
                   data=''.join(h+'\n' for h in sorted(set(refs.values())))).splitlines():
        sha, tree, stamp, title = row.split('\t', 3)
        commits[sha] = tree, int(stamp), title
    cutoff = commits[FROZEN][1]
    heads = [('branch', 'commit', 'tree', 'in_091', 'in_R8', 'in_composition', 'newer_tip')]
    for ref, sha in sorted(refs.items()):
        tree, stamp, _ = commits[sha]
        heads.append((ref[11:], sha, tree, sha in legacy, sha in music, sha in merged, stamp > cutoff))
    write('branches.csv', heads)
    rows = [('commit', 'tree', 'unix_time', 'in_R8', 'in_composition', 'subject')]
    for sha, (tree, stamp, title) in sorted(commits.items(), key=lambda x: (x[1][1], x[0])):
        # Include the complete R8 divergence even if a correction predates C1.
        if sha not in legacy and (stamp > cutoff or sha in merged):
            if title.lstrip().startswith(('=', '+', '-', '@')):
                title = "'" + title
            rows.append((sha, tree, stamp, sha in music, sha in merged, title))
    write('changes.csv', rows)


if __name__ == '__main__':
    main()
