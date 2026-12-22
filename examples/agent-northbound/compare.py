#!/usr/bin/env python3
"""Compare two Northbound masters, optionally rendering one project with two CLIs."""

import argparse
from bisect import bisect_right
import hashlib
from itertools import zip_longest
import json
import math
import os
from pathlib import Path
import platform
import struct
import subprocess
import sys


RATE = 48_000
STRIDE = 8
BLOCK_BYTES = 64 * 1024
SECTIONS = ('Intro', 'Verse', 'Chorus A', 'Breakdown', 'Chorus B', 'Outro')
ENDS = tuple(round(bar * 240 * RATE / 124) for bar in (2, 8, 16, 20, 28, 32))
FLOAT_GUID = bytes.fromhex('03000000 0000 1000 8000 00aa00389b71')
DB_EDGES = (-140, -120, -100, -80, -60, -40, -20, 0)
THRESHOLDS = tuple(10 ** (db / 20) for db in DB_EDGES)


def digest(stream):
    sha = hashlib.sha256()
    while chunk := stream.read(BLOCK_BYTES):
        sha.update(chunk)
    return sha.hexdigest()


def file_hash(path):
    with path.open('rb') as stream:
        return digest(stream)


def read_exact(stream, n):
    data = stream.read(n)
    if len(data) != n:
        raise ValueError(f'{stream.name}: truncated read at {stream.tell()}')
    return data


def wave_info(stream, prefix):
    """Validate the whole RIFF envelope, skipping rather than reading ancillary chunks."""
    size = os.fstat(stream.fileno()).st_size
    riff, length, wave = struct.unpack('<4sI4s', read_exact(stream, 12))
    if (riff, wave, length + 8) != (b'RIFF', b'WAVE', size):
        raise ValueError(f'{stream.name}: invalid RIFF/WAVE header or length')
    if size > ENDS[-1] * STRIDE + 1024 * 1024:
        raise ValueError(f'{stream.name}: exceeds master size plus 1 MiB overhead')
    fmt = None
    offset = None
    while stream.tell() < size:
        tag, n = struct.unpack('<4sI', read_exact(stream, 8))
        end = stream.tell() + n + n % 2
        if end > size:
            raise ValueError(f'{stream.name}: {tag!r} exceeds RIFF length')
        if tag == b'fmt ':
            if fmt is not None or n not in (16, 18, 40):
                raise ValueError(f'{stream.name}: duplicate or invalid fmt chunk')
            fmt = read_exact(stream, n)
            code, channels, rate, byte_rate, stride, bits = struct.unpack_from('<HHIIHH', fmt)
            if code == 65534 and n == 40:
                extra, valid, mask = struct.unpack_from('<HHI', fmt, 16)
                valid_float = (extra, valid) == (22, 32) and mask in (0, 3) and fmt[24:] == FLOAT_GUID
            else:
                valid_float = code == 3 and (n == 16 or fmt[16:] == b'\0\0')
            if not valid_float or (channels, rate, byte_rate, stride, bits) != (
                    2, RATE, RATE * STRIDE, STRIDE, 32):
                raise ValueError(f'{stream.name}: expected stereo 48 kHz IEEE float32')
        elif tag == b'data':
            if fmt is None or offset is not None or not n or n % STRIDE:
                raise ValueError(f'{stream.name}: misplaced, duplicate or invalid data chunk')
            offset, frames = stream.tell(), n // STRIDE
            if frames > ENDS[-1] or (not prefix and frames != ENDS[-1]):
                raise ValueError(f'{stream.name}: expected {ENDS[-1]} frames, got {frames}')
        stream.seek(end)
    if offset is None:
        raise ValueError(f'{stream.name}: missing data chunk')
    stream.seek(0)
    sha = digest(stream)
    stream.seek(offset)
    return {'path': str(stream.name), 'frames': frames, 'wav_sha256': sha}


def dbfs(level):
    return 20 * math.log10(level) if level else None


