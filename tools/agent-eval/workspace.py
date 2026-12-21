"""Local, fixed-argv CLI adapter. No provider credentials in the child environment."""
import array
import hashlib
import json
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import wave

from grading import TASKS

ROOT = Path(__file__).resolve().parents[2]
TOOLS = ('actions', 'inspect', 'plan', 'apply', 'render', 'listen', 'critique', 'style')
OPS = set('tempo mix master audio clip rack compose style route add_return routing_recipe '
          'bus insert device loop forge forge_rack modulate automate wobble riser trim notes tone '
          'crossfade uncrossfade'.split())
STEMS = ('Kick', 'Ghost', 'Bass', 'Pad', 'Drums')
LABEL = r'[A-Za-z0-9][A-Za-z0-9 _-]{0,62}'
WAV = r'[a-zA-Z0-9_-]{1,64}\.wav'
MAX_ARGS = 65536
CLI_TIMEOUT = 180
RANGE_ERROR = '--range: expected complete bars inside the source'


def demand(ok, reason='invalid_arguments'):
    if not ok:
        raise ValueError(reason)


def encode(value):
    return json.dumps(value, allow_nan=False, separators=(',', ':'))


def decode(raw):
    def obj(pairs):
        demand(len(pairs) == len(dict(pairs)), 'duplicate_key')
        return dict(pairs)
    value = json.loads(raw, object_pairs_hook=obj)
    encode(value)  # rejects infinities, including exponent overflow
    return value


def allowed(task):
    if task == 'j3':
        return ('plan', 'apply', 'render', 'listen', 'critique')
    return TOOLS


def schemas(task):
    descriptions = {
        'actions': 'Installed operation catalog.', 'inspect': 'Current project state.',
        'plan': 'Check a v1 recipe without publishing.',
        'apply': 'Publish a v1 recipe into a new revision and select it on success.',
        'render': 'Render the task interval to a private WAV.',
        'listen': 'Measure master or a named post-fader track. Optional inclusive bar range.',
        'critique': 'Compare the current project to the task style.',
        'style': 'List compiled styles. Use the style recipe op to arrange one.',
    }
    for name in allowed(task):
        props, required = {}, []
        if name in ('plan', 'apply'):
            props = {'version': {'type': 'integer', 'enum': [1]},
                     'actions': {'type': 'array', 'minItems': 1, 'maxItems': 128,
                                 'items': {'type': 'object', 'required': ['op'],
                                           'properties': {'op': {'type': 'string', 'enum': sorted(OPS)}}}},
                     'revision': {'type': 'string', 'pattern': '^[0-9a-f]{64}$'}}
            required = ['version', 'actions']
        elif name == 'listen':
            props = {'track': {'type': 'string', 'pattern': '^' + LABEL + '$'},
                     'bars': {'type': 'array', 'minItems': 2, 'maxItems': 2,
                              'items': {'type': 'integer', 'minimum': 1, 'maximum': TASKS[task].bars}}}
        yield {'type': 'function', 'function': {'name': name, 'description': descriptions[name],
               'parameters': {'type': 'object', 'properties': props, 'required': required,
                              'additionalProperties': False}}}


