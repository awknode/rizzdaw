"""Run the bundled CLI and Prism Relay tutorial in a trusted extraction (Python 3.12+)."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import wave

from check_091_assets import asset, check


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def lead(state):
    tracks = [track for track in state['tracks'] if track['name'] == 'Lead']
    require(len(tracks) == 1, 'expected exactly one Lead track')
    return tracks[0]['forge']


def smoke(root, version, work):
    cli = asset(root, 'rizzdaw-cli.exe' if os.name == 'nt' else 'rizzdaw-cli')
    env = {key: val for key, val in os.environ.items()
           if not key.upper().startswith(('RIZZ', 'CLAP_', 'VST'))}
    profile = work / 'Empty profile'
    profile.mkdir()
    for key in ('HOME', 'USERPROFILE', 'APPDATA', 'LOCALAPPDATA', 'XDG_CONFIG_HOME',
                'XDG_DATA_HOME', 'XDG_CACHE_HOME', 'TMP', 'TEMP', 'TMPDIR'):
        env[key] = str(profile)

    def run(*args):
        result = subprocess.run([cli, *args], cwd=work, env=env, timeout=180,
                                stdin=subprocess.DEVNULL, capture_output=True)
        if result.returncode:
            detail = (result.stderr or result.stdout).decode('utf-8', 'replace')
            raise ValueError(f'{args[0]} exited {result.returncode}: {detail[-1000:]}')
        return result.stdout

    def query(*args):
        data = json.loads(run(*args))
        require(data['ok'] is True and data['version'] == 1, f'{args[0]}: expected v1 success')
        return data

    reported = run('--version').decode().strip()
    require(reported == f'rizzdaw-cli {version}', f'expected CLI {version}, got {reported!r}')
    print(f'{reported} sha256={digest(cli)}')
    catalog = query('actions')
    require(catalog['ppq'] == 960 and any(a['op'] == 'forge' for a in catalog['actions']),
            'missing Forge action or unexpected PPQ')
    require(any(p['name'] == 'Wobble 1/8T' and p['bank'] == 'Wobble' and p['macros'] is True
                for p in catalog['forge_presets']), 'missing Wobble 1/8T macro preset')
    for folder, title, bars in [('minimal', 'Glass Orchard', 4), ('dubstep', 'Pressure Lock', 64)]:
        pack = query('style', '--check', root / 'examples/styles' / folder)
        require((pack['name'], pack['bars']) == (title, bars), f'wrong style: {folder}')

    recipe = root / 'examples/forge/prism-relay.recipe.json'
    action, = json.loads(recipe.read_bytes())['actions']
    patch = {'version': 1, 'set': action['set'], 'route': action['route']}
    require(patch['set']['osc1.warp.mode'] == 'sync-aa'
            and patch['set']['osc2.warp.mode'] == 'mirror-aa'
            and len(patch['route']) == 3, 'unexpected Prism Relay patch')
    song = work / 'Prism'
    original, edited = song / 'Song.rizz', song / 'Lead.rizz'
    new = query('new-song', song, '--bars', '4', '--bpm', '120')
    require((new['bars'], new['bpm']) == (4, 120) and 'Lead' in new['tracks']
            and original.samefile(new['project']), 'wrong starter project')

    def files():
        return {path: digest(path) for path in song.rglob('*') if path.is_file()}

    initial = files()
    for verb, args in [('plan', []), ('apply', [edited])]:
        result = query(verb, original, recipe, *args)
        require(result['dry_run'] is (verb == 'plan') and result['actions'] == 1
                and result['changed'] is True and result['source_revision'] == new['revision'],
                f'{verb}: unexpected revision or action count')
        require(lead(result['state'])['patch'] == patch, f'{verb}: patch mismatch')
        if verb == 'plan':
            require(files() == initial, 'dry run modified the song folder')
    require(edited.samefile(result['output']), 'wrong saved project')
    reopened = query('inspect', edited)
    require(reopened['revision'] == result['revision'] and reopened['read_only'] is False
            and lead(reopened) == lead(result['state']), 'reopened Forge slot changed')

    def render(project, block):
        wav = work / f'{project.stem}-{block}.wav'
        run('render', project, wav, '--range', '4', '--rate', '48000', '--pcm24', '--block', str(block))
        with wave.open(str(wav), 'rb') as stream:
            require(stream.getparams()[:4] == (2, 3, 48000, 384000), 'expected 8 s of stereo PCM24')
            pcm = stream.readframes(384000)
        require(len(pcm) == 384000 * 6, 'short render')
        # Check each channel above the dither floor using the high byte of each sample.
        for channel in (2, 5):
            require(any(0 < b < 255 for b in pcm[channel::6]), 'silent channel')
        return hashlib.sha256(pcm).hexdigest()

    audio = render(edited, 64)
    require(render(edited, 4096) == audio, 'block size changed the render')
    require(render(original, 512) != audio, 'Forge edit made no audible-data change')
    require(all(digest(path) == saved for path, saved in initial.items()), 'starter files changed')
    print(f'OK: styles, Forge presets, plan/apply/reopen, 384000 frames, PCM sha256={audio}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path, help='trusted release folder containing the CLI')
    parser.add_argument('--expect-version', default='0.9.1')
    args = parser.parse_args()
    if sys.version_info < (3, 12):
        parser.error('Python 3.12+ is needed to read extensible PCM WAVs')
    try:
        root = args.root.resolve(strict=True)
        errors = check(root)
        require(not errors, '\n'.join(dict.fromkeys(errors)))
        with tempfile.TemporaryDirectory(prefix='RizzDAW smoke ') as temp:
            smoke(root, args.expect_version, Path(temp).resolve())
    except (OSError, ValueError, TypeError, KeyError, EOFError, wave.Error, subprocess.TimeoutExpired) as exc:
        print(f'FAIL: {exc}', file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
