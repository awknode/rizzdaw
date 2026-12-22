#!/usr/bin/env python3
"""Build or smoke-test a private Studio archive. Only use trusted local build inputs."""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SOURCE = '0baab77ecffe394c8d6ac7697ab7958d112ef2d9'
TREE = '963200dd65c4210f7fc637d6cffc4ebb202ad229'
TARGET = 'x86_64-unknown-linux-gnu'
VERSION = '0.9.2'
NAME = f'rizzdaw-studio-{VERSION}-linux-x86_64-preview1'
ARCHIVE = NAME + '.tar.gz'
DEMOS = {'night-market/Night Market.rizz.json': 38, 'afterglow/Afterglow-Mix.rizz.json': 4}
PROGRAMS = ('studio', 'rizzdaw-cli')
NOTICES = ('THIRD_PARTY_LICENSES.md', 'THIRD_PARTY_LICENSES_RUNE.md')


def check(ok, message):
    if not ok:
        raise ValueError(message)


def run(*args, cwd=ROOT, env=None, timeout=240):
    return subprocess.check_output(args, cwd=cwd, env=env, timeout=timeout, text=True).strip()


def digest(path):
    h = hashlib.sha256()
    with path.open('rb') as f:
        for data in iter(lambda: f.read(1024 * 1024), b''):
            h.update(data)
    return h.hexdigest()


def write(path, text):
    path.write_bytes(text.encode('utf-8'))


def pinned(relative):
    # Read individual committed objects, never a local demo directory or a glob.
    return subprocess.check_output(['git', 'show', f'{SOURCE}:{relative}'], cwd=ROOT)


def demo_paths(project, count):
    paths = {entry['rel_path'] for entry in json.loads(project)['project']['media']}
    check(len(paths) == count, 'unexpected demo media count')
    for name in paths:
        check(re.fullmatch(r'[^/\\\x00-\x1f]+\.wav', name), 'invalid demo media name')
    return sorted(paths)


def resources(stage):
    for name in ('LICENSE-MIT', 'LICENSE-APACHE'):
        (stage / name).write_bytes(pinned(name))
    for project, count in DEMOS.items():
        rel = Path('examples') / project
        data = pinned(rel)
        (stage / rel).parent.mkdir(parents=True)
        (stage / rel).write_bytes(data)
        for name in ['README.md', *demo_paths(data, count)]:
            media = pinned(rel.parent / name)
            if name.endswith('.wav'):
                check(media[:4] == b'RIFF' and media[8:12] == b'WAVE', 'not WAVE: ' + name)
            (stage / rel.parent / name).write_bytes(media)


def inspect_elf(path):
    # readelf is non-executing. Only launch after the architecture and loader checks.
    with path.open('rb') as f:
        head = f.read(64)
    check(len(head) == 64 and head[:7] == b'\x7fELF\x02\x01\x01' and
          head[18:20] == b'\x3e\x00' and head[16:18] in (b'\x02\x00', b'\x03\x00'),
          f'expected Linux ELF64 x86-64 executable: {path.name}')
    env = dict(os.environ, LC_ALL='C')
    info = run('readelf', '-W', '-l', '-d', '-V', path, env=env)
    check('Requesting program interpreter: /lib64/ld-linux-x86-64.so.2]' in info,
          'unexpected runtime loader')
    check(not re.search(r'\((RPATH|RUNPATH|TEXTREL)\)', info), 'unexpected embedded runtime path or text relocation')
    needed = sorted(set(re.findall(r'\(NEEDED\).*?\[([^]]+)\]', info)))
    check(needed and all(re.fullmatch(r'[\w.+-]+', n) for n in needed), 'missing or unsafe dependency')
    versions = re.findall(r'Name: GLIBC_([0-9]+(?:\.[0-9]+)+)\b', info)
    check(versions, 'no versioned glibc symbols')
    return {'needed': needed, 'glibc': max(versions, key=version_tuple), 'sha256': digest(path)}


def version_tuple(value):
    return tuple(map(int, value.split('.')))


def linux_policy(config):
    key = 'targets = ["x86_64-pc-windows-msvc"]'
    target = f'targets = ["{TARGET}"]'
    if key in config:
        return config.replace(key, target)
    check(not re.search(r'(?m)^\s*targets\s*=', config), 'unrecognized notice policy')
    return target + '\n' + config


