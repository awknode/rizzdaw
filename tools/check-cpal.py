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
UNCHANGED = '16c9297bdc1ce4ef91e4d6bfcbd3497a6525b3a4357f1de76ba7b054d749f194'
LOCAL = {
    '.cargo-ok': 'afbf9d0f3560b0fd7795e81c42a0a79ee6b6fc67e064f77826aee642cad28d91',
    'RIZZDAW-PATCHES.md': 'ab3b2679484a629c72be91fdb70e174b933226d5e66e747f836ea5218757eebb',
    'src/host/mod.rs': '46b479c71cad99aafa0feea207072a7b43a3789a9f4e3a8c6d07a6404892329a',
    'src/host/wasapi/device.rs': 'a49ec052d46ed8a647fa7fffc80486254bf268daab735a0664b239444646d117',
    'src/host/wasapi/stream.rs': 'dd601c4753123adeba98e014b5c353e57e7575efc66ead0dc6e85675f586eab3',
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
