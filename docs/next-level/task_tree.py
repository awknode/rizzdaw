#!/usr/bin/env python3
"""Create an isolated Linux card checkout without copying unrelated assets."""
import argparse
from pathlib import Path
import re
import shutil
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('task', help='T-<number>')
    parser.add_argument('card', help='board ID, e.g. W0')
    parser.add_argument('base', help='explicit reviewed base commit')
    parser.add_argument('--full', action='store_true', help='include media, site and captures')
    parser.add_argument('--app', action='store_true', help='include the Night Market test media')
    args = parser.parse_args()
    if not re.fullmatch(r'T-[0-9]+', args.task) or not re.fullmatch(r'[A-Z][0-9]+', args.card):
        parser.error('expected T-<number> and card ID')
    common = Path(subprocess.check_output(['git', 'rev-parse', '--git-common-dir'],
                                           text=True).strip()).resolve()
    parent = common.parent.parent / 'rizzdaw-wt'
    if shutil.disk_usage(parent).free < 5 * 1024**3:
        parser.error('insufficient checkout space: keep at least 5 GiB available')
    tree = parent / args.task
    branch = f'task/{args.task}-nl-{args.card.lower()}'
    base = subprocess.check_output(['git', 'rev-parse', '--verify', '--end-of-options',
                                    args.base + '^{commit}'], text=True).strip()
    if tree.exists() or tree.is_symlink():
        parser.error('worktree already exists; resume it instead')
    subprocess.run(['git', 'worktree', 'add', '--no-checkout', '-b', branch, tree, base], check=True)

    def git(*command, **kwargs):
        return subprocess.run(['git', *command], cwd=tree, check=True, **kwargs)

    git('read-tree', 'HEAD')
    if not args.full:
        paths = git('ls-files', '-z', 'docs/**/*.png', 'docs/**/*.mp4', 'docs/**/*.webp',
                    'docs/**/*.jpg', 'website', 'examples/**/*.wav', 'examples/**/*.mp3',
                    stdout=subprocess.PIPE).stdout.split(b'\0')
        keep = [b'examples/afterglow/']
        if args.app:
            keep.append(b'examples/night-market/')
        skip = [p for p in paths if p and not p.startswith(tuple(keep))]
        if skip:
            git('update-index', '--skip-worktree', '-z', '--stdin', input=b'\0'.join(skip) + b'\0')
    git('checkout-index', '-a')
    git('status', '--short', '--branch')


if __name__ == '__main__':
    main()
