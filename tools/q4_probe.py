"""T-213: measure two isolated math backends in a disposable Git export."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import statistics
import struct
import subprocess
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parents[1]
BASE = 'a505d58a5874388354e960f6a8b01bfc0d49461a'
MODES = {'native': None, 'arch': 'q4-experiment', 'soft': 'q4-soft'}
SONGS = ('Gravity', 'Neon Cathedral', 'Paper Lanterns')
BLOCKS = (512, 64, 4096)
EXE = '.exe' if os.name == 'nt' else ''
# Reviewed line numbers in BASE. Includes table generation and real-time DSP,
# excludes test stimuli, meters-only analysis modules and all regression oracles.
SITES = {
    'dsp': {
        'auto_filter': [387, 388, 578], 'chorus': [43], 'compressor': [197, 430],
        'crush': [288], 'delay': [85, 97, 311], 'distortion': [27],
        'equalizer': [183, 185], 'filter': [129, 131], 'forge/matrix': [316, 320],
        'forge/osc': [82, 83], 'forge/osc_extras': [228, 229, 302],
        'forge/recipes': [107, 127, 128, 146, 160, 171, 177, 200],
        'forge/params': [83, 95], 'forge/tables': [282], 'multiband': [436, 481, 501],
        'gain_pan': [24, 135, 136], 'imager': [96], 'key': [116], 'limiter': [43, 44],
        'motion/follower': [37, 39, 87], 'motion/lfo': [119], 'phaser': [78, 79],
        'pump': [319, 412, 519, 521], 'reverb': [187, 203, 211, 212],
        'saturation': [183, 184], 'shaper': [128, 130, 131, 152, 157, 293, 352],
        'smoother': [137, 151, 154, 163], 'util': [10, 17], 'zdf/low_pair': [24, 87],
        'zdf/mod': [126, 147, 167, 206, 269, 273, 277],
    },
    'engine': {
        'forge_node': [147, 461, 468, 916, 1034], 'forge_patch': [257, 318, 329, 355, 384],
        'inspire/voice': [47, 135, 140, 143], 'key_peak': [19],
        'mix/dsp': [177, 191], 'mix/dsp/filter': [24, 30, 55], 'mix/dsp/wet': [78, 110],
        'rack': [295, 311, 347, 348, 353, 367, 398],
        'plan': [84, 370, 378], 'render': [100], 'rt': [406, 512], 'synth': [170, 249],
    },
}
METHODS = 'sin cos sin_cos tan exp exp2 exp_m1 ln ln_1p log2 log10 powf tanh'.split()
CALL = re.compile(r'\.(' + '|'.join(METHODS) + r')\(')


def require(ok, message):
    if not ok:
        raise ValueError(message)


def git(*args):
    return subprocess.check_output(['git', '--no-replace-objects', *args], cwd=ROOT, text=True).strip()


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def dispatch():
    # Rename only method tokens. No reordering, duplicated evaluations or casts.
    lines = ['pub trait Q4Math: Sized {']
    for ty, module in [(None, None), ('f32', 'single'), ('f64', 'double')]:
        if ty:
            lines.append(f'impl Q4Math for {ty} {{')
        for op in METHODS:
            args = ', y: Self' if op == 'powf' else ''
            result = '(Self, Self)' if op == 'sin_cos' else 'Self'
            sig = f'fn q4_{op}(self{args}) -> {result}'
            if ty:
                params = 'self, y' if args else 'self'
                lines.append(f'#[inline] {sig} {{ {module}::{op}({params}) }}')
            else:
                lines.append(sig + ';')
        lines.append('}')
    return '\n'.join(lines) + '\n'


def replace_once(path, before, after):
    text = path.read_text(encoding='utf-8')
    require(text.count(before) == 1, 'unexpected source: ' + str(path))
    path.write_text(text.replace(before, after), encoding='utf-8', newline='\n')


def scratch_leaves(src, log):
    # Keep core and media independent of DSP. In the export, resolve the
    # same libm instance as DSP; never touch the public contracts or defaults.
    core = src / 'crates/rizz-core'
    replace_once(core / 'Cargo.toml', '[dependencies]\n', '[dependencies]\nlibm = "=0.2.16"\n')
    key = 'name = "rizz-core"\nversion = "0.9.0"\ndependencies = [\n'
    replace_once(src / 'Cargo.lock', key, key + ' "libm",\n')
    media = src / 'crates/rizz-media'
    replace_once(media / 'Cargo.toml', '[dependencies]\n', '[dependencies]\nlibm = "=0.2.16"\n')
    key = 'name = "rizz-media"\nversion = "0.9.0"\ndependencies = [\n "blake3",\n'
    replace_once(src / 'Cargo.lock', key, key + ' "libm",\n')
    pitch = media / 'src/stretch.rs'
    replace_once(pitch, '2_f64.powf(f64::from(settings.pitch_cents()) / 1200.)',
                 'libm::exp2(f64::from(settings.pitch_cents()) / 1200.)')
    log.append([pitch.relative_to(src).as_posix(), 97, ['powf']])
    for name, line, before, after in [
        ('document', 120, '10f32.powf(self.0 / 20.0)', 'libm::powf(10f32, self.0 / 20.0)'),
        ('params', 123, '(v / self.min).ln() / (self.max / self.min).ln()',
         'libm::logf(v / self.min) / libm::logf(self.max / self.min)'),
        ('params', 138, '(self.max / self.min).powf(n)', 'libm::powf(self.max / self.min, n)'),
    ]:
        path = core / 'src' / f'{name}.rs'
        require(before in path.read_text(encoding='utf-8').splitlines()[line - 1], 'core line drift')
        replace_once(path, before, after)
        log.append([path.relative_to(src).as_posix(), line, CALL.findall(before)])


def substitute(src):
    require(not (src / '.git').exists() and src.resolve() != ROOT, 'expected disposable export')
    log = []
    scratch_leaves(src, log)
    for package, inventory in SITES.items():
        root = src / 'crates' / ('rizz-' + package) / 'src'
        prefix = 'crate' if package == 'dsp' else 'rizz_dsp'
        for module, numbers in inventory.items():
            path = root / (module + '.rs')
            rel = path.relative_to(src).as_posix()
            lines = path.read_text(encoding='utf-8').splitlines()
            for line in numbers:
                code = lines[line - 1]
                hits = CALL.findall(code)
                require(hits and '//' not in code, f'wrong input {rel}:{line}')
                log.append([rel, line, hits])
                lines[line - 1] = CALL.sub(r'.q4_\1(', code)
            if module == 'multiband':
                opening = lines.index('pub(crate) mod dynamics {')
                lines.insert(opening + 1, '    use crate::math::Q4Math as _;')
            else:
                lines.append(f'use {prefix}::math::Q4Math as _;')
            path.write_text('\n'.join(lines) + '\n', encoding='utf-8', newline='\n')
    require(sum(len(row[2]) for row in log) == 137 and len({row[0] for row in log}) == 45,
            'unexpected site count')
    with (src / 'crates/rizz-dsp/src/math.rs').open('a', encoding='utf-8', newline='\n') as f:
        f.write('\n' + dispatch())
    return log


def export(pin, tmp):
    git('merge-base', '--is-ancestor', BASE, pin)
    # A change to the compared sources needs a fresh review of the line map.
    git('diff', '--exit-code', '--quiet', BASE, pin, '--', 'crates/rizz-core', 'crates/rizz-media',
        'crates/rizz-engine/src',
        'crates/rizz-dsp/src', ':(exclude)crates/rizz-dsp/src/lib.rs',
        ':(exclude)crates/rizz-dsp/src/math.rs')
    archive = tmp / 'probe.zip'
    git('archive', '--format=zip', '-o', str(archive), pin)
    src = tmp / 'snapshot'
    with zipfile.ZipFile(archive) as z:
        z.extractall(src)
    require((src / 'tools/q4_probe.py').read_text(encoding='utf-8') ==
            Path(__file__).read_text(encoding='utf-8'), 'wrong probe revision')
    return src


def difference(left, right):
    """Count differing sample bits even for +0/-0. Report first stereo coordinate."""
    require(len(left) == len(right) and len(left) % 8 == 0, 'incompatible sample geometry')
    first, count, maximum = None, 0, 0.0
    if left != right:
        for i, (a, b) in enumerate(zip(struct.iter_unpack('<I', left), struct.iter_unpack('<I', right))):
            if a != b:
                if first is None:
                    first = {'frame': i // 2, 'channel': i % 2, 'bits': [a[0], b[0]]}
                count += 1
                x = struct.unpack_from('<f', left, 4 * i)[0]
                y = struct.unpack_from('<f', right, 4 * i)[0]
                maximum = max(maximum, abs(x - y))
    return dict(different_samples=count, first=first, max_abs=maximum)


def save(path, value):
    with path.open('x', encoding='utf-8') as f:
        json.dump(value, f, allow_nan=False, indent=2)
        f.write('\n')


def validate_features(mode, text):
    for crate in ('rizzdaw-cli', 'rizz-dsp', 'rizz-engine', 'rizz-core', 'rizz-media'):
        require(re.search(r'^' + crate + r' v0\.9\.0 ', text, re.M), 'missing graph node: ' + crate)
    libraries = {line.removesuffix(' (*)').strip() for line in text.splitlines()
                 if line.startswith('libm v')}
    expected = {'native': set(), 'arch': {'libm v0.2.16 arch,default'},
                'soft': {'libm v0.2.16 arch,default,force-soft-floats'}}
    require(libraries == expected[mode], f'unexpected CLI math libraries: {mode} {libraries}')


def build(src, run, tmp, out):
    target = tmp / 'target' / 'release'
    run('bench', 'cargo', 'build', '--locked', '--release', '--manifest-path',
        'benches/perf/Cargo.toml', '--bin', 'rizz-perf')
    bench = target / ('rizz-perf' + EXE)
    programs = {}
    for mode, feature in MODES.items():
        if mode == 'arch':
            save(out / 'sites.json', substitute(src))
        flags = ['--features', 'rizz-dsp/' + feature] if feature else []
        validate_features(mode, run('graph-' + mode, 'cargo', 'tree', '--locked', '-p',
                                    'rizzdaw-cli', '--prefix', 'none', '--format', '{p} {f}',
                                    '-e', 'normal,build', *flags))
        run('build-' + mode, 'cargo', 'build', '--locked', '--release', '-p', 'rizzdaw-cli', *flags)
        binary = tmp / (mode + EXE)
        shutil.copy2(target / ('rizzdaw-cli' + EXE), binary)
        programs[mode] = binary
    save(out / 'binaries.json', {k: digest(v) for k, v in dict(programs, bench=bench).items()})
    return bench, programs


def performance(run, tmp, bench, programs):
    project = tmp / 'fixture'
    run('generate', bench, 'generate', project)
    def measure(label, mode):
        return run(label, bench, 'render', project, programs[mode])
    return summarize_runs(measure)


def summarize_runs(measure):
    records = {mode: [] for mode in MODES}
    # Reverse the order to expose warm-cache and frequency drift.
    for i, order in enumerate([list(MODES), list(reversed(MODES))]):
        for mode in order:
            text = measure(f'perf-{i}-{mode}', mode)
            rows = re.findall(r'^run=(\d+) elapsed_s=([\d.]+) realtime_x=([\d.]+) blake3=([a-f0-9]{64})$', text, re.M)
            require([r[0] for r in rows] == ['1', '2', '3'], 'missing benchmark runs')
            for _, elapsed, speed, audio in rows:
                require(float(elapsed) > 0 and float(speed) > 0 and
                        abs(16 / float(elapsed) - float(speed)) < 0.001, 'invalid timing')
                records[mode].append(dict(seconds=float(elapsed), speed=float(speed), hash=audio))
    result = {}
    for mode, rows in records.items():
        require(len({row['hash'] for row in rows}) == 1, 'unstable perf output: ' + mode)
        seconds = statistics.median(row['seconds'] for row in rows)
        speed = statistics.median(row['speed'] for row in rows)
        result[mode] = dict(rows=rows, median_s=seconds, median_x=speed, meets_8x=speed >= 8)
    for summary in result.values():
        summary['added_time_pct'] = 100 * (summary['median_s'] / result['native']['median_s'] - 1)
    return result


def showcase(src, run, tmp, out, programs):
    parse = runpy.run_path(str(src / 'tools/render-parity.py'))['parse']
    for index, title in enumerate(SONGS):
        project, = (src / 'examples/showcase').glob('*/' + title + '.rizz.json')
        result = {'title': title, 'project': digest(project), 'modes': {}}
        waves = {}
        for mode, cli in programs.items():
            for block in BLOCKS:
                tag = f'{index}-{mode}-{block}'
                path = (out if block == BLOCKS[0] else tmp) / (tag + '.wav')
                text = run(tag, cli, 'render', project, path, '--block', str(block), '--rate', '48000')
                require(not (out / (tag + '.err')).stat().st_size, 'render diagnostics: ' + tag)
                frames, = re.findall(r'^rendered (\d+) frames at 48000 Hz to ', text, re.M)
                wave = parse(path.read_bytes(), int(frames))
                if block == BLOCKS[0]:
                    waves[mode] = wave.data
                    result['modes'][mode] = wave.stats
                else:
                    require(wave.data == waves[mode], 'block-dependent audio: ' + tag)
                    path.unlink()
                del wave
        result['differences'] = {f'{a}-{b}': difference(waves[a], waves[b]) for a, b in
                                 [('native', 'arch'), ('native', 'soft'), ('arch', 'soft')]}
        save(out / f'{index}.json', result)
        print(title, result['differences'], flush=True)


def validate_vectors(text):
    for name in ('portable_reference_bits', 'signed_zero_subnormal_edges_and_saturation'):
        require(f'test math::tests::{name} ... ok' in text, 'missing vector test: ' + name)
    require('test result: ok. 2 passed; 0 failed;' in text, 'incomplete vector suite')


def build_options(env):
    keys = {'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'CARGO_BUILD_RUSTFLAGS', 'CARGO_BUILD_TARGET'}
    return {k: v for k, v in env.items() if k in keys or k.startswith('CARGO_PROFILE_RELEASE_')
            or (k.startswith('CARGO_TARGET_') and k.endswith('_RUSTFLAGS'))}


def compare(out, other):
    """Require identical experimental payloads on the two hosts; report native drift."""
    def read(folder, name):
        return json.loads((folder / name).read_bytes())

    require(out != other, 'supply two independent captures')
    hosts = set()
    versions = set()
    pin = git('rev-parse', 'HEAD')
    revision = {'pin': pin, 'tree': git('rev-parse', pin + '^{tree}'), 'base': BASE}
    git('diff', '--quiet', pin, '--', 'tools/q4_probe.py', 'tools/render-parity.py')
    for folder in (out, other):
        require(read(folder, 'revision.json') == revision, 'compare at the captured revision')
        compiler = (folder / 'compiler.log').read_text(encoding='utf-8')
        host, = re.findall(r'^host: (\S+)$', compiler, re.M)
        version, = re.findall(r'^commit-hash: ([0-9a-f]{40})$', compiler, re.M)
        versions.add(version)
        hosts.add(host)
        for mode in MODES:
            validate_features(mode, (folder / f'graph-{mode}.log').read_text(encoding='utf-8'))
        for mode in ('arch', 'soft'):
            validate_vectors((folder / f'vectors-{mode}.log').read_text(encoding='utf-8'))
        rows = summarize_runs(lambda label, _: (folder / (label + '.log')).read_text(encoding='utf-8'))
        require(rows == read(folder, 'performance.json'), 'inconsistent R-PERF-01 evidence')
        for mode, row in rows.items():
            print(host, mode, 'median x', row['median_x'], 'added time %', row['added_time_pct'])
        require(read(folder, 'complete.json') == {'showcases': list(SONGS), 'blocks': list(BLOCKS)},
                'incomplete capture')
    require(len(versions) == 1, 'compiler revisions differ')
    require(hosts == {'x86_64-unknown-linux-gnu', 'x86_64-pc-windows-msvc'},
            'expected Linux and Windows MSVC captures')
    parse = runpy.run_path(str(ROOT / 'tools/render-parity.py'))['parse']
    for name in ('options.json', 'sites.json'):
        require(read(out, name) == read(other, name), 'different inputs: ' + name)
    failures = []
    for index, title in enumerate(SONGS):
        require(read(out, f'{index}.json')['project'] == read(other, f'{index}.json')['project'],
                'different input projects: ' + title)
        for mode in MODES:
            samples = []
            for folder in (out, other):
                for block in BLOCKS:
                    require((folder / f'{index}-{mode}-{block}.err').stat().st_size == 0,
                            'render diagnostics present')
                summary = read(folder, f'{index}.json')
                require(summary['title'] == title, 'unexpected project')
                stats = summary['modes'][mode]
                path = folder / f'{index}-{mode}-{BLOCKS[0]}.wav'
                wave = parse(path.read_bytes(), stats['frames'])
                require(stats == wave.stats, 'changed render: ' + str(path))
                samples.append(wave.data)
            delta = difference(*samples)
            print(title, mode, delta, flush=True)
            if mode != 'native' and delta['different_samples']:
                failures.append((title, mode))
    require(not failures, f'cross-host mismatches: {failures}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('out', type=Path, help='new evidence directory, or first capture for --compare')
    group = parser.add_mutually_exclusive_group()
    group.add_argument('--compare', type=Path, help='second host capture; no compilation')
    group.add_argument('--preflight', action='store_true', help='verify the substitution map without compiling')
    args = parser.parse_args()
    out = args.out.resolve()
    if args.compare:
        return compare(out, args.compare.resolve())
    pin = git('rev-parse', 'HEAD')
    out.mkdir(mode=0o700, parents=True)
    save(out / 'revision.json', {'pin': pin, 'tree': git('rev-parse', pin + '^{tree}'), 'base': BASE})
    scratch = Path(os.environ.get('CARGO_TARGET_DIR') or out)
    scratch.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=scratch) as folder:
        tmp = Path(folder).resolve()
        src = export(pin, tmp)
        if args.preflight:
            save(out / 'sites.json', substitute(src))
            print('Verified 137 calls in 45 files at', pin)
            return
        env = {k: v for k, v in os.environ.items() if not k.startswith('RIZZ_')}
        env.update(CARGO_TARGET_DIR=str(tmp / 'target'), CARGO_PROFILE_RELEASE_DEBUG='0',
                   TMPDIR=str(tmp), TMP=str(tmp), TEMP=str(tmp))
        save(out / 'options.json', build_options(env))

        def run(label, *cmd):
            print(label, *cmd, flush=True)
            with (out / (label + '.err')).open('xb') as err:
                result = subprocess.run(cmd, cwd=src, env=env, stdout=subprocess.PIPE, stderr=err)
            (out / (label + '.log')).write_bytes(result.stdout)
            result.check_returncode()
            return result.stdout.decode('utf-8')

        run('compiler', 'rustc', '-vV')
        for mode, feature in MODES.items():
            if feature:
                text = run('vectors-' + mode, 'cargo', 'test', '--locked', '--release', '-p',
                           'rizz-dsp', '--features', feature, '--lib', '--', 'math::tests::')
                validate_vectors(text)
        bench, programs = build(src, run, tmp, out)
        perf = performance(run, tmp, bench, programs)
        save(out / 'performance.json', perf)
        showcase(src, run, tmp, out, programs)
        save(out / 'complete.json', {'showcases': list(SONGS), 'blocks': list(BLOCKS)})
        for mode, data in perf.items():
            print(mode, 'median x', data['median_x'], 'added time %', data['added_time_pct'])


if __name__ == '__main__':
    main()
