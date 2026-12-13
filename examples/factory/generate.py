"""Build or byte-check the original RizzDAW factory library. See README.md."""

import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import uuid

import numpy as np
from scipy.io import wavfile
from scipy.signal import resample_poly

from score import BAR, PARTS, STUDIES, kit, phrase, smf
from sound import LOOP_RATE, RATE, SHOTS, TUNED, loop, pcm, shot, synth_print

HERE = Path(__file__).resolve().parent
DATE = '2026-12-13T00:00:00Z'
PATTERN = 'org.rizzdaw.pattern'
RACK = 'org.rizzdaw.rack'
TRACKS = {
    # Colour, level, balance, default synth
    'Drums': ('#FB6B81', -4, 0, None),
    'Bass': ('#CB8BFF', 1, 0, 'Prism'),
    'Chords': ('#64DFB2', -4, -.19, 'Silk'),
    'Lead': ('#FBB957', 0, .08, 'Hollow'),
    'Answer': ('#FA96DA', -1, -.32, 'Prism'),
    'Marbles': ('#6CC2FF', -15, .38, None),
    'Skins': ('#DEDA5B', -12, -.27, None),
}


def write(path, data):
    # Avoid OS-specific line endings and huge indented velocity arrays.
    text = json.dumps(data, indent=2 if path.name == 'catalog.json' else None)
    path.write_bytes((text + '\n').encode())


def uid(name):
    return str(uuid.uuid5(uuid.NAMESPACE_URL, 'org.rizzdaw/factory/' + name))


def run(cli, *args, recipe=None):
    result = subprocess.run([cli, *args], input=json.dumps(recipe), text=True,
                            stdout=subprocess.PIPE)
    if result.returncode:
        raise RuntimeError(f'{args}: {result.stdout}')
    return result.stdout


def session(title, bpm, demo):
    data = dict(id=uid(title), title=title, created_utc=DATE, modified_utc=DATE,
                tempo_bpm=bpm, ppq=960, sample_rate_hint=48000, extensions={},
                loop=dict(start_ticks=0, end_ticks=4*BAR, enabled=not demo),
                master=dict(devices=[], volume_db=0), media=[], tracks=[])
    return dict(app_version='0.1.0', project=data, rizz='project', schema_version=1)


def import_media(cli, folder, study):
    # Use native media probing for frame counts and BLAKE3. Discard the
    # import session's random IDs, local paths and timestamps.
    blank = folder / 'empty.rizz.json'
    result = folder / 'import.rizz.json'
    write(blank, session('Index', study.bpm, False))
    actions = [dict(op='audio', file=p.name, name=p.stem) for p in sorted(folder.glob('*.wav'))]
    run(cli, 'apply', blank, '-', result, recipe=dict(version=1, actions=actions))
    media = {}
    for row in json.loads(result.read_bytes())['project']['media']:
        file = row['rel_path']
        media[file] = dict(row, id=uid(study.title + '/' + file), abs_path=file)
    blank.unlink()
    result.unlink()
    return media