def validate(task, name, args, assets):
    demand(name in allowed(task) and type(args) is dict and len(encode(args)) <= MAX_ARGS)
    if name == 'listen':
        demand(args.keys() <= {'track', 'bars'})
        if 'track' in args:
            demand(isinstance(args['track'], str) and re.fullmatch(LABEL, args['track']))
        bars = args.get('bars', [1, TASKS[task].bars])
        demand(type(bars) is list and len(bars) == 2 and all(type(i) is int for i in bars)
               and 1 <= bars[0] <= bars[1] <= TASKS[task].bars)
        return
    if name not in ('plan', 'apply'):
        demand(not args)
        return
    demand(args.keys() <= {'version', 'revision', 'actions'} and type(args.get('version')) is int
           and args['version'] == 1 and type(args.get('actions')) is list and 1 <= len(args['actions']) <= 128)
    if 'revision' in args:
        demand(isinstance(args['revision'], str) and re.fullmatch('[0-9a-f]{64}', args['revision']))

    def walk(v, depth=0):
        demand(depth <= 12)
        if isinstance(v, dict):
            for k, child in v.items():
                demand(re.fullmatch(r'[A-Za-z0-9_.:-]{1,80}', k) and '..' not in k)
                demand(not re.search(r'path|file|plugin|command|script|url|shell', k, re.I))
                walk(child, depth + 1)
        elif isinstance(v, list):
            for child in v:
                walk(child, depth + 1)
        elif isinstance(v, str):
            # Musical divisions (also in preset labels) are not file references.
            plain = re.sub(r'\b1/(?:1|2|4|8|16|32|64)[TD]?\b', '', v)
            demand(len(v) <= 256 and '..' not in v and not re.search(r'[/\\\x00-\x1f]|^[A-Za-z]:', plain))
    for action in args['actions']:
        demand(type(action) is dict and isinstance(action.get('op'), str) and action['op'] in OPS)
        fields = dict(action)
        if action['op'] == 'audio':
            file = fields.pop('file', None)
            demand(isinstance(file, str) and re.fullmatch(WAV, file) and file in assets, 'unknown_audio')
        if action['op'] == 'insert':
            demand(isinstance(action.get('type'), str) and re.fullmatch(r'builtin\.[a-z0-9_]+', action['type']))
        if action['op'] == 'style':
            demand(isinstance(action.get('style'), str) and re.fullmatch('[a-z0-9_-]{1,32}', action['style']))
        walk(fields)


def local(path):
    for p in (path.absolute(), *path.absolute().parents):
        demand(not p.is_symlink() and not (getattr(p.stat(), 'st_file_attributes', 0) & 0x400),
               'unsafe_link')


def sibling(root, filename, limit):
    demand(re.fullmatch(WAV, filename) or filename in ('Song.rizz.json', 'style.json'), 'unsafe_asset')
    demand(not re.fullmatch(r'(?:con|prn|aux|nul|com[0-9]|lpt[0-9])\.wav', filename, re.I), 'unsafe_asset')
    file = root / filename
    local(file)
    demand(not file.is_symlink() and file.is_file() and file.resolve().parent == root.resolve()
           and file.stat().st_size <= limit, 'missing_or_unsafe_fixture')
    return file.read_bytes()


def rendered_wav(path, *, pcm=None):
    # The default CLI export is stereo float (including extensible WAV).
    local(path)
    size = path.stat().st_size
    demand(path.is_file() and 44 < size <= 128 << 20, 'render_size')
    with path.open('rb') as f:
        head = f.read(12)
        demand(head[:4] == b'RIFF' and head[8:] == b'WAVE' and
               int.from_bytes(head[4:8], 'little') + 8 == size, 'render_header')
        rate = frames = None
        digest = hashlib.sha256()
        while f.tell() < size:
            tag, n = struct.unpack('<4sI', f.read(8))
            demand(f.tell() + n <= size, 'render_truncated')
            if tag == b'fmt ':
                demand(rate is None and 16 <= n <= 64, 'render_format')
                fmt = f.read(n)
                kind, channels, rate, _, stride, bits = struct.unpack('<HHIIHH', fmt[:16])
                demand((kind == 3 or kind == 65534 and fmt[24:28] == b'\x03\0\0\0')
                       and (channels, stride, bits) == (2, 8, 32) and 8000 <= rate <= 192000, 'render_format')
            elif tag == b'data':
                demand(frames is None and n > 0 and n % 8 == 0, 'render_data')
                frames = n // 8
                while n:
                    block = f.read(min(n, 65536))
                    demand(block, 'render_truncated')
                    digest.update(block)
                    if pcm is not None:  # Private operator null tests, never part of a tool result.
                        pcm.frombytes(block)
                    n -= len(block)
            else:
                f.seek(n, 1)
            f.seek(n % 2, 1)
        demand(rate and frames, 'render_missing_audio')
        return dict(ok=True, rate=rate, frames=frames, sha256=digest.hexdigest())


