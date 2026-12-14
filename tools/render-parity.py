"""Capture serial Float32 renders or check another build against a saved capture."""
import argparse
import base64
from dataclasses import dataclass
import hashlib
import itertools
import json
import math
import os
from pathlib import Path
import platform
import shutil
import struct
import subprocess
import sys
import time
import uuid


RATE = 48000
BLOCKS = (64, 256, 480, 512, 4096)
TOLERANCE = 1e-6  # R-ENG-06, absolute, across block sizes only


def digest(data):
    return hashlib.sha256(data).hexdigest()


def validate_fmt(fmt):
    if len(fmt) < 16:
        raise ValueError('short fmt')
    tag, channels, rate, speed, align, bits = struct.unpack_from('<HHIIHH', fmt)
    if tag == 0xfffe:
        subtype = uuid.UUID('00000003-0000-0010-8000-00aa00389b71')
        if len(fmt) != 40 or fmt[24:] != subtype.bytes_le:
            raise ValueError('expected extensible IEEE float')
        size, valid, mask = struct.unpack_from('<HHI', fmt, 16)
        if size != 22 or valid != 32 or mask not in (0, 3):
            raise ValueError('invalid stereo extension')
    elif tag != 3 or fmt[16:] not in (b'', b'\0\0'):
        raise ValueError('expected IEEE float')
    if rate != RATE or speed != RATE * 8:
        raise ValueError('wrong rate or byte rate')
    if (channels, align, bits) != (2, 8, 32):
        raise ValueError('expected two channels, 8-byte frames and 32-bit samples')


@dataclass
class Wave:
    raw: bytes
    data: bytes
    stats: dict


def parse(raw, frames):
    """Read bounded RIFF chunks, including unknown chunks and their WORD padding."""
    if raw[:4] != b'RIFF' or raw[8:12] != b'WAVE':
        raise ValueError('not RIFF WAVE')
    if struct.unpack_from('<I', raw, 4)[0] + 8 != len(raw):
        raise ValueError('RIFF size mismatch')
    pos = 12
    chunks = {}
    while pos < len(raw):
        if pos + 8 > len(raw):
            raise ValueError('short chunk header')
        name, size = struct.unpack_from('<4sI', raw, pos)
        pos += 8
        end = pos + size
        if end + size % 2 > len(raw):
            raise ValueError('short chunk or missing padding')
        if name in (b'fmt ', b'data', b'fact'):
            if name in chunks:
                raise ValueError(f'duplicate {name!r}')
            chunks[name] = raw[pos:end]
        pos = end + size % 2
    if b'fmt ' not in chunks or b'data' not in chunks:
        raise ValueError('missing fmt or data')
    validate_fmt(chunks[b'fmt '])
    data = chunks[b'data']
    if len(data) % 8:
        raise ValueError('partial frame')
    if len(data) != frames * 8 or (b'fact' in chunks and
                                  chunks[b'fact'][:4] != struct.pack('<I', frames)):
        raise ValueError(f'frame count mismatch: expected {frames}, data has {len(data)//8}')
    peak = clipped = 0
    for i, (x,) in enumerate(struct.iter_unpack('<f', data)):
        if not math.isfinite(x):
            raise ValueError(f'nonfinite at frame/channel {divmod(i, 2)}')
        if abs(x) > peak:
            peak = abs(x)
        if abs(x) >= 1:
            clipped += 1
    if clipped:
        raise ValueError(f'clipping: {clipped} samples, peak={peak}')
    if not peak:
        raise ValueError('unexpected silence')
    return Wave(raw, data, dict(container_sha256=digest(raw), data_sha256=digest(data),
                                frames=frames, channels=2, rate=RATE, peak=peak, clipped=clipped))


def channel_slipped(a, b, channel):
    """Detect exact zero-padded shifts, including a crop at either edge."""
    def onset(stream):
        return next(((i, x) for i, x in enumerate(stream) if x), (None, None))

    offsets = range(channel * 4, len(a), 8)
    for order in (offsets, offsets[::-1]):
        left = (struct.unpack_from('<f', a, k)[0] for k in order)
        right = (struct.unpack_from('<f', b, k)[0] for k in order)
        i, x = onset(left)
        j, y = onset(right)
        # Different onset positions give a candidate displacement regardless
        # of amplitude. Check only the common duration; the null stays unshifted.
        if i != j and x == y and all(u == v for u, v in zip(left, right)):
            return True
    return False


