#!/usr/bin/env python3
"""Verify a private alpha receipt offline. No extraction, network or module loading."""
import argparse
import hashlib
import io
import json
from pathlib import Path
import tarfile
import zipfile


SOURCE = '58928671b545c8c96e45cdf6520fa29d80f4881e'
TREE = 'a374d41deba2bcd25266a59138254666bf4d4023'
CID = '52495a5a464f52474553594e00000001'
NOTICES = '7db3032cd60f4a254f3c4f1dbe5f0245f258d3aa57efff7e504bc77ea26b3eb8'
INFO = '35be6b83a1ab44d08a72144f98fa924540425dfa44a7a5100829ec617b18d2fe'
RECEIPTS = {
    'windows': ('Forge-vst3-0.1.0-alpha-windows-x64.zip', 1503987,
                '805369815d3d48b90b8da60854a23177b5b276b42a6a7a149be9e10b9fc76f2d',
                'Contents/x86_64-win/Forge.vst3', 3868160,
                'bc9ca5e4dd45f2cdde74127d565c434760010d05f145e4c76ebb98271127ac47'),
    'linux': ('Forge-vst3-0.1.0-alpha-linux-x86_64.tar.gz', 1867868,
              '2230ab30d2d81fe3680f3d44250f2939aa6e216f29c65b593229fb76529ca87b',
              'Contents/x86_64-linux/Forge.so', 5053192,
              '595441b680dd7aad4dc12aaa835d5e6f5a0eff83dac91bfe02e3fb5e84bf9ce9'),
}


def require(ok, field):
    if not ok:
        raise ValueError(f'alpha receipt mismatch: {field}')


def sha(data):
    return hashlib.sha256(data).hexdigest()


def verify(path):
    platform = next((k for k, v in RECEIPTS.items() if v[0] == path.name), None)
    require(platform, 'filename')
    name, size, archive_hash, bundle_path, module_size, module_hash = RECEIPTS[platform]
    require(path.is_file() and path.stat().st_size == size, 'size')
    data = path.read_bytes()
    require(sha(data) == archive_hash, 'archive digest')
    module = 'Forge.vst3/' + bundle_path
    info = 'Forge.vst3/Contents/Resources/moduleinfo.json'
    notices = 'THIRD_PARTY_LICENSES.md'
    if platform == 'windows':
        with zipfile.ZipFile(io.BytesIO(data)) as z:
            files = {p: z.read(p) for p in z.namelist()}
    else:
        with tarfile.open(fileobj=io.BytesIO(data), mode='r:gz') as tar:
            files = {p.name: tar.extractfile(p).read() for p in tar if p.isfile()}
            require(tar.getmember(module).mode & 0o111, 'executable mode')
    require(set(files) == {module, info, notices, 'manifest.json', 'LICENSE-MIT', 'LICENSE-APACHE',
                           'README.txt', 'RELEASE-NOTES.txt'}, 'payload')
    m = json.loads(files['manifest.json'])
    require(m['format_version'] == 2 and m['vst3_class_id'].lower() == CID and
            m['source_commit'] == SOURCE and set(m['modules']) == {platform}, 'identity')
    mod = m['modules'][platform]
    require(mod['architecture'] == 'x86_64' and mod['bundle_path'] == bundle_path and
            mod['bytes'] == len(files[module]) == module_size and
            mod['sha256'] == sha(files[module]) == module_hash, 'module')
    require(m['third_party_notices']['sha256'] == sha(files[notices]) == NOTICES and
            m['module_info']['sha256'] == sha(files[info]) == INFO, 'resource digests')
    validation = m['validation']
    require(validation['report_source_commit'] == SOURCE and validation['source_commit_matches_package'] is True
            and validation['audio_comparison_count'] == 241, 'report provenance')
    return {'archive': name, 'sha256': archive_hash, 'commit': SOURCE, 'tree': TREE, 'module_sha256': module_hash}


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', nargs='+', type=Path)
    args = parser.parse_args()
    try:
        print(json.dumps([verify(path) for path in args.archive], indent=2))
    except (OSError, ValueError, KeyError) as error:
        parser.error(str(error))