def blank():
    return dict(rizz='project', schema_version=1, app_version='0.9.0', project=dict(
        id='da2105ca-03f0-4431-abd0-872a52426f0c', title='Evaluation', tempo_bpm=120,
        created_utc='2026-01-01T00:00:00Z', modified_utc='2026-01-01T00:00:00Z', ppq=960,
        sample_rate_hint=48000, loop=dict(start_ticks=0, end_ticks=3840, enabled=False),
        tracks=[], media=[], extensions={}, master=dict(volume_db=0, devices=[])))


def routing_stems(root, *, plateau=False):
    # Same B8 grid and trigger bursts. A hard start on the sustained tones
    # leaks into the 35–120 Hz onset band; use the spectral fixture's 100 ms
    # fade, complete well before the first kick at 3/14 s.
    for name in STEMS:
        pcm = array.array('h')
        for i in range(226800):
            age = ((i - 9450) % 37800) / 44100
            if name == 'Kick':
                x = .48 * math.sin(math.tau * 62 * age) * math.sin(math.tau * 10 * age)**2 if age < .05 else 0
            elif name == 'Ghost':
                key = 1. if plateau else math.sin(math.tau * 100 * age)
                x = .8 * key if age < .11 else 0
            else:
                amp, hz = {'Bass': (.26, 320), 'Pad': (.15, 400), 'Drums': (.05, 3000)}[name]
                x = amp * math.sin(math.tau * hz * i / 44100)
                if i < 4410:
                    x *= math.sin(math.pi * .5 * i / 4410) ** 2
            pcm.append(int(32767 * x))
        if sys.byteorder != 'little':
            pcm.byteswap()
        with wave.open(str(root / (name + '.wav')), 'wb') as out:
            out.setparams((1, 2, 44100, 0, 'NONE', 'not compressed'))
            out.writeframes(pcm.tobytes())


