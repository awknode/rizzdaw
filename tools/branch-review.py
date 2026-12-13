"""Local report only. Fetch origin first. No deletion, push or remote mutation."""
import subprocess


def git(*args):
    return subprocess.check_output(['git', *args], text=True).strip()


def ancestor(tip, base):
    rc = subprocess.run(['git', 'merge-base', '--is-ancestor', tip, base]).returncode
    if rc not in (0, 1):
        raise RuntimeError('Ancestry check failed')
    return rc == 0


main = git('rev-parse', 'origin/main')
print('# Remote review against', main)
print('\nReproduce with `git merge-base --is-ancestor TIP MAIN` (exit 0) or')
print('`git cherry MAIN TIP` (all minus: patch equivalents; inspect before pruning).')
print('Integration refs are retained even when merged. Other branches are unclassified.\n')
print('| Remote | Tip | Evidence |')
print('|---|---|---|')
refs = git('for-each-ref', '--format=%(refname) %(objectname)', 'refs/remotes/origin')
for line in refs.splitlines():
    ref, tip = line.split()
    name = ref[len('refs/remotes/'):]
    if name in ('origin/main', 'origin/HEAD'):
        continue
    if ancestor(tip, main):
        result = 'ancestor of main'
    elif git('rev-list', '--count', '--merges', f'{main}..{tip}') == '0':
        entries = git('cherry', main, tip).splitlines()
        if not entries or not all(item.startswith('- ') for item in entries):
            continue
        result = f'{len(entries)} patch-equivalent commits; review only'
    else:
        continue
    print(f'| `{name}` | `{tip}` | {result} |')