def notices(source, dest):
    check(run('git', 'show', '-s', '--format=%H %T', cwd=source) == f'{SOURCE} {TREE}', 'wrong source pin')
    check(not run('git', 'status', '--porcelain', '--untracked-files=no', cwd=source), 'dirty build checkout')
    dest.mkdir(parents=True, exist_ok=False)
    for workspace, template, name in [(source, 'scripts/notices.hbs', NOTICES[0]),
                                      (source / 'experimental/rune', 'docs/handoff/rune-notices.hbs', NOTICES[1])]:
        with tempfile.TemporaryDirectory(dir=dest) as tmp:
            policy = Path(tmp) / 'linux-about.toml'
            write(policy, linux_policy((workspace / 'about.toml').read_text()))
            run('cargo', 'about', 'generate', '--locked', '--fail', '--workspace', '--config', policy,
                '--output-file', dest / name, source / template, cwd=workspace, timeout=900)
    verify_notices(dest)


def verify_notices(folder):
    sys.path.insert(0, str(ROOT / 'docs/handoff'))
    from check_rune_notices import MIDIR_LICENSE, RUNE_MIT_COPYRIGHT, normalize, sections
    cli, gui = [(folder / name).read_text(encoding='utf-8') for name in NOTICES]
    for doc, names in [(cli, ('serde', 'blake3', 'hound')), (gui, ('midir', 'alsa', 'cpal', 'wgpu', 'rune'))]:
        for name in names:
            check(re.search(rf'(?m)^- `{name} [0-9][^`]*`$', doc), f'missing {name} attribution')
        check('~~~~' in doc and len(doc) > 2000, 'missing license texts')
        check(not re.search(r'file://|/(?:home|Users)/[^/\s]+/', doc), 'local path in notice')
    grants = [body for heading, body, child in sections(gui) if not child and re.search(r'\bMIT\b', heading, re.I)]
    for row, grant in [('midir 0.11.2', MIDIR_LICENSE), ('rune 0.0.1', RUNE_MIT_COPYRIGHT)]:
        check(any(f'- `{row}`' in body and normalize(grant) in normalize(body) for body in grants),
              'missing MIT grant for ' + row)


def checksums(root):
    return ''.join(f'{digest(p)}  {p.relative_to(root).as_posix()}\n' for p in sorted(root.rglob('*'))
                   if p.is_file() and p != root / 'SHA256SUMS')


def pack(stage, output, epoch):
    with output.open('xb') as raw, gzip.GzipFile(filename='', fileobj=raw, mode='wb', mtime=0) as gz, \
            tarfile.open(fileobj=gz, mode='w|', format=tarfile.GNU_FORMAT) as tar:
        for file in [stage, *sorted(stage.rglob('*'))]:
            check(not file.is_symlink() and (file.is_dir() or file.is_file()), 'unsafe archive member')
            info = tar.gettarinfo(str(file), file.relative_to(stage.parent).as_posix())
            info.uid = info.gid = 0
            info.uname = info.gname = ''
            info.mode = 0o755 if file.is_dir() or file.relative_to(stage).as_posix() in PROGRAMS else 0o644
            info.mtime = epoch
            if file.is_dir():
                tar.addfile(info)
            else:
                with file.open('rb') as f:
                    tar.addfile(info, f)


def package(args):
    check(run('git', 'rev-parse', SOURCE + '^{tree}') == TREE, 'incorrect source tree')
    verify_notices(args.notices)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    check(not args.output.exists() and not args.output.is_symlink(), 'choose a new output directory')
    with tempfile.TemporaryDirectory(dir=args.output.parent) as tmp:
        work = Path(tmp)
        stage = work / NAME
        stage.mkdir()
        metadata = {}
        for name, src, expected in zip(PROGRAMS, [args.studio, args.cli], [args.studio_sha256, args.cli_sha256]):
            dest = stage / name
            shutil.copyfile(src, dest)
            dest.chmod(0o755)
            info = inspect_elf(dest)
            check(info['sha256'] == expected, f'{name} does not match build receipt')
            check(run(dest, '--version', cwd=work) == f'{name} {VERSION}', 'unexpected program version')
            metadata[name] = info
        for name in NOTICES:
            shutil.copyfile(args.notices / name, stage / name)
        resources(stage)
        verify_notices(stage)
        minimum = max((x['glibc'] for x in metadata.values()), key=version_tuple)
        manifest = dict(schema=1, channel='private-preview', version=VERSION, target=TARGET,
                        source=SOURCE, tree=TREE, programs=metadata, demos=DEMOS, glibc_symbols=minimum)
        write(stage / 'manifest.json', json.dumps(manifest, sort_keys=True, indent=2) + '\n')
        write(stage / 'READ-ME-FIRST.txt', (ROOT / 'tools/linux_studio_readme.txt').read_text().replace('@GLIBC@', minimum))
        write(stage / 'SHA256SUMS', checksums(stage))
        out = work / 'out'
        out.mkdir()
        pack(stage, out / ARCHIVE, int(run('git', 'show', '-s', '--format=%ct', SOURCE)))
        checksum = f'{digest(out / ARCHIVE)}  {ARCHIVE}\n'
        write(out / 'SHA256SUMS.txt', checksum)
        out.rename(args.output)
        print(checksum, end='')


