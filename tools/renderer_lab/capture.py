"""Run an already-built CLI against immutable project files; record non-RT costs."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import re
import struct
import subprocess
import sys
import tempfile
import time

from fixtures import canonical, original, plan, sha
from compare import require


def unpack(wav, output, frames, rate):
    # Preserve float bits (including signed zero), never re-quantize the DUT.
    buf = wav.read_bytes()
    require(buf[:4] == b'RIFF' and buf[8:12] == b'WAVE' and
            int.from_bytes(buf[4:8], 'little') + 8 == len(buf), 'invalid RIFF')
    pos, fmt, pcm = 12, None, None
    while pos < len(buf):
        tag, size = struct.unpack_from('<4sI', buf, pos)
        pos += 8
        chunk = buf[pos:pos+size]
        require(len(chunk) == size, 'short chunk')
        if tag == b'fmt ':
            require(fmt is None and size >= 16, 'invalid fmt')
            fmt = struct.unpack_from('<HHIIHH', chunk)
            if fmt[0] == 65534:
                require(chunk[24:40] == bytes.fromhex('0300000000001000800000aa00389b71'), 'not IEEE float')
                fmt = (3, *fmt[1:])
        elif tag == b'data':
            require(pcm is None, 'multiple PCM chunks')
            pcm = chunk
        pos += size + size % 2
    require(pos == len(buf) and fmt == (3, 2, rate, rate*8, 8, 32), 'wrong audio format')
    require(pcm is not None and len(pcm) == frames*8, 'wrong render length')
    require(all(math.isfinite(v) for pair in struct.iter_unpack('<ff', pcm) for v in pair), 'nonfinite')
    with output.open('xb') as f:
        f.write(pcm)
    return sha(pcm)


def project(case, folder):
    path = Path(case['project'])
    data = original(path)
    require(sha(data) == case['project_sha256'], 'project digest')
    (folder/path.name).write_bytes(data)
    for entry in json.loads(data)['project']['media']:
        name = entry['rel_path']
        require(re.fullmatch(r'[^/\\]+\.wav', name), 'unexpected media')
        (folder/name).write_bytes(original(path.parent/name))
    return folder/path.name


def capture(executable, revision, backend, output):
    require(re.fullmatch('[0-9a-f]{40}', revision), 'full source revision required')
    spec = plan('studio')
    output.mkdir(mode=0o700, parents=True, exist_ok=False)
    with executable.open('rb') as f:
        digest = hashlib.sha256()
        for chunk in iter(lambda: f.read(1024**2), b''):
            digest.update(chunk)
    data = dict(backend=backend, revision=revision, binary_sha256=digest.hexdigest(),
                platform=platform.system(), machine=platform.machine(), plan_sha256=sha(canonical(spec)), cases={})
    for case in spec['cases']:
        with tempfile.TemporaryDirectory(dir=output) as temp:
            folder = Path(temp)
            source = project(case, folder)
            wav = folder/'master.wav'
            env = {k: os.environ[k] for k in ('PATH', 'SYSTEMROOT', 'WINDIR', 'LANG') if k in os.environ}
            env.update(HOME=temp, XDG_DATA_HOME=temp, XDG_CONFIG_HOME=temp, USERPROFILE=temp,
                       LOCALAPPDATA=temp, APPDATA=temp, TMPDIR=temp)
            start = time.monotonic_ns()
            child = subprocess.Popen([executable, 'render', source, wav, '--range', str(case['bars']),
                                      '--rate', str(case['rate']), '--block', str(case['blocks'][0])],
                                     cwd=folder, env=env, stdout=sys.stderr)
            metrics = {}
            if hasattr(os, 'wait4'):
                _, status, usage = os.wait4(child.pid, 0)
                child.returncode = os.waitstatus_to_exitcode(status)
                metrics['cpu_ns'] = round((usage.ru_utime + usage.ru_stime)*1e9)
                if sys.platform in ('linux', 'darwin'):
                    metrics['peak_rss_bytes'] = usage.ru_maxrss * (1024 if sys.platform == 'linux' else 1)
            require(child.wait() == 0, 'renderer failed')
            metrics['wall_ns'] = time.monotonic_ns()-start
            name = case['id']
            pcm = unpack(wav, output/f'{name}.master.f32le', case['frames'], case['rate'])
            data['cases'][name] = dict(outputs={'master': pcm}, process=metrics)
    (output/'receipt.json').write_bytes(canonical(data))
    return data


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('executable', type=Path)
    parser.add_argument('revision')
    parser.add_argument('backend')
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    print(json.dumps(capture(args.executable.resolve(), args.revision, args.backend, args.output.resolve()), indent=2))