class Workspace:
    style_bank = None
    steady_ghost = False  # Only the private routing calibration overrides this.
    diagnostics = None  # Private operator checks only; never attach stderr to provider context.

    def __init__(self, task, cli, root, fixtures):
        self.task, self.cli, self.root = task, cli, root
        self.spec = TASKS[task]
        self.current = 'Song.rizz'
        self.serial = 0
        self.assets = set()
        song = blank()
        if task == 'j7':
            routing_stems(root, plateau=self.steady_ghost)
            self.assets = {s + '.wav' for s in STEMS}
        elif task != 'j3':
            demand(fixtures is not None, 'missing_fixture')
            source = fixtures / task
            demand(not source.is_symlink(), 'unsafe_fixture')
            song = decode(sibling(source, 'Song.rizz.json', 2 << 20))
            project = song['project']
            for t in [project['master'], *project['tracks']]:
                demand(all(d['type'].startswith('builtin.') for d in t['devices']), 'plugins_forbidden')
            budget = 64 << 20
            for ref in project['media']:
                filename = ref['rel_path']
                demand(isinstance(filename, str) and re.fullmatch(WAV, filename), 'unsafe_media')
                if filename not in self.assets:
                    payload = sibling(source, filename, min(budget, 16 << 20))
                    budget -= len(payload)
                    (root / filename).write_bytes(payload)
                    self.assets.add(filename)
                ref['abs_path'] = str(root / filename)
        with (root / self.current).open('xb') as out:
            out.write(encode(song).encode('utf-8'))
        self.initial = self.run('inspect', {})['revision']
        self.revision = self.initial
        self.baseline = self.run('render', {}) if task not in ('j3', 'j7') else None
        self.before = self.run('listen', {})['summary'] if task in ('mud', 'g7') else None

    def invoke(self, argv, body=None):
        env = {k: os.environ[k] for k in ('SystemRoot', 'WINDIR') if k in os.environ}
        env.update({k: str(self.root) for k in ('HOME', 'TMPDIR', 'TEMP', 'TMP', 'LOCALAPPDATA')})
        with tempfile.TemporaryFile(dir=self.root) as output, tempfile.TemporaryFile(dir=self.root) as errors:
            try:
                proc = subprocess.run([str(self.cli), *argv], cwd=self.root, shell=False, env=env,
                                      input=encode(body).encode() if body else b'', stdout=output,
                                      stderr=errors, timeout=CLI_TIMEOUT, check=False)
            finally:
                if self.diagnostics is not None:
                    size = errors.tell()
                    errors.seek(0)
                    self.diagnostics(output.tell(), size, errors.read(16384))
                    errors.seek(size)
            demand(output.tell() <= 32 << 20, 'output_limit')
            output.seek(0)
            if argv[0] == 'render':
                demand(proc.returncode == 0, 'render_failed')
                return rendered_wav(self.root / argv[2])
            raw = output.read()
            # Recipe diagnostics are JSON on stderr. Do not forward arbitrary
            # stderr from other commands (which can include filesystem paths).
            if proc.returncode and not raw and argv[0] in ('inspect', 'plan', 'apply'):
                demand(errors.tell() <= 16384, 'error_limit')
                errors.seek(0)
                raw = errors.read()
            if proc.returncode and not raw and argv[0] in ('listen', 'critique') and len(argv) >= 2:
                # Recognize only the CLI's exact range diagnostic. Never send
                # stderr or the local project name to the provider.
                verb = 'listen to' if argv[0] == 'listen' else 'critique'
                expected = f'Cannot {verb} {argv[1]}: {RANGE_ERROR}'.encode()
                if errors.tell() in (len(expected) + 1, len(expected) + 2):
                    errors.seek(0)
                    if errors.read() in (expected + b'\n', expected + b'\r\n'):
                        return {'ok': False, 'code': argv[0] + '_failed', 'message': RANGE_ERROR}
            if not raw:
                raise ValueError(argv[0] + '_failed')
            result = decode(raw)
            demand(isinstance(result, dict), 'bad_cli_result')
            if proc.returncode or result.get('ok') is False:
                error = result.get('error', {})
                return {'ok': False, 'code': error.get('code', 'cli_failed'),
                        'index': error.get('index'), 'message': error.get('message', '')[:300]}
            return result

    def select(self, output, receipt):
        # Apply chooses the encoding by suffix. Listen needs .rizz but opens
        # by magic, so copy the JSON bytes verbatim (including final whitespace).
        path = self.root / output
        local(path)
        demand(path.is_file() and path.stat().st_size <= 32 << 20, 'bad_apply_output')
        raw = path.read_bytes()
        demand(raw.lstrip().startswith(b'{'), 'expected_json_project')
        demand(receipt.get('dry_run') is False and receipt.get('source_revision') == self.revision,
               'apply_source_mismatch')
        alias = path.with_suffix('')
        with alias.open('xb') as out:
            out.write(raw)
        state = self.invoke(['inspect', alias.name])
        demand(state.get('ok') is True and state.get('revision') == receipt['revision'],
               'apply_revision_mismatch')
        self.current = alias.name
        self.revision = state['revision']

    def run(self, name, args):
        self.serial += 1
        song = self.current
        if name == 'actions':
            return self.invoke(['actions'])
        if name == 'style':
            return self.invoke(['style', 'list'])
        if name == 'inspect':
            return self.invoke(['inspect', song])
        if name in ('plan', 'apply'):
            out = f'edit-{self.serial}.rizz.json'
            value = self.invoke([name, song, '-'] + ([out] if name == 'apply' else []), args)
            if name == 'apply' and value.get('ok') is True:
                self.select(out, value)
            return value
        if name == 'render':
            return self.invoke(['render', song, f'mix-{self.serial}.wav', '--range', str(self.spec.bars)])
        if name == 'critique':
            bank = self.style_bank or ROOT / 'examples' / 'styles' / self.spec.style
            demand(not bank.is_symlink() and bank.is_dir(), 'style_unavailable')
            local = self.root / 'bank'
            local.mkdir(exist_ok=True)
            (local / 'style.json').write_bytes(sibling(bank, 'style.json', 256 << 10))
            section = ['--section', 'Drop'] if self.task == 'j3' else []
            return self.invoke(['critique', song, '--style', './bank', '--range', f'1:{self.spec.bars}', *section])
        demand(name == 'listen')
        first, last = args.get('bars', [1, self.spec.bars])
        cmd = ['listen', song, '--range', f'{first}:{last}']
        if 'track' in args:
            cmd.extend(['--track', args['track']])
        value = self.invoke(cmd)
        for key in ('frames', 'onsets'):
            value.pop(key, None)
        return value

    def observe(self):
        # Always remeasure after the final edit. No measurements supplied by the model.
        data = {'initial': self.initial, 'baseline': self.baseline, 'before': self.before, 'errors': []}

        def capture(key, name, args=None):
            try:
                value = self.run(name, args or {})
                demand(value.get('ok') is not False, value.get('code', 'cli_failed'))
                return value
            except (OSError, ValueError, subprocess.TimeoutExpired, KeyError, TypeError, struct.error) as e:
                code = str(e) if type(e) is ValueError and re.fullmatch('[a-z0-9_]{1,60}', str(e)) else type(e).__name__
                data['errors'].append(key + ':' + code)
                return {}

        state = capture('inspect', 'inspect')
        data['inspect'] = {k: state.get(k) for k in ('revision', 'tempo_bpm', 'ppq', 'tracks')}
        revision = state.get('revision')
        data['render'] = capture('render', 'render')
        data['master'] = capture('master', 'listen')
        data['master'].pop('per_beat', None)
        names = {r['name'].lower(): r for r in state.get('tracks', [])}
        if self.task == 'j3':
            data['critique'] = capture('critique', 'critique')
            if data['critique'].get('revision') != revision:
                data['errors'].append('critique_revision_mismatch')
            # Inspect omits the M2 graph and padded wrapper's original clip lengths.
            try:
                self.project_motion(state)
            except (OSError, ValueError, KeyError, TypeError, AttributeError):
                data['errors'].append('invalid_motion_projection')
            stems = ('Bass', 'Sub', 'Kick')
        elif self.task == 'j7':
            data['sources'] = {m['id']: m['path_relative'] for m in state.get('media', [])}
            stems = ('Space', 'Parallel', 'Bass', 'Pad', 'Kick')
        else:
            stems = ()
        for stem in stems:
            name = names.get(stem.lower(), {}).get('name', stem)
            value = capture(stem, 'listen', {'track': name})
            if self.task != 'j3' or stem != 'Bass':
                value.pop('per_beat', None)
            data[stem.lower()] = value
        if self.task == 'rise':
            for key, bar in [('first', 1), ('last', 8)]:
                data[key] = capture(key, 'listen', {'bars': [bar, bar]}).get('summary', {})
        for key in ('master', 'render', 'first', 'last', *(s.lower() for s in stems)):
            if key in data:
                data[key]['revision'] = revision
        data['final'] = capture('verify', 'inspect').get('revision')
        return data

    def project_motion(self, state):
        demand(state['revision'] == self.revision, 'stale_motion')
        path = self.root / self.current
        local(path)
        demand(path.stat().st_size <= 32 << 20, 'project_limit')
        raw = decode(path.read_bytes())['project']['tracks']
        saved = {t['id']: t for t in raw}
        demand(len(saved) == len(raw) == len(state['tracks']), 'track_count')
        for t in state['tracks']:
            owner = saved[t['id']]
            demand(owner['name'] == t['name'], 'track_identity')
            t['motion'] = owner.get('org.rizzdaw.modulators', {}).get('modulators', [])
            if 'forge' in t:
                t['score_ends'] = [c['start'] + c['length'] for wrapper in owner['clips']
                                   for c in wrapper['org.rizzdaw.forge-score']['clips']]
