#!/usr/bin/env python3
"""Integrator only: check one completed Linux task checkout; dry run by default."""
import argparse
import os
from pathlib import Path
import re
import subprocess
import sys


def git(*args, cwd=None):
    return subprocess.check_output(['git', '--no-optional-locks', '--no-replace-objects', *args],
                                   cwd=cwd, text=True, errors='surrogateescape').rstrip('\n')


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def check_idle(tree):
    # The dispatcher must release the lease first. /proc is a supplemental
    # check for leftover shells and open files visible to this Linux user.
    for proc in Path('/proc').iterdir():
        if not proc.name.isdigit():
            continue
        try:
            if proc.stat().st_uid != os.geteuid():
                continue
            for link in (proc / 'cwd', proc / 'exe', *(proc / 'fd').iterdir()):
                try:
                    target = Path(os.readlink(link))
                except FileNotFoundError:
                    continue
                require(not target.is_relative_to(tree), f'in use by PID {proc.name}')
        except (FileNotFoundError, PermissionError):
            continue  # exited or outside this session's readable processes


def check_local(tree, branch, head):
    require(git('symbolic-ref', 'HEAD', cwd=tree) == branch and
            git('rev-parse', 'HEAD', cwd=tree) == head, 'checkout changed')
    meta = Path(git('rev-parse', '--absolute-git-dir', cwd=tree))
    allowed = {'HEAD', 'ORIG_HEAD', 'COMMIT_EDITMSG', 'commondir', 'gitdir',
               'index', 'logs', 'refs'}
    require(all(p.name in allowed for p in meta.iterdir()), 'locked or pending Git state')
    require(not any(p.is_file() for p in (meta / 'refs').rglob('*')), 'private refs')
    history = set(git('reflog', 'show', '--format=%H', 'HEAD', cwd=tree).splitlines())
    if (meta / 'ORIG_HEAD').exists():
        history.add(git('rev-parse', '--verify', 'ORIG_HEAD', cwd=tree))
    for previous in history - {head}:
        git('merge-base', '--is-ancestor', previous, head, cwd=tree)
    # git worktree remove by itself can discard ignored files. Never assume
    # e.g. ignored render evidence is disposable. Sparse entries must be absent.
    for row in git('ls-files', '-v', '-z', cwd=tree).split('\0'):
        if row and not row.startswith('H '):
            require(row.startswith('S ') and not os.path.lexists(tree / row[2:]),
                    'index flags can hide edits')
    require(not git('status', '--porcelain', '-z', '--ignored', '--untracked-files=all',
                    '--ignore-submodules=none', cwd=tree), 'tracked, untracked or ignored changes')
    check_idle(tree)


def retire(name, expected=None):
    require(re.fullmatch(r'[A-Za-z0-9_-]+', name), 'expected a single checkout name')
    common = Path(git('rev-parse', '--git-common-dir')).resolve()
    tree = common.parent.parent / 'rizzdaw-wt' / name
    require(tree.resolve(strict=True) == tree and (tree / '.git').is_file() and
            Path(git('rev-parse', '--path-format=absolute', '--git-common-dir', cwd=tree)) == common,
            'not a linked checkout of this repository')
    branch = git('symbolic-ref', 'HEAD', cwd=tree)
    head = git('rev-parse', 'HEAD', cwd=tree)
    require(expected is None or head == expected, 'different commit from approved handoff')
    card = re.fullmatch(r'refs/heads/task/(T-\d+)-nl-([a-z]\d+)', branch)
    require(card and card[1] == name, 'not a Next Level task')
    preview = git('symbolic-ref', 'HEAD')
    require(re.fullmatch(r'refs/heads/preview/next-level-nl[123]', preview),
            'run from the integration preview')
    # Query the server, not a possibly stale remote-tracking ref. A missing
    # remote, a failed fetch, or any uncertainty leaves the checkout intact.
    live = {ref: sha for sha, ref in (row.split('\t') for row in
            git('ls-remote', '--heads', 'origin', branch, preview).splitlines())}
    require(live.get(branch) == head, 'task tip is not backed by the live origin branch')
    require(preview in live, 'missing remote preview')
    git('merge-base', '--is-ancestor', head, live[preview])
    ledger = git('show', live[preview] + ':docs/next-level/ledger.md')
    rows = [[s.strip() for s in line.split('|')] for line in ledger.splitlines()]
    require(any(len(r) >= 7 and r[1:3] == [card[2].upper(), name] and r[5] == 'accepted'
                for r in rows), 'not accepted in the pushed ledger')
    check_local(tree, branch, head)
    if expected is None:
        print(f'Eligible: {name} {head} (dry run)')
    else:
        git('worktree', 'remove', str(tree))  # never force or delete the branch
        print(f'Retired {name} at {head}; branch retained')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('name', help='T-<number>')
    parser.add_argument('--retire', metavar='FULL_SHA', help='remove this released checkout')
    args = parser.parse_args()
    try:
        retire(args.name, args.retire)
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        sys.exit(f'Keep {args.name}: {error}')
