"""Preserve Linux release executables inside an admitted RE build slot."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

import linux_studio as studio


def artifact(messages, name, manifest):
    candidates = []
    finished = []
    for line in messages:
        event = json.loads(line)
        if event['reason'] == 'build-finished':
            finished.append(event['success'])
        if event['reason'] != 'compiler-artifact' or not event.get('executable'):
            continue
        target = event['target']
        if (target['name'] == name and 'bin' in target['kind'] and not event['profile']['test']
                and Path(event['manifest_path']).resolve() == manifest.resolve()):
            candidates.append(Path(event['executable']))
    studio.check(finished == [True], f'{name}: missing successful build completion')
    studio.check(len(candidates) == 1 and candidates[0].is_absolute(), f'{name}: ambiguous or missing artifact')
    return candidates[0]


def capture(source, output):
    studio.check(studio.run('git', 'show', '-s', '--format=%H %T', cwd=source) ==
                 f'{studio.SOURCE} {studio.TREE}', 'wrong source pin')
    studio.check(not studio.run('git', 'status', '--porcelain', '--untracked-files=no', cwd=source),
                 'dirty source checkout')
    studio.check(not output.exists() and not output.is_symlink(), 'choose a fresh receipt directory')
    receipt = {'source': studio.SOURCE, 'tree': studio.TREE, 'target': studio.TARGET, 'programs': {}}
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        stage = Path(tmp) / 'receipt'
        stage.mkdir(mode=0o700)
        for name, folder, flags in [('studio', 'experimental/rune', ['--manifest-path', 'experimental/rune/Cargo.toml']),
                                    ('rizzdaw-cli', 'apps/rizzdaw-cli', ['-p', 'rizzdaw-cli'])]:
            command = ['cargo', 'build', '--release', '--locked', '--message-format=json-render-diagnostics',
                       *flags, '--bin', name]
            # Inherit admission controls, target directory and job count. Cargo may
            # emit an artifact before failing; never consume output on nonzero exit.
            with tempfile.TemporaryFile(dir=tmp) as log:
                subprocess.run(command, cwd=source, stdout=log, check=True)
                log.seek(0)
                executable = artifact(log, name, source / folder / 'Cargo.toml')
            dest = stage / name
            shutil.copyfile(executable, dest)
            dest.chmod(0o700)
            info = studio.inspect_elf(dest)
            studio.check(info['sha256'] == studio.digest(executable), f'{name}: inconsistent copy')
            studio.check(studio.run(dest, '--version', cwd=stage) == f'{name} {studio.VERSION}', 'version mismatch')
            receipt['programs'][name] = dict(info, bytes=dest.stat().st_size, command=command)
        studio.write(stage / 'receipt.json', json.dumps(receipt, indent=2) + '\n')
        stage.rename(output)
    return receipt


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    print(json.dumps(capture(args.source.resolve(), args.output.absolute()), indent=2))