def arrange(cli, folder, index, demo, media, sources):
    study = STUDIES[index]
    title = study.title + (' - Full Mix' if demo else ' - Starter')
    doc = session(title, study.bpm, demo)
    project = doc['project']
    tracks = {}
    used = set()

    def place(part, bar, name, gain=0):
        color, volume, pan, _ = TRACKS[part]
        if part not in tracks:
            tracks[part] = dict(name=part, id=uid(title + '/' + part), kind='audio',
                                clips=[], devices=[], mute=False, solo=False,
                                color=color, pan=pan, volume_db=volume)
        file, bars, metadata = sources[name]
        used.add(file)
        clips = tracks[part]['clips']
        assert not clips or clips[-1]['start_ticks'] + clips[-1]['length_ticks'] <= bar*BAR
        clips.append(dict(id=uid(f'{title}/{part}/{bar}'), name=name, color=color,
                          media=media[file]['id'], source_offset_frames=0, start_ticks=bar*BAR,
                          length_ticks=bars*BAR, gain_db=gain, fade_in_ticks=0,
                          fade_out_ticks=30 if not metadata else 0, fade_shape='linear', **metadata))

    if not demo:
        place('Drums', 0, 'Pocket')
        place('Drums', 2, 'Pocket')
        for part in ('Bass', 'Chords', 'Lead'):
            place(part, 0, part)
    else:
        # Each letter spans two bars. Stagger the response, tuned hand drums
        # and mallets differently in each arrangement. B changes harmony.
        drums, marbles, skins, replies = [
            ('-P PP PL -- LP LL P-', [0, 8, 20], [6, 10, 12, 16, 18], [4, 16, 20]),
            ('PP PL LL -P PP LL --', [4, 12, 16], [0, 2, 8, 10, 18, 20], [8, 20]),
            ('-- LP PL P- LL PL P-', [0, 8, 16, 20], [2, 4, 10, 14, 20, 22], [4, 8, 16]),
        ][index]
        for i, code in enumerate(drums.replace(' ', '')):
            if code != '-':
                place('Drums', i*2, 'Pocket' if code == 'P' else 'Lift', -3 if i in (0, 12) else 0)
        for bar in (0, 4, 8, 12, 16, 20, 24):
            section = {12: 'Bridge ', 24: 'Tail '}.get(bar, '')
            place('Chords', bar, section + 'Chords', -2 if not bar else 0)
            if bar not in (0, 24):
                place('Bass', bar, section + 'Bass')
            if bar not in (0, (8, 4, 16)[index]):
                place('Lead', bar, section + 'Lead', -2 if bar == 12 else 0)
        for bar in replies:
            place('Answer', bar, 'Answer')
        for bar in marbles:
            place('Marbles', bar, 'Marbles')
        for bar in skins:
            place('Skins', bar, 'Skins')
        labels = ['Intro', 'Call', 'Response', 'Bridge', 'Return', 'Lift', 'Coda']
        cues = [dict(label=label, color=i, start_ticks=i*4*BAR, end_ticks=(i+1)*4*BAR)
                for i, label in enumerate(labels)]
        project['extensions']['org.rizzdaw.sections'] = dict(version=1, cues=cues)
    project['tracks'] = [tracks[k] for k in TRACKS if k in tracks]
    project['media'] = [media[f] for f in sorted(used)]
    path = folder / (title + '.rizz.json')
    write(path, doc)
    run(cli, 'validate', path)
    run(cli, 'inspect', path)
    return path