def extract(archive, dest):
    seen = set()
    total = 0
    with tarfile.open(archive, 'r:gz') as tar:
        for item in tar:
            name = Path(item.name)
            total += item.size
            check(name.parts and name.parts[0] == NAME and '..' not in name.parts and name not in seen
                  and len(seen) < 128 and total <= 1024**3, 'unsafe archive path or size')
            seen.add(name)
            path = dest / name
            if item.isdir():
                path.mkdir()
            else:
                check(item.isfile(), 'links and special files are forbidden')
                expected = 0o755 if name.relative_to(NAME).as_posix() in PROGRAMS else 0o644
                check(item.mode == expected, 'unexpected permissions')
                with path.open('xb') as out, tar.extractfile(item) as src:
                    shutil.copyfileobj(src, out)
                path.chmod(expected)
    stage = dest / NAME
    check(checksums(stage) == (stage / 'SHA256SUMS').read_text(), 'payload verification failed')
    return stage


def footer_status(tree):
    # Rune emits the full text in the render tree and an accessible name in
    # the semantic tree. Refuse a successful process that fell back silently.
    statuses = set()

    def visit(node):
        if isinstance(node, dict):
            for key, child in node.items():
                if key in ('name', 'text') and isinstance(child, str):
                    match = re.fullmatch(r'(DEVICE|NULL AUDIO|OFFLINE)\s+/\s+.*', child)
                    if match:
                        statuses.add(match[1])
                visit(child)
        elif isinstance(node, list):
            for child in node:
                visit(child)

    visit(tree)
    check(len(statuses) == 1, 'ambiguous or missing Studio device status')
    return statuses.pop()


def backend_probe(stage, base):
    # No system ALSA configuration, user preferences, hardware or sound server.
    # A DEVICE status requires the real CPAL backend to open its virtual sink.
    results = {}
    for case, config, expect in [
        ('forced-null', '', 'NULL AUDIO'),
        ('missing-output', '', 'NULL AUDIO'),
        ('alsa-null-pcm', 'pcm.!default { type null hint { show on description "Studio test" } }\n', 'DEVICE'),
    ]:
        home = base / case
        home.mkdir(mode=0o700)
        tree = home / 'ui.json'
        project = stage / 'examples/afterglow/Afterglow-Mix.rizz.json'
        # ALSA_CONFIG_PATH is a list split on whitespace. Keep the extraction,
        # project, cwd and HOME in the adversarial path; isolate only the config.
        with tempfile.TemporaryDirectory(prefix='rizz-alsa-', dir='/tmp') as private:
            conf = Path(private) / 'alsa.conf'
            write(conf, config)
            env = dict(PATH='/usr/bin:/bin', LANG='C.UTF-8', HOME=str(home), XDG_RUNTIME_DIR=str(home),
                       ALSA_CONFIG_PATH=str(conf))
            if case == 'forced-null':
                env['RIZZ_AUDIO'] = '0'
            run(stage / 'studio', project, '--tree', tree, cwd=home, env=env, timeout=60)
        status = footer_status(json.loads(tree.read_bytes()))
        check(status == expect, f'{case}: expected {expect}, got {status}')
        results[case] = status
    return results