def compare(a, b, mode):
    """Null at the original sample indices. Never align or scale the inputs."""
    if mode not in ('repeat', 'block', 'same-host', 'cross-host'):
        raise ValueError('unknown comparison mode')
    if len(a.data) != len(b.data):
        raise ValueError('frame count mismatch')
    kind = 'identical' if a.raw == b.raw else 'metadata-only'
    failure = 'repeat' if mode == 'repeat' and a.raw != b.raw else None
    first = None
    count = 0
    maximum = squares = 0.
    if a.data != b.data:
        kind = 'sample-data'
        # Count changed Float32 words, including a change of zero sign. Compute
        # the null on decoded values, so a sign-only difference still nulls.
        pairs = zip(struct.iter_unpack('<I', a.data), struct.iter_unpack('<I', b.data))
        for i, (left, right) in enumerate(pairs):
            if left != right:
                x, = struct.unpack_from('<f', a.data, 4 * i)
                y, = struct.unpack_from('<f', b.data, 4 * i)
                if first is None:
                    first = list(divmod(i, 2))
                count += 1
                maximum = max(maximum, abs(x - y))
                squares += (x - y) ** 2
        if mode == 'block':
            if maximum and (a.data[8:] == b.data[:-8] or a.data[:-8] == b.data[8:]
                            or any(channel_slipped(a.data, b.data, c) for c in (0, 1))):
                failure = 'alignment'
            elif maximum > TOLERANCE:
                failure = 'sample delta'
        elif mode != 'repeat':
            failure = 'sample bits'
    return dict(mode=mode, kind=kind, failure=failure, first=first, count=count,
                max_abs=maximum, rms_null=math.sqrt(squares / (len(a.data) // 4)))


def source_bytes():
    # One impulse, silence, then a decaying triangle drum hit. Integer-only PCM16.
    samples = [16384] + [0] * 4095
    samples.extend((abs(i % 192 - 96) - 48) * (12288 - i) // 24 for i in range(12288))
    pcm = struct.pack('<16384h', *samples)
    return (struct.pack('<4sI4s4sIHHIIHH4sI', b'RIFF', 36 + len(pcm), b'WAVE', b'fmt ',
                        16, 1, 1, RATE, RATE * 2, 2, 16, b'data', len(pcm)) + pcm)


def ident(number):
    return str(uuid.UUID(int=number, version=4))


def clip(number, start, length, offset=4096, gain=0):
    return dict(id=ident(100 + number), media=ident(1), start_ticks=start, length_ticks=length,
                source_offset_frames=offset, name='Hit', gain_db=gain, fade_shape='linear',
                fade_in_ticks=0, fade_out_ticks=0)


def track(clips, devices=(), number=0):
    return dict(id=ident(10 + number), name='Mono', color='#657CAB', kind='audio', clips=clips,
                mute=False, solo=False, pan=0, volume_db=0, devices=devices)


def projects():
    # name, tempo, tracks, expected number of stereo frames (not read from CLI).
    yield 'gain', 120, [track([clip(0, 20, 480, gain=-6)])], 12500
    pulse = clip(0, 960, 80, offset=0)
    yield 'impulse', 120, [track([pulse])], 26000
    comp = dict(type='builtin.compressor', id=ident(2), enabled=True,
                params=dict(threshold_db=-28, ratio=6, attack_ms=1, release_ms=50))
    yield 'compressor', 120, [track([clip(0, 20, 480)], [comp])], 12500
    state = struct.pack('<4sIQdI', b'RZTP', 1, 0, .5, 64)
    plugin = dict(type='clap', id=ident(3), instance=ident(4), enabled=True, params={},
                  plugin_id='org.rizzdaw.test-plugin', plugin_name='RizzDAW Test Plugin',
                  state_b64=base64.b64encode(state).decode('ascii'))
    yield 'plugin', 120, [track([pulse], [plugin]), track([clip(1, 960, 80, 0)], number=1)], 26000
    yield 'overlap', 120, [track([clip(0, 20, 480), clip(1, 41, 20, offset=0)])], 12500
    lane = track([clip(0, 20, 480)])
    lane['org.rizzdaw.mix'] = dict(version=1, role='Track', output=None, send=None, send_db=-12,
                                   duck_from=None, duck_db=0, position=None, volume=[], cutoff=[],
                                   pan=[dict(tick=t, value=v) for t, v in [(0, -1), (83, 1), (401, 0)]])
    yield 'automation', 120, [lane], 12500
    # 4 frames per tick. Retrigger exactly on multiples of all five callback sizes.
    hits = [clip(i, t, 8) for i, t in enumerate((64, 80, 120, 128, 1024))]
    yield 'drums', 750, [track(hits)], 4128


def write_json(path, obj):
    path.write_bytes(json.dumps(obj, sort_keys=True, indent=2, allow_nan=False).encode('utf-8'))


def fixtures(folder, examples):
    folder.mkdir()
    (folder / 'media.wav').write_bytes(source_bytes())
    media = dict(id=ident(1), abs_path='media.wav', rel_path='media.wav', channels=1, rate=RATE,
                 frames=16384, blake3='f67d55ee55f63bf3d42d9b5d29e8ccfa0cf55e29d071fc4c35c657c97133046e')
    cases = {}
    for name, tempo, tracks, frames in projects():
        project = dict(title=name, id=ident(0), created_utc='2026-01-01T00:00:00Z',
                       modified_utc='2026-01-01T00:00:00Z', ppq=960, tempo_bpm=tempo,
                       sample_rate_hint=RATE, extensions={}, master=dict(volume_db=0, devices=[]),
                       loop=dict(enabled=False, start_ticks=0, end_ticks=3840),
                       media=[media], tracks=tracks)
        path = folder / f'{name}.rizz.json'
        write_json(path, dict(rizz='project', schema_version=1, app_version='0.1.0', project=project))
        cases[name] = (path, frames, [])
    if examples is not None:
        gravity = folder / 'gravity'
        shutil.copytree(examples / 'showcase/gravity', gravity,
                        ignore=shutil.ignore_patterns('*.rizzpeaks'))
        cases['gravity'] = (gravity / 'Gravity.rizz.json', 160000, ['--range', '2'])
    return cases


def scan_fixture(cli, binary, folder, env):
    # Use only the supplied test plugin. Do not enumerate installed plugins.
    plugin = folder / 'fixture.clap'
    shutil.copyfile(binary, plugin)
    report = folder / 'probe.json'
    subprocess.run([cli, 'scan-plugins', '--one', plugin, '--out', report],
                   env=env, check=True, timeout=30)
    result = json.loads(report.read_bytes())['result']
    if result['kind'] != 'ok' or [p['id'] for p in result['plugins']] != ['org.rizzdaw.test-plugin']:
        raise ValueError('expected only rizz-test-plugin')
    stat = plugin.stat()
    entry = dict(path=str(plugin), size=stat.st_size, mtime_ns=stat.st_mtime_ns, status=result)
    cache = folder / 'cache.json'
    write_json(cache, dict(format_version=1, entries=[entry]))
    return cache


def check_signal(name, wave):
    # Independent expectations from the media, pan law, clip timing and CLAP state.
    if name in ('impulse', 'plugin'):
        frame, gain = (24000, 1) if name == 'impulse' else (24064, 1.5)
        target = gain * .5 / math.sqrt(2)
        for i, (x,) in enumerate(struct.iter_unpack('<f', wave.data)):
            expected = target if i // 2 == frame else 0.
            if abs(x - expected) > TOLERANCE:
                raise ValueError(f'{name} alignment/gain at frame/channel {divmod(i, 2)}')
    if name == 'gain':
        expected = .75 * 10 ** (-6 / 20) / math.sqrt(2)
        if abs(struct.unpack_from('<f', wave.data, 500 * 8)[0] - expected) > TOLERANCE:
            raise ValueError('incorrect gain at frame 500')
    if name == 'drums':
        onsets = [i for i, (x, _) in enumerate(struct.iter_unpack('<ff', wave.data))
                  if x > .74 / math.sqrt(2)]
        if onsets != [256, 320, 480, 512, 4096]:
            raise ValueError('drum hit alignment')
    if name == 'automation':
        start = struct.unpack_from('<ff', wave.data, 500 * 8)
        later = struct.unpack_from('<ff', wave.data, 2400 * 8)
        if not (start[0] > start[1] and later[0] < later[1]):
            raise ValueError('missing pan movement')
    if name == 'overlap':
        # Tick 41: later impulse takes over; tick 61: underlying hit resumes.
        expected = .5 / math.sqrt(2)
        impulse = struct.unpack_from('<ff', wave.data, 1025 * 8)
        silence = struct.iter_unpack('<f', wave.data[1026 * 8:1525 * 8])
        resume = struct.unpack_from('<ff', wave.data, 1525 * 8)
        if (any(abs(x - expected) > TOLERANCE for x in impulse)
                or any(x != 0. for x, in silence) or not all(resume)):
            raise ValueError('incorrect overlap boundaries')


def sources(folder):
    return {p.relative_to(folder).as_posix(): digest(p.read_bytes())
            for p in folder.rglob('*') if p.suffix.lower() in ('.json', '.wav')}


def reference(folder, current, mode):
    report = json.loads((folder / 'report.json').read_bytes())
    if report['status'] != 'pass' or report['baseline'] is not None:
        raise ValueError('need a successful standalone serial capture')
    keys = ['settings', 'sources']
    if mode == 'same-host':
        keys.extend(['host', 'plugin_sha256'])
    for key in keys:
        if report[key] != current[key]:
            raise ValueError(f'baseline mismatch: {key}')
    return report


def capture(args):
    folder = args.output.resolve()
    folder.mkdir(parents=True, exist_ok=False)
    src = folder / 'src'
    cases = fixtures(src, None if args.generated_only else args.examples)
    mode = 'cross-host' if args.cross_host else 'same-host'
    cli = args.cli.resolve(strict=True)
    settings = dict(profile=args.profile, blocks=list(BLOCKS), rate=RATE, format='Float32',
                    cases={k: [n, flags] for k, (_, n, flags) in cases.items()})
    report = dict(revision=args.revision, cli_sha256=digest(cli.read_bytes()),
                  plugin_sha256=digest(args.plugin.read_bytes()), host=platform.platform() + '/' + platform.node(),
                  status='running', baseline=None, settings=settings, sources=sources(src),
                  renders={}, comparisons=[], failures=[])
    if args.baseline:
        base = reference(args.baseline, report, mode)
        report['baseline'] = {k: base[k] for k in ('revision', 'cli_sha256', 'host', 'plugin_sha256')}
    env = dict(os.environ, LOCALAPPDATA=str(folder), XDG_DATA_HOME=str(folder), CLAP_PATH=str(folder))

    def record(label, a, b, comparison):
        result = dict(label=label, **compare(a, b, comparison))
        report['comparisons'].append(result)
        if result['failure']:
            report['failures'].append(f"{comparison}/{label}: {result['failure']}")
        if result['kind'] != 'identical':
            print(json.dumps(result), flush=True)

    try:
        cache = scan_fixture(cli, args.plugin, folder, env)
        for name, (project, frames, flags) in cases.items():
            waves = {}
            for block in BLOCKS:
                label = f'{name}-{block}'
                for run in (1, 2):
                    path = folder / f'{label}-{run}.wav'
                    command = [cli, 'render', project, path, '--block', str(block),
                               '--rate', str(RATE), '--plugin-cache', cache, *flags]
                    start = time.monotonic()
                    subprocess.run(command, env=env, stdout=subprocess.DEVNULL, check=True)
                    seconds = time.monotonic() - start
                    wave = parse(path.read_bytes(), frames)
                    report['renders'][path.name] = dict(seconds=seconds, **wave.stats)
                    if run == 1:
                        waves[block] = wave
                        if args.baseline:
                            old = parse((args.baseline / path.name).read_bytes(), frames)
                            if old.stats['container_sha256'] != base['renders'][path.name]['container_sha256']:
                                raise ValueError(f'baseline file changed: {path.name}')
                            record(label, old, wave, mode)
                        try:
                            check_signal(name, wave)
                        except ValueError as error:
                            report['failures'].append(f'{label}: {error}')
                    else:
                        record(label, waves[block], wave, 'repeat')
            for a, b in itertools.combinations(BLOCKS, 2):
                record(f'{name}-{a}/{b}', waves[a], waves[b], 'block')
            print(name, frames, waves[512].stats['data_sha256'], flush=True)
        if sources(src) != report['sources']:
            raise ValueError('source bytes changed during capture')
    except (ValueError, OSError, subprocess.SubprocessError, KeyError) as error:
        report['failures'].append(str(error))
    report['status'] = 'fail' if report['failures'] else 'pass'
    write_json(folder / 'report.json', report)
    for failure in report['failures']:
        print(failure, file=sys.stderr)
    print(report['status'], len(report['renders']), 'renders,', len(report['comparisons']), 'comparisons')
    return int(bool(report['failures']))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cli', type=Path)
    parser.add_argument('output', type=Path, help='new directory for sources, WAVs and report.json')
    parser.add_argument('--revision', required=True, help='CLI build SHA')
    parser.add_argument('--profile', required=True, help='compiler profile and flags, identical for both')
    parser.add_argument('--plugin', type=Path, required=True, help='trusted rizz-test-plugin build ONLY')
    parser.add_argument('--examples', type=Path, default=Path('examples'))
    parser.add_argument('--generated-only', action='store_true', help='quick diagnostic: omit Gravity')
    parser.add_argument('--baseline', type=Path, help='compare with this existing serial capture')
    parser.add_argument('--cross-host', action='store_true', help='compare different hosts; still fail bit drift')
    args = parser.parse_args()
    if args.cross_host and not args.baseline:
        parser.error('--cross-host requires --baseline')
    try:
        return capture(args)
    except (OSError, ValueError, KeyError) as error:
        parser.error(str(error))


if __name__ == '__main__':
    sys.exit(main())
