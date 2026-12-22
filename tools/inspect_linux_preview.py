#!/usr/bin/env python3
"""Read-only Studio Linux preview1 verification. Supply a trusted archive SHA-256
and either the separate build receipt or both preserved binary SHA-256 values.
Requires local Git objects; never extracts, launches, or loads archive members.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tarfile
import zlib

ROOT = Path(__file__).resolve().parents[1]
SOURCE = '0baab77ecffe394c8d6ac7697ab7958d112ef2d9'
TREE = '963200dd65c4210f7fc637d6cffc4ebb202ad229'
EPOCH = 1797888516
README_BLOB = 'eaf12656aca9c3ad2048b572f46a4947e5b69a55'  # 7ff70542:tools/linux_studio_readme.txt
TARGET = 'x86_64-unknown-linux-gnu'
VERSION = '0.9.2'
NAME = 'rizzdaw-studio-0.9.2-linux-x86_64-preview1'
DEMOS = {'night-market/Night Market.rizz.json': 38, 'afterglow/Afterglow-Mix.rizz.json': 4}
PROGRAMS = ('studio', 'rizzdaw-cli')
NOTICES = ('THIRD_PARTY_LICENSES.md', 'THIRD_PARTY_LICENSES_RUNE.md')
# Whitespace-normalized grants, starting with the copyright line. Sources:
# check_rune_notices.py MIDIR_LICENSE and experimental/rune/about.toml's pinned MIT license.
MIT = {'midir 0.11.2': 'aaa400631d40ab1213e541565f35269e259c92c54c343cc3572121dda22a353d',
       'rune 0.0.1': 'ca724c3b7f9e0b408ca1f530436d98ee3daa775cb5e67017eabd7047f1bfa52d'}
SMALL = ('manifest.json', 'SHA256SUMS', 'READ-ME-FIRST.txt')
CHUNK = 64 * 1024
MAX_NOTICE = 4 * 1024**2
MAX_ARCHIVE = 1024**3


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def git_object(kind, spec):
    # Only constant pins and paths from the pinned projects reach Git. Disable
    # replacements and lazy fetching, including on older partial clones.
    env = dict(os.environ, GIT_NO_REPLACE_OBJECTS='1', GIT_NO_LAZY_FETCH='1', GIT_ALLOW_PROTOCOL='')
    with subprocess.Popen(['git', 'cat-file', kind, spec], cwd=ROOT, env=env,
                          stdout=subprocess.PIPE) as proc:
        data = proc.stdout.read(2 * 1024**2 + 1)
        require(len(data) <= 2 * 1024**2, 'oversized pinned object')
        require(proc.wait() == 0, f'missing pinned object: {spec}')
        return data


def references():
    commit = git_object('commit', SOURCE)
    require(commit.startswith(f'tree {TREE}\n'.encode()), 'wrong source tree')
    paths = ['LICENSE-MIT', 'LICENSE-APACHE']
    refs = {}
    for project, count in DEMOS.items():
        path = 'examples/' + project
        folder = path.rsplit('/', 1)[0]
        data = git_object('blob', f'{TREE}:{path}')
        refs[path] = len(data), sha(data)
        names = {m['rel_path'] for m in json.loads(data)['project']['media']}
        require(len(names) == count and all(re.fullmatch(r'[a-z0-9-]+\.wav', n) for n in names),
                f'unexpected pinned media: {project}')
        paths.extend(f'{folder}/{n}' for n in ['README.md', *sorted(names)])
    for path in paths:
        data = git_object('blob', f'{TREE}:{path}')
        refs[path] = len(data), sha(data)
    return refs


def regular(path, limit):
    require(stat.S_ISREG(path.lstat().st_mode), f'expected regular file: {path}')
    require(0 < path.stat().st_size <= limit, f'invalid file size: {path}')


def read_small(path, limit):
    regular(path, limit)
    with path.open('rb') as f:
        data = f.read(limit + 1)
    require(len(data) <= limit, f'oversized file: {path}')
    return data


def unique(pairs):
    result = dict(pairs)
    require(len(result) == len(pairs), 'duplicate JSON key')
    return result


def build_receipts(receipt, studio_sha256, cli_sha256):
    if receipt is None:
        programs = {'studio': {'sha256': studio_sha256}, 'rizzdaw-cli': {'sha256': cli_sha256}}
    else:
        require(studio_sha256 is None and cli_sha256 is None, 'choose receipt or binary hashes')
        doc = json.loads(read_small(receipt, CHUNK), object_pairs_hook=unique)
        require((doc['source'], doc['tree'], doc['target']) == (SOURCE, TREE, TARGET), 'wrong build pin')
        programs = doc['programs']
        require(set(programs) == set(PROGRAMS), 'wrong programs in receipt')
        for name in PROGRAMS:
            item = programs[name]
            require(type(item['bytes']) is int and 'needed' in item and 'glibc' in item,
                    f'incomplete receipt: {name}')
    for name in PROGRAMS:
        require(re.fullmatch('[0-9a-f]{64}', programs[name]['sha256'] or ''),
                f'missing or invalid SHA-256 receipt: {name}')
    return programs


class Archive:
    """One bounded gzip stream, hashing exactly the compressed bytes inspected."""
    def __init__(self, raw):
        self.raw = raw
        self.gz = zlib.decompressobj(16 + zlib.MAX_WBITS)
        self.digest = hashlib.sha256()
        self.offset = 0

    def read(self, size):
        self.offset += size
        require(self.offset <= MAX_ARCHIVE, 'tar size limit')
        data = bytearray()
        while len(data) < size and not self.gz.eof:
            block = self.gz.unconsumed_tail
            if not block:
                block = self.raw.read(CHUNK)
                require(block and self.raw.tell() <= MAX_ARCHIVE, 'truncated or oversized gzip')
                self.digest.update(block)
            data.extend(self.gz.decompress(block, size - len(data)))
        return data

    def zeros(self, size):
        require(self.read(size) == bytes(size), 'unexpected tar member, truncation or padding')

    def finish(self, expected):
        self.zeros(1024)
        self.zeros(-self.offset % tarfile.RECORDSIZE)
        require(not self.read(1) and not self.gz.unused_data and not self.raw.read(1), 'trailing archive data')
        require(self.digest.hexdigest() == expected, 'archive SHA-256 mismatch')

    def header(self, path, directory):
        # All approved names fit one GNU header. Reconstruct it instead of
        # allowing a tar parser to follow links or consume arbitrary PAX,
        # long-name or sparse extensions before handing us a member.
        block = self.read(512)
        require(re.fullmatch(rb'[0-7]{11}', block[124:135]), f'missing/invalid header: {path}')
        info = tarfile.TarInfo(NAME + ('/' + path if path else ''))
        info.type = tarfile.DIRTYPE if directory else tarfile.REGTYPE
        info.mode = 0o755 if directory or path in PROGRAMS else 0o644
        info.mtime = EPOCH
        info.size = 0 if directory else int(block[124:135], 8)
        require(block == info.tobuf(tarfile.GNU_FORMAT), f'unexpected header: {path or NAME}')
        return info.size


def check_notice(path, payload):
    gui = path == NOTICES[1]
    doc = payload.decode('utf-8').replace('\r\n', '\n')
    title = 'Rune Studio' if gui else 'RizzDAW'
    require(doc.startswith(f'# {title} third-party notices\n') and len(doc) > 2000 and '\0' not in doc
            and not re.search(r'file://|/(?:home|Users)/[^/\s]+/', doc), f'invalid notice: {path}')
    missing = ({'alsa 0.11.0', 'cpal 0.18.2', 'wgpu 30.0.2', 'midir 0.11.2', 'rune 0.0.1'} if gui else
               {'serde 1.0.228', 'blake3 1.8.9', 'hound 3.5.1'})
    # Match rows only to their own fenced license, never another MIT section.
    parts = doc.split('\n~~~~\n')
    require(len(parts) > 1 and len(parts) % 2 == 1, f'unbalanced license fences: {path}')
    for rows, text in zip(parts[::2], parts[1::2]):
        _, marker, section = ('\n' + rows).rpartition('\n### ')
        heading, _, body = section.partition('\n')
        if not marker or not text.strip():
            continue
        for crate in missing.copy():
            if not re.search(rf'(?m)^- `{re.escape(crate)}`$', body):
                continue
            if crate in MIT:
                if len(text) > 8192 or not re.search(r'\bMIT\b', heading, re.I):
                    continue
                # The locked grant can carry a title before its copyright.
                grant = ' '.join(text[text.find('Copyright (c)'):].split())
                if sha(grant.encode()) != MIT[crate]:
                    continue
            missing.remove(crate)
    require(not missing, f'missing attribution or grant in {path}: {sorted(missing)}')


def check_manifest(data, receipts, digests, sizes):
    programs = json.loads(data, object_pairs_hook=unique)['programs']
    require(set(programs) == set(PROGRAMS), 'unexpected manifest programs')
    for name in PROGRAMS:
        entry, receipt = programs[name], receipts[name]
        require(set(entry) == {'sha256', 'needed', 'glibc'} and
                entry['sha256'] == digests[name] == receipt['sha256'], f'binary SHA-256 mismatch: {name}')
        if 'bytes' in receipt:
            require(receipt['bytes'] == sizes[name] and all(receipt[k] == entry[k] for k in entry),
                    f'build receipt mismatch: {name}')
        libs = entry['needed']
        require(isinstance(libs, list) and 'libc.so.6' in libs and libs == sorted(set(libs)) and
                all(re.fullmatch(r'[a-zA-Z0-9_+.-]+', lib) for lib in libs) and
                re.fullmatch(r'2\.[0-9]{1,3}(?:\.[0-9]{1,3})?', entry['glibc']), f'invalid ABI: {name}')
    floor = max((programs[n]['glibc'] for n in PROGRAMS), key=lambda s: tuple(map(int, s.split('.'))))
    expected = dict(schema=1, channel='private-preview', version=VERSION, target=TARGET, source=SOURCE,
                    tree=TREE, programs=programs, demos=DEMOS, glibc_symbols=floor)
    require(data == (json.dumps(expected, sort_keys=True, indent=2) + '\n').encode(), 'manifest mismatch')
    return expected


def inspect(archive, expected, receipts, notices=None):
    require(re.fullmatch('[0-9a-f]{64}', expected), 'invalid archive SHA-256')
    regular(archive, MAX_ARCHIVE)
    refs = references()
    dirs = {'', 'examples', 'examples/night-market', 'examples/afterglow'}
    paths = dirs.union(refs, PROGRAMS, NOTICES, SMALL)
    digests, sizes, texts = {}, {}, {}
    with archive.open('rb') as raw:
        stream = Archive(raw)
        for path in sorted(paths, key=Path):
            size = stream.header(path, path in dirs)
            if path in dirs:
                continue
            sizes[path] = size
            if path in refs:
                require(size == refs[path][0], f'pinned size mismatch: {path}')
            elif path in SMALL or path in NOTICES:
                require(size <= (MAX_NOTICE if path in NOTICES else CHUNK), f'oversized metadata: {path}')
            digest = hashlib.sha256()
            data = bytearray()
            for start in range(0, size, CHUNK):
                count = min(CHUNK, size - start)
                block = stream.read(count)
                require(len(block) == count, f'truncated: {path}')
                digest.update(block)
                if path in SMALL or path in NOTICES:
                    data.extend(block)
                if path in PROGRAMS and start == 0:
                    require(len(block) >= 64 and block[:7] == b'\x7fELF\x02\x01\x01' and
                            block[16:20] in (b'\x02\0>\0', b'\x03\0>\0'), f'not x86-64 ELF: {path}')
            stream.zeros(-size % 512)
            digests[path] = digest.hexdigest()
            require(size > 0, f'empty payload: {path}')
            if path in refs:
                require(digests[path] == refs[path][1], f'pinned content mismatch: {path}')
            elif path in SMALL:
                texts[path] = data
            elif path in NOTICES:
                check_notice(path, data)
                if notices is not None:
                    require(data == read_small(notices / path, MAX_NOTICE), f'notice receipt mismatch: {path}')
        stream.finish(expected)
        compressed = raw.tell()
    sums = ''.join(f'{digest}  {path}\n' for path, digest in digests.items() if path != 'SHA256SUMS')
    require(texts['SHA256SUMS'] == sums.encode(), 'embedded SHA256SUMS mismatch')
    manifest = check_manifest(texts['manifest.json'], receipts, digests, sizes)
    readme = git_object('blob', README_BLOB).replace(b'@GLIBC@', manifest['glibc_symbols'].encode())
    require(texts['READ-ME-FIRST.txt'] == readme, 'preview instructions mismatch')
    return dict(manifest, sha256=expected, bytes=compressed, files=len(digests),
                notices={p: digests[p] for p in NOTICES}, binary_bytes={p: sizes[p] for p in PROGRAMS})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=Path)
    parser.add_argument('--sha256', required=True, help='independently recorded archive digest')
    parser.add_argument('--receipt', type=Path, help='trusted studio_build_receipt.py receipt.json')
    parser.add_argument('--studio-sha256', help='legacy build receipt: Studio digest')
    parser.add_argument('--cli-sha256', help='legacy build receipt: CLI digest')
    parser.add_argument('--notices', type=Path, help='also compare with original generated notices directory')
    args = parser.parse_args()
    try:
        receipts = build_receipts(args.receipt, args.studio_sha256, args.cli_sha256)
        result = inspect(args.archive, args.sha256, receipts, args.notices)
    except (OSError, ValueError, KeyError, TypeError, RecursionError, zlib.error) as exc:
        sys.exit(f'FAIL: {exc}')
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == '__main__':
    main()
