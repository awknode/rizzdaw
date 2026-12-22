#!/usr/bin/env python3
"""Compare two Northbound masters, optionally rendering one project with two CLIs."""

import argparse
from bisect import bisect_right
import hashlib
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
    parser.add_argument('--prefix', action='store_true', help='allow shorter equal-length WAVs from frame zero')
    parser.add_argument('--render', type=Path, metavar='PROJECT', help='render the same saved project twice')
    parser.add_argument('--cli-a', type=Path)
    parser.add_argument('--cli-b', type=Path)
    parser.add_argument('--out', type=Path, help='new render directory')
    parser.add_argument('--block', type=int, help='block size for both renders (default 512)')
    args = parser.parse_args()
    metadata = {'host': {'platform': platform.platform(), 'machine': platform.machine(),
                         'python': platform.python_version()}}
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
