#!/usr/bin/env python3
"""Compare existing Tidemarks CLI and Studio deliveries. Never invokes a renderer."""

import argparse
from contextlib import ExitStack
import hashlib
import io
import json
import math
from pathlib import Path
import struct
import sys


RATE, FRAMES = 48000, 6720000
MASTER = 'Master.wav'
NAMES = (MASTER, '01 - Drift.wav', '02 - Plumb.wav', '03 - Shingle.wav',
         '04 - Skiff.wav', '05 - Flint.wav')
BLOCK = 32768
GUID_SUFFIX = bytes.fromhex('00001000800000aa00389b71')


def require(ok, message):
    if not ok:
        raise ValueError(message)


def read_exact(stream, size):
    data = stream.read(size)
    require(len(data) == size, 'truncated WAV')
    return data


def header(stream, frames):
    """Locate audio without assuming the CLI and Studio use the same header."""
    end = stream.seek(0, 2)
    stream.seek(0)
    riff, length, wave = struct.unpack('<4sI4s', read_exact(stream, 12))
    require((riff, wave, length + 8) == (b'RIFF', b'WAVE', end), 'invalid RIFF/WAVE length or type')
    chunks = {}
    while stream.tell() < end:
        key, size = struct.unpack('<4sI', read_exact(stream, 8))
        start = stream.tell()
        following = start + size + (size & 1)
        require(following <= end, 'chunk exceeds RIFF boundary')
        if key in (b'fmt ', b'data', b'fact'):
            require(key not in chunks, f'duplicate {key!r} chunk')
            chunks[key] = (start, size)
        stream.seek(following)
    require(b'fmt ' in chunks and b'data' in chunks, 'missing fmt or data')
    start, size = chunks[b'fmt ']
    require(size in (16, 18, 40), 'unsupported fmt length')
    stream.seek(start)
    fmt = read_exact(stream, size)
    tag, channels, rate, byte_rate, align, bits = struct.unpack_from('<HHIIHH', fmt)
    if tag == 0xfffe:
        require(size == 40, 'incomplete extensible format')
        extra, valid, mask, tag = struct.unpack_from('<HHII', fmt, 16)
        require(extra == 22 and valid == bits and mask in (0, 3) and fmt[28:] == GUID_SUFFIX,
                'unexpected extensible sample type, valid bits or stereo layout')
    else:
        require(size == 16 or fmt[16:] == b'\0\0', 'unsupported format extension')
    encoding = {(3, 32): 'float32', (1, 24): 'pcm24', (1, 16): 'pcm16'}.get((tag, bits))
    require(encoding, f'unsupported WAV encoding tag={tag} bits={bits}')
    require(channels == 2 and rate == RATE, 'expected stereo 48000 Hz')
    require(align == bits // 4 and byte_rate == rate * align, 'invalid frame stride or byte rate')
    offset, length = chunks[b'data']
    require(length == frames * align, f'expected {frames} complete stereo frames')
    if b'fact' in chunks:
        start, size = chunks[b'fact']
        stream.seek(start)
        require(size >= 4 and struct.unpack('<I', read_exact(stream, 4))[0] == frames,
                'fact frame count disagrees with data')
    return encoding, align, offset


def samples(data, encoding):
    if encoding == 'float32':
        values = struct.unpack(f'<{len(data) // 4}f', data)
        require(all(map(math.isfinite, values)), 'nonfinite float sample')
        return values
    if encoding == 'pcm16':
        return [x / 32768 for x in struct.unpack(f'<{len(data) // 2}h', data)]
    # Packed little-endian PCM24: the high two bytes supply the sign.
    return [(hi * 256 + lo) / 8388608 for lo, hi in struct.iter_unpack('<Bh', data)]


class Audio:
    def __init__(self, stream, frames):
        self.stream = stream
        self.encoding, self.align, self.offset = header(stream, frames)
        self.frames = frames
        self.file_hash = hashlib.sha256()
        self.payload_hash = hashlib.sha256()
        self.peak = 0.0
        stream.seek(0)
        while stream.tell() < self.offset:
            self.file_hash.update(read_exact(stream, min(1 << 16, self.offset - stream.tell())))

    def block(self, count):
        data = read_exact(self.stream, self.align * count)
        self.file_hash.update(data)
        self.payload_hash.update(data)
        values = samples(data, self.encoding)
        self.peak = max(self.peak, max(values), -min(values))
        return data, values

    def result(self):
        for chunk in iter(lambda: self.stream.read(1 << 16), b''):
            self.file_hash.update(chunk)
        # TPDF on digital silence can produce -1, 0 or +1 PCM code.
        floor = {'float32': 0., 'pcm24': 1 / 8388608, 'pcm16': 1 / 32768}[self.encoding]
        return dict(encoding=self.encoding, rate=RATE, channels=2, frames=self.frames,
                    peak=self.peak, signal_detected=self.peak > floor,
                    sha256=self.file_hash.hexdigest(), payload_sha256=self.payload_hash.hexdigest())


class Difference:
    def __init__(self, left, right):
        self.same_format = left.encoding == right.encoding
        self.align = left.align
        self.frames = left.frames
        self.first = None
        self.peak = 0.0
        self.squares = 0.0

    def add(self, start, left, right):
        raw_a, a = left
        raw_b, b = right
        if self.same_format and raw_a == raw_b:
            return
        if self.first is None and self.same_format:
            # Preserve differences such as IEEE +0 versus -0.
            byte = next(i for i, (x, y) in enumerate(zip(raw_a, raw_b)) if x != y)
            self.first = start + byte // self.align
        residual = [x - y for x, y in zip(a, b)]
        if self.first is None:
            for i, value in enumerate(residual):
                if value:
                    self.first = start + i // 2
                    break
        self.peak = max(self.peak, max(residual), -min(residual))
        self.squares += math.fsum(x * x for x in residual)

    def result(self, limits):
        rms = math.sqrt(self.squares / (2 * self.frames))
        exact = self.same_format and self.first is None
        within = limits is not None and self.peak <= limits[0] and rms <= limits[1]
        return dict(same_encoding=self.same_format, exact_payload=exact,
                    first_differing_frame=self.first, peak_residual=self.peak, rms_residual=rms,
                    verdict='exact' if exact else 'within_tolerance' if within else 'different')


def compare(streams, frames=FRAMES, limits=None):
    """Read corresponding files in lockstep, one block per input at a time."""
    audio = {key: Audio(stream, frames) for key, stream in streams.items()}
    pairs = {}
    if 'cli' in audio:
        pairs['cli_vs_native'] = ('cli', 'native', limits)
    if 'repeat' in audio:
        pairs['native_vs_repeat'] = ('native', 'repeat', None)
    differences = {key: Difference(audio[a], audio[b]) for key, (a, b, _) in pairs.items()}
    for start in range(0, frames, BLOCK):
        blocks = {key: item.block(min(BLOCK, frames - start)) for key, item in audio.items()}
        for key, (a, b, _) in pairs.items():
            differences[key].add(start, blocks[a], blocks[b])
    files = {key: item.result() for key, item in audio.items()}
    checks = {key: differences[key].result(tol) for key, (_, _, tol) in pairs.items()}
    return dict(files=files, comparisons=checks)


def delivery(folder):
    require(folder.is_dir() and not folder.is_symlink(), 'expected a delivery directory')
    names = {p.name for p in folder.iterdir() if p.suffix.lower() == '.wav'}
    require(names == set(NAMES), f'expected six Tidemarks WAVs; missing {sorted(set(NAMES) - names)}, '
                                 f'{len(names - set(NAMES))} unexpected WAV(s)')
    return {name: folder / name for name in NAMES}


def reported_inputs(output, a, b):
    """Resolve only the directories returned by the two tracked exports."""
    folders = []
    generation = None
    for report in (a, b):
        require(isinstance(report, dict) and report.get('version') == 1
                and report.get('verified_against_encoder') is True
                and report.get('rate') == RATE and report.get('frames') == FRAMES
                and report.get('end_tick') == 215040
                and report.get('format') == 'stereo_float32_le',
                'expected verified Tidemarks rune_delivery JSON')
        digest = report.get('project_blake3')
        require(isinstance(digest, str) and len(digest) == 64
                and all(c in '0123456789abcdef' for c in digest), 'invalid project digest')
        require(generation in (None, digest), 'different project generations')
        generation = digest
        path = report.get('directory')
        require(isinstance(path, str) and Path(path).is_absolute(), 'missing published directory')
        folders.append(Path(path))
    require(folders[0] != folders[1], 'reused delivery directory')
    return output / 'Tidemarks.wav', *folders


def inspect(cli, native, repeat, limits):
    sets = {'native': delivery(native)}
    if repeat is not None:
        sets['repeat'] = delivery(repeat)
    seen = set()
    results = {}
    for name in NAMES:
        paths = {key: files[name] for key, files in sets.items()}
        if name == MASTER:
            paths['cli'] = cli
        with ExitStack() as stack:
            streams = {}
            for key, path in paths.items():
                require(path.is_file() and not path.is_symlink(), f'{key} {name}: expected regular file')
                stat = path.stat()
                identity = (stat.st_dev, stat.st_ino)
                require(identity not in seen, f'{key} {name}: reused input file')
                seen.add(identity)
                streams[key] = stack.enter_context(path.open('rb'))
            try:
                results[name] = compare(streams, limits=limits)
            except ValueError as error:
                raise ValueError(f'{name}: {error}') from error
    return summarize(results, limits)


def summarize(results, limits):
    require(set(results) == set(NAMES), 'incomplete delivery')
    repeat = 'repeat' in results[MASTER]['files']
    for key in (['native', 'repeat'] if repeat else ['native']):
        formats = {item['files'][key]['encoding'] for item in results.values()}
        require(len(formats) == 1, f'{key}: mixed encodings within one delivery')
    passed = all(f['signal_detected'] for row in results.values() for f in row['files'].values())
    passed &= all(c['verdict'] != 'different' for row in results.values() for c in row['comparisons'].values())
    return dict(passed=passed, repeat_checked=repeat, master_peak_rms_limits=limits,
                delivery=results)


def self_test():
    root = Path.cwd()
    receipt = dict(version=1, verified_against_encoder=True, frames=FRAMES, rate=RATE,
                   end_tick=215040, format='stereo_float32_le', project_blake3='a' * 64,
                   directory=str(root / 'Rune Stems A'))
    second = dict(receipt, directory=str(root / 'Rune Stems B'))
    require(reported_inputs(root, receipt, second) == (
        root / 'Tidemarks.wav', root / 'Rune Stems A', root / 'Rune Stems B'), 'R5 input shape')
    for bad in [receipt, dict(second, project_blake3='b' * 64), dict(second, frames=1),
                dict(second, directory=''), dict(second, verified_against_encoder=False)]:
        try:
            reported_inputs(root, receipt, bad)
        except ValueError:
            continue
        raise ValueError('invalid repeat receipt accepted')

    def chunk(tag, data):
        return tag + struct.pack('<I', len(data)) + data + b'\0' * (len(data) % 2)

    def wav(payload, tag=3, bits=32, extended=False):
        align = bits // 4
        fmt = struct.pack('<HHIIHH', 65534 if extended else tag, 2, RATE, RATE * align, align, bits)
        if extended:
            fmt += struct.pack('<HHII', 22, bits, 3, tag) + GUID_SUFFIX
        elif tag == 3:
            fmt += b'\0\0'
        body = b'WAVE' + chunk(b'fmt ', fmt)
        if tag == 3 and not extended:
            body += chunk(b'fact', struct.pack('<I', 2))
        body += chunk(b'JUNK', b'x') + chunk(b'data', payload)
        return io.BytesIO(chunk(b'RIFF', body))

    data = struct.pack('<4f', -1., 0., .5, .25)
    changed = struct.pack('<4f', -1., 0., .5, 0.)
    row = compare(dict(cli=wav(data, extended=True), native=wav(data), repeat=wav(changed)), 2)
    files, checks = row['files'], row['comparisons']
    require(files['cli']['sha256'] != files['native']['sha256'], 'distinct containers')
    require(files['native']['payload_sha256'] == hashlib.sha256(data).hexdigest(), 'payload SHA')
    require(checks['cli_vs_native']['exact_payload'], 'header-independent comparison')
    diff = checks['native_vs_repeat']
    require(diff['first_differing_frame'] == 1 and diff['peak_residual'] == .25
            and diff['rms_residual'] == .125 and diff['verdict'] == 'different', 'residual')
    pcm = b''.join(x.to_bytes(3, 'little', signed=True) for x in (-8388608, 0, 4194304, 2097152))
    row = compare(dict(cli=wav(data), native=wav(pcm, 1, 24, True)), 2, (0., 0.))
    diff = row['comparisons']['cli_vs_native']
    require(not diff['same_encoding'] and diff['verdict'] == 'within_tolerance'
            and diff['first_differing_frame'] is None, 'mixed encodings')
    row = compare(dict(cli=wav(data), native=wav(changed), repeat=wav(data)), 2, (.25, .125))
    require(row['comparisons']['cli_vs_native']['verdict'] == 'within_tolerance'
            and row['comparisons']['native_vs_repeat']['verdict'] == 'different', 'strict repeat')
    row = compare(dict(native=wav(struct.pack('<4h', 0, -1, 1, 0), 1, 16)), 2)
    require(not row['files']['native']['signal_detected'], 'dither-only PCM')
    results = {}
    for name in NAMES:
        streams = dict(native=wav(data), repeat=wav(data))
        if name == MASTER:
            streams['cli'] = wav(data, extended=True)
        results[name] = compare(streams, 2)
    require(summarize(results, None)['passed'], 'aligned six-file repeat')
    silent = bytes(len(data))
    results[NAMES[-1]] = compare(dict(native=wav(silent), repeat=wav(silent)), 2)
    require(not summarize(results, None)['passed'], 'identical silent stems must fail')
    negative_zero = struct.pack('<4f', -1., -0., .5, .25)
    row = compare(dict(native=wav(data), repeat=wav(negative_zero)), 2)
    diff = row['comparisons']['native_vs_repeat']
    require(not diff['exact_payload'] and diff['first_differing_frame'] == 0
            and diff['peak_residual'] == 0, 'signed zero differs in payload only')
    for bad in [wav(struct.pack('<4f', 0., math.nan, 0., 1.)), wav(data[:-1]),
                io.BytesIO(wav(data).getvalue()[:-1])]:
        try:
            compare(dict(native=bad), 2)
        except ValueError:
            continue
        raise ValueError('malformed WAV accepted')
    print('Tidemarks in-memory WAV self-test passed')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cli', nargs='?', type=Path, help='CLI master WAV')
    parser.add_argument('native', nargs='?', type=Path, help='Studio Mix + stems folder')
    parser.add_argument('--repeat', type=Path, help='second Studio delivery; exact payloads required')
    parser.add_argument('--reports', nargs=3, type=Path, metavar=('CLI_OUTPUT', 'JSON_A', 'JSON_B'),
                        help='runner output directory and two rune_delivery stdout files')
    parser.add_argument('--tolerance', nargs=2, metavar=('PEAK', 'RMS'), type=float,
                        help='allow these linear residual limits for CLI vs Studio master only')
    parser.add_argument('--self-test', action='store_true', help='run tiny in-memory fixtures only')
    args = parser.parse_args()
    if args.self_test:
        if args.cli or args.native or args.repeat or args.tolerance or args.reports:
            parser.error('--self-test is standalone')
        self_test()
        return 0
    if args.reports:
        if args.cli or args.native or args.repeat or args.tolerance:
            parser.error('--reports requires an exact comparison and supplies all paths')
        output, a, b = args.reports
        try:
            args.cli, args.native, args.repeat = reported_inputs(
                output, json.loads(a.read_bytes()), json.loads(b.read_bytes()))
        except (OSError, ValueError) as error:
            parser.error(str(error))
    if not args.cli or not args.native:
        parser.error('provide CLI master WAV and Studio delivery directory')
    if args.tolerance and not all(math.isfinite(x) and x >= 0 for x in args.tolerance):
        parser.error('limits must be finite and nonnegative')
    try:
        report = inspect(args.cli, args.native, args.repeat, args.tolerance)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(json.dumps(report, indent=2, allow_nan=False))
    return 0 if report['passed'] else 1


if __name__ == '__main__':
    sys.exit(main())