def compare(a, b, prefix):
    left, right = wave_info(a, prefix), wave_info(b, prefix)
    frames = left['frames']
    if right['frames'] != frames:
        raise ValueError('unequal frame counts')
    sha_a, sha_b = hashlib.sha256(), hashlib.sha256()
    first = None
    histogram = [0] * (len(DB_EDGES) + 1)
    sections = []
    total_energy = 0.0
    frame = 0
    for section, stop in zip(SECTIONS, ENDS):
        start = frame
        stop = min(stop, frames)
        peak = energy = 0.0
        changed = 0
        while frame < stop:
            n = min(BLOCK_BYTES, (stop - frame) * STRIDE)
            x, y = read_exact(a, n), read_exact(b, n)
            sha_a.update(x)
            sha_b.update(y)
            # Even byte-identical buffers must pass the finite-sample check.
            pairs = zip(struct.iter_unpack('<f', x), struct.iter_unpack('<f', y))
            for i, ((u,), (v,)) in enumerate(pairs):
                if not (math.isfinite(u) and math.isfinite(v)):
                    bad = a if not math.isfinite(u) else b
                    raise ValueError(f'{bad.name}: nonfinite sample {2 * frame + i}')
                # For finite float32, only signed zeros compare equal with different bits.
                if u == v and (u != 0 or x[i * 4 + 3] == y[i * 4 + 3]):
                    continue
                if first is None:
                    f = frame + i // 2
                    first = {'sample': 2 * frame + i, 'frame': f, 'channel': 'LR'[i % 2],
                             'seconds': f / RATE, 'section': section, 'a': u, 'b': v}
                changed += 1
                error = abs(u - v)
                if error:
                    histogram[bisect_right(THRESHOLDS, error)] += 1
                    peak = max(peak, error)
                    energy += error * error
            frame += n // STRIDE
        samples = 2 * (stop - start)
        rms = math.sqrt(energy / samples)
        total_energy += energy
        sections.append({'section': section, 'start_frame': start, 'samples': samples,
                         'changed': changed, 'peak': peak, 'peak_dbfs': dbfs(peak),
                         'rms': rms, 'rms_dbfs': dbfs(rms)})
        if frame == frames:
            break
    left['data_sha256'], right['data_sha256'] = sha_a.hexdigest(), sha_b.hexdigest()
    peak = max(row['peak'] for row in sections)
    rms = math.sqrt(total_energy / (2 * frames))
    return {'a': left, 'b': right, 'rate': RATE, 'samples': 2 * frames,
            'same_file_bytes': left['wav_sha256'] == right['wav_sha256'],
            'same_audio_bytes': first is None, 'first_difference': first,
            'changed': sum(row['changed'] for row in sections),
            'peak': peak, 'peak_dbfs': dbfs(peak), 'rms': rms, 'rms_dbfs': dbfs(rms),
            'zero_error': 2 * frames - sum(histogram), 'error_edges_dbfs': DB_EDGES,
            'nonzero_error_counts': histogram, 'sections': sections}


def source_manifest(path):
    """Project only the direct, untrimmed Northbound inputs from CLI inspect JSON."""
    with path.open('rb') as stream:
        raw = stream.read(512 * 1024 + 1)
    if len(raw) > 512 * 1024:
        raise ValueError(f'{path}: inspect output exceeds 512 KiB')
    song = json.loads(raw)
    tracks = song['tracks']
    ids = {t['id']: i for i, t in enumerate(tracks)}
    if (not song['ok'] or song['warnings'] or song['ppq'] != 960 or song['rack'] is not None
            or len(ids) != len(tracks) or not 1 <= len(tracks) <= 6):
        raise ValueError(f'{path}: expected clean Northbound inspect output')
    # Document indices, not UUIDs, break routing ties. Retain references by index.
    controls = {'clock': [song['tempo_bpm'], song['sample_rate_hint']], 'master': song['master']}
    events = []
    for i, track in enumerate(tracks):
        mix = track['mix']
        for key in ('send', 'output', 'duck_from'):
            if mix.get(key) is not None:
                mix[key] = ids[mix[key]]
        for send in mix.get('sends', []):
            send['target'] = ids[send['target']]
        devices = track['devices']
        for device in devices:
            del device['id']
        controls[f'{i}.mix'] = [track['name'], track['volume_db'], track['pan'],
                                track['mute'], track['solo'], mix, devices]
        if 'forge' not in track:
            if track['clips'] or mix['role'] != 'Return':
                raise ValueError(f'{path}: expected direct Forge or empty return')
            continue
        forge = track['forge']
        slot = forge.pop('id')
        lanes = track.get('forge_lanes', {})
        for binding in lanes.get('bindings', []):
            if binding.pop('instrument') != slot:
                raise ValueError(f'{path}: mismatched Matrix binding on track {i}')
        controls[f'{i}.forge'] = [forge, lanes]
        for clip in track['clips']:
            if clip['source_offset_frames'] != 0 or clip['instrument'] != 'synth':
                raise ValueError(f'{path}: only untrimmed synth patterns supported')
            for note in clip['midi']['notes']:
                start = clip['start_ticks'] + note['start']
                if not (clip['start_ticks'] <= start < start + note['duration'] <= clip['end_ticks']):
                    raise ValueError(f'{path}: note outside clip')
                events.append((start, i, note['key'], note['duration'], note['velocity']))
    if not events:
        raise ValueError(f'{path}: no scheduled attacks')
    # Stable ties preserve note order within each track, including simultaneous chords.
    events.sort(key=lambda e: e[:2])
    return {'path': str(path), 'project_id': song['project_id'], 'revision': song['revision'],
            'inspect_sha256': hashlib.sha256(raw).hexdigest(), 'attacks': len(events)}, events, controls


