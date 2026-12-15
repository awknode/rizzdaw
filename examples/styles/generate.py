"""Build a portable song in a new directory using the CLI's native recipe path."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import uuid
import wave


def run(cli, *args, data=None):
    result = subprocess.run([cli, *args], input=json.dumps(data).encode(),
                            stdout=subprocess.PIPE, check=False)
    if result.returncode:
        raise RuntimeError(f'{args}: {result.stdout[:1024]!r}')
    return result.stdout


def canonical(doc, seed):
    """Replace transient import/edit UUIDs, including references in mix-map."""
    ids = {}

    def visit(x):
        if isinstance(x, dict):
            if 'id' in x and isinstance(x['id'], str):
                ids[x['id']] = str(uuid.uuid5(uuid.NAMESPACE_URL,
                    f'org.rizzdaw/style/{seed}/{len(ids)}'))
            for k in sorted(x):
                visit(x[k])
        elif isinstance(x, list):
            for item in x:
                visit(item)

    def replace(x):
        if isinstance(x, dict):
            return {ids.get(k, k): replace(v) for k, v in x.items()}
        if isinstance(x, list):
            return list(map(replace, x))
        return ids.get(x, x) if isinstance(x, str) else x

    project = doc['project']
    project['media'].sort(key=lambda m: m['rel_path'])
    for m in project['media']:
        m['abs_path'] = m['rel_path']
    visit(doc)
    return replace(doc)


def build(cli, pack_dir, seed, folder):
    plan = json.loads(run(cli, 'style', '--generate', pack_dir, '--seed', str(seed)))
    pack = plan['pack']
    bpm = pack['meta']['bpm']['default']
    date = '2026-01-01T00:00:00Z'
    folder.mkdir()

    def project(tracks, media):
        p = dict(id=str(uuid.uuid4()), title=pack['meta']['name'], tempo_bpm=bpm,
                 ppq=960, sample_rate_hint=48000, created_utc=date, modified_utc=date,
                 tracks=tracks, media=media, extensions={}, master=dict(devices=[], volume_db=0))
        return dict(rizz='project', app_version='0.1.0', schema_version=1, project=p)

    def write(name, value):
        path = folder / (name + '.rizz.json')
        path.write_bytes(json.dumps(value, sort_keys=True).encode())
        return path

    blank = write('blank', project([], []))

    def probe(file):
        # Same probing and BLAKE3 as a real agent audio import.
        action = dict(op='audio', file=file.name, name='Source')
        path = folder / 'probe.rizz.json'
        run(cli, 'apply', blank, '-', path, data=dict(version=1, actions=[action]))
        p = json.loads(path.read_bytes())['project']
        path.unlink()
        return p['media'][0], p['tracks'][0]['clips'][0]['length_ticks']

    def track(name, clips):
        return dict(id=str(uuid.uuid4()), kind='audio', name=name, color='#61BCD2',
                    volume_db=0, pan=0, devices=[], mute=False, solo=False, clips=clips)

    def clip(row, media, ticks, start):
        item = dict(id=str(uuid.uuid4()), name=row['name'], media=media['id'],
                    start_ticks=start, length_ticks=ticks, source_offset_frames=0,
                    gain_db=0, fade_in_ticks=0, fade_out_ticks=0, fade_shape='linear')
        if 'midi' in row:
            item['org.rizzdaw.pattern'] = dict(version=1, instrument='synth', midi=row['midi'])
        return item

    def backing(row, file):
        # Live clips still need a media rate and duration. Supply silence only
        # during this isolated render, then import the actual printed fallback.
        ticks = row['length_ticks']
        frames = round(ticks * 3000 / bpm)
        if frames > 2_000_000:
            raise ValueError('split long MIDI sections to fit audio import limits')
        tmp = folder / 'scratch.wav'
        with wave.open(str(tmp), 'wb') as wav:
            wav.setparams((1, 2, 48000, 0, 'NONE', ''))
            wav.writeframes(bytes(frames * 2))
        media, _ = probe(tmp)
        solo = track('Solo', [clip(row, media, ticks, 0)])
        path = write('solo', project([solo], [media]))
        run(cli, 'render', path, file, '--rate', '48000')
        path.unlink()
        tmp.unlink()

    tracks, media = [], []
    recipe = plan['recipe']
    for t in pack['tracks']:
        role, src = t['role'], t['source']
        clips = []
        tracks.append(track(role, clips))
        file = folder / f'{role}.wav'
        if 'rack' in src:
            run(cli, 'beat', '-', file, '--bpm', str(bpm), data=src['rack'])
        if 'sample' in src:
            shutil.copyfile(pack_dir / src['sample'], file)
        if 'compose' not in src:
            item, length = probe(file)
            media.append(item)
        for i, row in enumerate(plan['clips']):
            if row['track'] != role:
                continue
            if 'midi' in row:
                file = folder / f'{role}-{i}.wav'
                backing(row, file)
                item, _ = probe(file)
                media.append(item)
                length = row['length_ticks']
            c = clip(row, item, min(length, row['length_ticks']), row['start_ticks'])
            if 'rack' in src:
                c['org.rizzdaw.rack'] = src['rack']
            clips.append(c)

    draft = project(tracks, media)
    cues, tick = [], 0
    for i, section in enumerate(pack['sections']):
        end = tick + section['bars'] * 3840
        cues.append(dict(label=section['name'], color=i % 7, start_ticks=tick, end_ticks=end))
        tick = end
    draft['project']['extensions']['org.rizzdaw.sections'] = dict(version=1, cues=cues)
    source = write('draft', draft)
    edited = folder / 'edited.rizz.json'
    run(cli, 'apply', source, '-', edited, data=recipe)
    stable = write('stable', canonical(json.loads(edited.read_bytes()), seed))
    song = folder / 'Song.rizz.json'
    # Have rizz-persist validate and publish the re-keyed document as well.
    run(cli, 'apply', stable, '-', song, data=dict(version=1, actions=[dict(op='master', volume_db=0)]))
    for path in (blank, source, edited, stable):
        path.unlink()
    return song


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cli')
    parser.add_argument('pack', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--seed', type=int, default=0)
    args = parser.parse_args()
    print(build(args.cli, args.pack, args.seed, args.output))