def build(root, cli):
    catalog = []
    for name in ('samples', 'kits', 'midi', 'sessions'):
        (root / name).mkdir()

    for i, study in enumerate(STUDIES):
        title = study.title
        folder = root / 'sessions' / title
        folder.mkdir()
        sources = {}
        demo = i < 3

        def add(path, category, label, tags, key=study.key, bpm=study.bpm):
            catalog.append(dict(path=path.relative_to(root).as_posix(), name=f'{title} {label}',
                                tags=f'{study.style} {tags}', bpm=bpm, key=key, category=category))

        for name in SHOTS:
            path = root / 'samples' / f'{title} {name}.wav'
            pcm(path, shot(study, i, name), RATE, .84)
            key = study.key if name == 'Chord' else study.key.rstrip('m') if name in TUNED else ''
            add(path, 'Samples', name, 'one-shot ' + name.lower(), key, 0)

        for j, name in enumerate(('Pocket', 'Lift')):
            rack = kit(2*i + j)
            path = root / 'kits' / f'{title} {name}.rack.json'
            write(path, rack)
            add(path, 'Kits', name, f'drums {study.groove} 2 bars', '')
            raw = folder / 'raw.wav'
            run(cli, 'beat', path, raw, '--bpm', str(study.bpm))
            rate, audio = wavfile.read(raw)
            assert rate == 48000 and len(audio) == round(480*rate/study.bpm)
            raw.unlink()
            if demo or not j:
                # Collapse the stereo safety print; edits re-render all pan expression.
                mono = audio.mean(axis=1, dtype=np.float64)
                if audio.dtype.kind == 'i':
                    mono /= 2 ** (8*audio.dtype.itemsize - 1)
                file = name + '.wav'
                pcm(folder / file, resample_poly(mono, 2, 3), 32000)
                sources[name] = (file, 2, {RACK: rack})

        for part in PARTS:
            path = root / 'midi' / f'{title} {part}.mid'
            path.write_bytes(smf(study, phrase(study, part)))
            add(path, 'MIDI', part, f'{study.scale.lower()} {part.lower()} 4 bars')

        for bars, name, tag in [(4, 'Marbles', 'mallet arp'), (2, 'Skins', 'tuned percussion')]:
            file = f'{title} {name} {study.bpm} {study.key}.wav'
            pcm(folder / file, loop(study, i, bars), LOOP_RATE, .8)
            sources[name] = (file, bars, {})
            add(folder / file, 'Loops', name, f'{tag} {bars} bars')

        phrases = [('theme', p) for p in ('Bass', 'Chords', 'Lead')]
        if demo:
            phrases += [('theme', 'Answer'), ('bridge', 'Bass'), ('bridge', 'Chords'),
                        ('bridge', 'Lead'), ('tail', 'Chords'), ('tail', 'Lead')]
        for section, part in phrases:
            name = part if section == 'theme' else section.title() + ' ' + part
            tone = TRACKS[part][3]
            if part == 'Lead':
                tone = 'Silk' if section == 'tail' else ('Hollow', 'Prism', 'Silk')[i % 3]
            notes = phrase(study, part, section)
            midi = dict(version=1, bars=4, step=240, root=study.root, scale=study.scale,
                        tone=tone, notes=notes)
            metadata = {PATTERN: dict(version=1, instrument='synth', midi=midi)}
            file = name + '.wav'
            pcm(folder / file, synth_print(study, notes, tone), 16000)
            sources[name] = (file, 4, metadata)

        media = import_media(cli, folder, study)
        starter = arrange(cli, folder, i, False, media, sources)
        add(starter, 'Templates', 'Starter', 'editable drums bass chords lead 4 bars')
        if demo:
            song = arrange(cli, folder, i, True, media, sources)
            add(song, 'Songs', 'Full Mix', 'editable demo arrangement 28 bars')
    write(root / 'catalog.json', catalog)
    return catalog


def verify(root, catalog, cli, render):
    assert Counter(row['category'] for row in catalog) == {
        'Samples': 200, 'Kits': 20, 'MIDI': 50, 'Loops': 20, 'Templates': 10, 'Songs': 3}
    assert len(set(row['path'] for row in catalog)) == len(catalog)
    assert len({sha256((root / row['path']).read_bytes()).digest() for row in catalog}) == len(catalog)
    sample_size = sum(p.stat().st_size for p in (root / 'samples').glob('*.wav'))
    total = sum(p.stat().st_size for p in root.rglob('*') if p.is_file())
    print(f'{len(catalog)} assets; {sample_size:,} sample bytes; {total:,} bytes with project media')
    assert sample_size < 12_000_000 and total < 32_000_000
    if render:
        for path in sorted(root.rglob('*.rizz.json')):
            dest = root / 'mix.wav'
            run(cli, 'render', path, dest)
            _, mix = wavfile.read(dest)
            dest.unlink()
            peak = np.max(np.abs(mix))
            print(f'{path.stem}: {20*np.log10(peak):.2f} dBFS')
            assert .05 < peak < 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cli', type=Path, help='path to rizzdaw-cli')
    parser.add_argument('--check', action='store_true', help='compare generated data without writing')
    parser.add_argument('--render', action='store_true', help='also render all projects and check peaks')
    args = parser.parse_args()
    cli = args.cli.resolve(strict=True)
    with tempfile.TemporaryDirectory(dir=HERE) as tmp:
        root = Path(tmp)
        catalog = build(root, cli)
        verify(root, catalog, cli, args.render)
        for source in sorted(root.rglob('*')):
            if not source.is_file():
                continue
            target = HERE / source.relative_to(root)
            if args.check:
                if not target.is_file() or target.read_bytes() != source.read_bytes():
                    raise SystemExit(f'Missing or different: {target}')
            else:
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(source, target)
        print('Byte comparison passed.' if args.check else 'Factory written.')


if __name__ == '__main__':
    main()