def compare_sources(paths):
    try:
        (a, left, x), (b, right, y) = map(source_manifest, paths)
        changed = [k for k in sorted(x.keys() | y.keys()) if x.get(k) != y.get(k)]
        first = next(({'a': u, 'b': v} for u, v in zip_longest(left, right) if u != v), None)
        for info, events in ((a, left), (b, right)):
            encoded = json.dumps(events, separators=(',', ':'), allow_nan=False).encode()
            info['timeline_sha256'] = hashlib.sha256(encoded).hexdigest()
    except (TypeError, KeyError, AttributeError, RecursionError) as error:
        raise ValueError(f'invalid Northbound inspect schema: {error}') from error
    return {'a': a, 'b': b, 'event_fields': ['tick', 'track_index', 'key', 'duration', 'velocity'],
            'first_event_difference': first, 'changed_controls': changed,
            'same_projected_inputs': first is None and not changed}


def render(args):
    project = args.render.resolve(strict=True)
    source_hash = file_hash(project)
    out = args.out.resolve()
    out.mkdir()
    builds = []
    paths = [out / 'a.wav', out / 'b.wav']
    for cli, path in zip((args.cli_a, args.cli_b), paths):
        cli = cli.resolve(strict=True)
        command = [str(cli), 'render', str(project), str(path), '--rate', str(RATE),
                   '--range', '32', '--block', str(args.block)]
        builds.append({'cli_sha256': file_hash(cli), 'argv': command})
        subprocess.run(command, check=True, stdout=sys.stderr)
        if file_hash(project) != source_hash:
            raise ValueError('saved source changed during render')
    return paths, {'project_sha256': source_hash, 'builds': builds}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('wavs', nargs='*', type=Path, metavar='WAV')
    parser.add_argument('--sources', nargs=2, type=Path, metavar='JSON',
                        help='compare timelines and controls in two CLI inspect outputs')
    parser.add_argument('--prefix', action='store_true', help='allow shorter equal-length WAVs from frame zero')
    parser.add_argument('--render', type=Path, metavar='PROJECT', help='render the same saved project twice')
    parser.add_argument('--cli-a', type=Path)
    parser.add_argument('--cli-b', type=Path)
    parser.add_argument('--out', type=Path, help='new render directory')
    parser.add_argument('--block', type=int, help='block size for both renders (default 512)')
    args = parser.parse_args()
    metadata = {'host': {'platform': platform.platform(), 'machine': platform.machine(),
                         'python': platform.python_version()}}
    if args.sources:
        if args.wavs or args.prefix or args.render or args.cli_a or args.cli_b or args.out or args.block is not None:
            parser.error('--sources takes only two inspect JSON paths')
        result = compare_sources(args.sources)
        print(json.dumps({**metadata, **result}, indent=2, allow_nan=False))
        return 0 if result['same_projected_inputs'] else 1
    if args.render:
        if args.wavs or args.prefix or not all((args.cli_a, args.cli_b, args.out)):
            parser.error('--render requires --cli-a, --cli-b and --out, without WAVs or --prefix')
        if args.block is None:
            args.block = 512
        if args.block <= 0:
            parser.error('--block must be positive')
        paths, metadata['render'] = render(args)
    else:
        if len(args.wavs) != 2 or any((args.cli_a, args.cli_b, args.out, args.block is not None)):
            parser.error('provide two WAV paths or use --render PROJECT')
        paths = args.wavs
    with paths[0].open('rb') as a, paths[1].open('rb') as b:
        result = compare(a, b, args.prefix)
    print(json.dumps({**metadata, **result}, indent=2, allow_nan=False))
    return 0 if result['same_audio_bytes'] else 1


if __name__ == '__main__':
    try:
        sys.exit(main())
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f'compare: {error}', file=sys.stderr)
        sys.exit(2)