def check_pcm24(data, frames=768000):
    # Python 3.10's wave rejects WAVE_FORMAT_EXTENSIBLE. Validate the exact
    # PCM subtype written by hound; do not accept float or rewrite the export.
    check(data[:4] == b'RIFF' and data[8:12] == b'WAVE' and
          int.from_bytes(data[4:8], 'little') + 8 == len(data), 'invalid WAV size')
    pos, fmt, samples = 12, None, None
    while pos < len(data):
        check(pos + 8 <= len(data), 'short chunk header')
        tag, size = struct.unpack_from('<4sI', data, pos)
        pos += 8
        chunk = data[pos:pos+size]
        pos += size + (size & 1)
        check(pos <= len(data), 'short WAV chunk')
        if tag == b'fmt ':
            check(fmt is None and size >= 16, 'invalid WAV format chunk')
            fmt = struct.unpack_from('<HHIIHH', chunk)
            check(fmt[1:] == (2, 48000, 288000, 6, 24), 'expected stereo 48 kHz PCM24')
            if fmt[0] == 0xfffe:
                check(size == 40 and struct.unpack_from('<HHI', chunk, 16) in ((22, 24, 3), (22, 24, 0))
                      and chunk[24:] == bytes.fromhex('0100000000001000800000aa00389b71'),
                      'invalid extensible PCM24 subtype, channel mask or valid bits')
            else:
                check(fmt[0] == 1 and chunk[16:] in (b'', b'\0\0'), 'expected integer PCM')
        elif tag == b'data':
            check(fmt is not None and samples is None, 'missing fmt or duplicate data')
            samples = chunk
    check(samples is not None and len(samples) == 6 * frames, 'unexpected 8-bar export length')
    for offset in (2, 5):
        check(any(x not in (0, 255) for x in samples[offset::6]), 'silent or negligible channel')
    return len(samples) // 6


def smoke(args):
    archive = args.output / ARCHIVE
    check(digest(archive) == args.sha256, 'archive digest mismatch')
    with tempfile.TemporaryDirectory(prefix='Studio clean ü ', dir=args.output.parent) as tmp:
        base = Path(tmp)
        stage = extract(archive, base)
        verify_notices(stage)
        home = base / 'new user'
        home.mkdir(mode=0o700)
        env = dict(PATH='/usr/bin:/bin', LANG='C.UTF-8', HOME=str(home), XDG_RUNTIME_DIR=str(home), RIZZ_AUDIO='0')
        result = dict(sha256=args.sha256, demos={}, audio='null', launch='snapshot' if args.gui else 'version-only')
        for name in PROGRAMS:
            path = stage / name
            check('not found' not in run('ldd', path, env=env, cwd=home), 'missing runtime library')
            check(run(path, '--version', env=env, cwd=home) == f'{name} {VERSION}', 'unexpected version')
        for rel in DEMOS:
            demo = stage / 'examples' / rel
            run(stage / 'rizzdaw-cli', 'validate', demo, cwd=home, env=env)
            wav = home / (demo.stem + '.wav')
            run(stage / 'rizzdaw-cli', 'render', demo, wav, '--range', '8', '--rate', '48000', '--pcm24', cwd=home, env=env)
            result['demos'][rel] = dict(frames=check_pcm24(wav.read_bytes()), sha256=digest(wav))
            if args.gui:
                png = home / (demo.stem + '.png')
                display = {k: os.environ[k] for k in ('DISPLAY', 'XAUTHORITY') if k in os.environ}
                run(stage / 'studio', demo, '--snap', png, cwd=home, env={**env, **display})
                check(png.read_bytes()[:8] == b'\x89PNG\r\n\x1a\n' and png.stat().st_size > 1024, 'missing Studio frame')
        if args.backends:
            result['backend_probes'] = backend_probe(stage, base)
        print(json.dumps(result, indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='action', required=True)
    gen = commands.add_parser('notices')
    gen.add_argument('--source', type=Path, required=True)
    build = commands.add_parser('package')
    for key in ('studio', 'cli', 'notices'):
        build.add_argument('--' + key, type=Path, required=True)
    for key in ('studio', 'cli'):
        build.add_argument('--' + key + '-sha256', required=True)
    verify = commands.add_parser('smoke')
    verify.add_argument('--sha256', required=True)
    verify.add_argument('--gui', action='store_true')
    verify.add_argument('--backends', action='store_true', help='exercise CPAL virtual ALSA and output loss at startup')
    for cmd in (gen, build, verify):
        cmd.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    args.output = args.output.resolve()
    if args.action == 'notices':
        notices(args.source.resolve(), args.output)
    elif args.action == 'package':
        package(args)
    else:
        smoke(args)


if __name__ == '__main__':
    main()
