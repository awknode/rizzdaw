#!/usr/bin/env python3
"""Verify the reviewed vendor/cpal file set and bytes offline (Python 3.8+)."""

import argparse
from hashlib import sha256
import io
from pathlib import Path
import stat
import sys
import tarfile


VENDOR = Path(__file__).resolve().parents[1] / 'vendor' / 'cpal'
ARCHIVE = '6f02e8d0327b42d3e2e4ab2119af397344eb9fc54a34bf0ddeaa1277af8681f1'
# Every file except these reviewed deltas belongs to one fixed upstream set.
UNCHANGED = '6eac9dc2e180b0922545bee446cb17406b9296d7d38173d0eba05c205f2d1f8b'
LOCAL = {
    '.cargo-ok': 'afbf9d0f3560b0fd7795e81c42a0a79ee6b6fc67e064f77826aee642cad28d91',
    'RIZZDAW-PATCHES.md': '6a71497052832e4edea121ae1b646885e09d2ce3bdef0d4a436b50f25a521fc2',
    'src/lib.rs': '5fbf1c89e4734856b2b45a2fc05922664582145cc4a719c0fb3bb31bf1ccf6d0',
    'src/capture_start.rs': '1bc67ab1c4b1baac2565405c615aee8d3f382eeaf89aa8ba680c12a01e4d9c0b',
    'src/host/mod.rs': '46b479c71cad99aafa0feea207072a7b43a3789a9f4e3a8c6d07a6404892329a',
    'src/host/wasapi/device.rs': 'c556bd4be7de25b945ca838eaf0805f4786f8eb8028bcd7284ce9e55d6fcd894',
    'src/host/wasapi/stream.rs': 'acaf1c69061f04e1aaf1686be8b2f23eb65ab3b7957fc71836f5261365e75151',
}


def collect(path):
    # Don't let links (including Windows junctions) alias an approved path.
    info = path.lstat()
    if getattr(info, 'st_file_attributes', 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT:
        raise ValueError(f'reparse point: {path}')
    if stat.S_ISDIR(info.st_mode):
        for child in path.iterdir():
            yield from collect(child)
    elif stat.S_ISREG(info.st_mode):
        yield path.relative_to(VENDOR).as_posix(), sha256(path.read_bytes()).hexdigest()
    else:
        raise ValueError(f'not a regular file or directory: {path}')


def upstream(path):
    data = path.read_bytes()
    if sha256(data).hexdigest() != ARCHIVE:
        raise ValueError('cpal-0.18.2.crate SHA-256 mismatch')
    with tarfile.open(fileobj=io.BytesIO(data), mode='r:gz') as archive:
        return {
            member.name.split('/', 1)[1]: sha256(archive.extractfile(member).read()).hexdigest()
            for member in archive if member.isfile()
        }


def check(crate):
    files = dict(collect(VENDOR))
    if crate:
        expected = upstream(crate)
        del expected['Cargo.lock']
        expected.update(LOCAL)
        for key in sorted(expected.keys() | files.keys()):
            if expected.get(key) != files.get(key):
                raise ValueError(f'unexpected, changed or missing: {key}')
    for key, digest in LOCAL.items():
        if files.pop(key, None) != digest:
            raise ValueError(f'changed or missing: {key}')
    manifest = ''.join(f'{files[k]}  {k}\n' for k in sorted(files)).encode('utf-8')
    if sha256(manifest).hexdigest() != UNCHANGED:
        raise ValueError('upstream file set or bytes changed; use --crate for path details')
    print(f'cpal 0.18.2: OK ({len(files)} pristine, {len(LOCAL)} locally pinned'
          + (', archive verified' if crate else '') + ')')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--crate', type=Path, help='also compare with a local cpal-0.18.2.crate')
    args = parser.parse_args()
    try:
        check(args.crate)
    except (OSError, ValueError, tarfile.TarError) as exc:
        sys.exit(f'check-cpal: FAILED: {exc}')
