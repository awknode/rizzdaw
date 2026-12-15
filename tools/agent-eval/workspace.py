"""Local, fixed-argv CLI adapter. No provider credentials in the child environment."""
import array
import json
import math
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import wave

from grading import TASKS

ROOT = Path(__file__).resolve().parents[2]
TOOLS = ('actions', 'inspect', 'plan', 'apply', 'render', 'listen', 'critique', 'style')
OPS = set('tempo mix master audio clip rack compose style route add_return routing_recipe '
          'bus insert device loop forge forge_rack modulate automate wobble riser trim '
          'crossfade uncrossfade'.split())
STEMS = ('Kick', 'Ghost', 'Bass', 'Pad', 'Drums')
LABEL = r'[A-Za-z0-9][A-Za-z0-9 _-]{0,62}'
WAV = r'[a-zA-Z0-9_-]{1,64}\.wav'
MAX_ARGS = 65536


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


def sibling(root, filename, limit):
    demand(re.fullmatch(WAV, filename) or filename in ('Song.rizz.json', 'style.json'), 'unsafe_asset')
    file = root / filename
    demand(not file.is_symlink() and file.is_file() and file.resolve().parent == root.resolve()
           and file.stat().st_size <= limit, 'missing_or_unsafe_fixture')
    return file.read_bytes()


def blank():
    return dict(rizz='project', schema_version=1, app_version='0.9.0', project=dict(
        id='da2105ca-03f0-4431-abd0-872a52426f0c', title='Evaluation', tempo_bpm=120,
        created_utc='2026-01-01T00:00:00Z', modified_utc='2026-01-01T00:00:00Z', ppq=960,
        sample_rate_hint=48000, loop=dict(start_ticks=0, end_ticks=3840, enabled=False),
        tracks=[], media=[], extensions={}, master=dict(volume_db=0, devices=[])))


def routing_stems(root):
    # Match the three-bar B8 CLI probe, including its quarter-beat lead-in.
    for name in STEMS:
        pcm = array.array('h')
        for i in range(226800):
            age = ((i - 9450) % 37800) / 44100
            if name == 'Kick':
                x = .48 * math.sin(math.tau * 62 * age) * math.sin(math.tau * 10 * age)**2 if age < .05 else 0
            elif name == 'Ghost':
                x = .8 * math.sin(math.tau * 100 * age) if age < .11 else 0
            else:
                amp, hz = {'Bass': (.26, 320), 'Pad': (.15, 400), 'Drums': (.05, 3000)}[name]
                x = amp * math.sin(math.tau * hz * i / 44100)
            pcm.append(int(32767 * x))
        if sys.byteorder != 'little':
            pcm.byteswap()
        with wave.open(str(root / (name + '.wav')), 'wb') as out:
            out.setparams((1, 2, 44100, 0, 'NONE', 'not compressed'))
            out.writeframes(pcm.tobytes())


class Workspace:
    def __init__(self, task, cli, root, fixtures):
        self.task, self.cli, self.root = task, cli, root
        self.spec = TASKS[task]
        self.current = 'Song.rizz.json'
        self.serial = 0
        self.assets = set()
        self.applied = []
        song = blank()
        if task == 'j7':
            routing_stems(root)
            self.assets = {s + '.wav' for s in STEMS}
        elif task != 'j3':
            demand(fixtures is not None, 'missing_fixture')
            source = fixtures / task
            demand(not source.is_symlink(), 'unsafe_fixture')
            song = decode(sibling(source, self.current, 2 << 20))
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
        (root / self.current).write_text(encode(song), encoding='utf-8')
        self.before = self.run('listen', {})['summary'] if task in ('mud', 'g7') else None

    def invoke(self, argv, body=None):
        env = {k: os.environ[k] for k in ('SystemRoot', 'WINDIR') if k in os.environ}
        env.update({k: str(self.root) for k in ('HOME', 'TMPDIR', 'TEMP', 'TMP', 'LOCALAPPDATA')})
        with tempfile.TemporaryFile(dir=self.root) as output:
            proc = subprocess.run([str(self.cli), *argv], cwd=self.root, shell=False, env=env,
                                  input=encode(body).encode() if body else b'', stdout=output,
                                  stderr=subprocess.DEVNULL, timeout=180, check=False)
            demand(output.tell() <= 32 << 20, 'output_limit')
            output.seek(0)
            if argv[0] == 'render':
                demand(proc.returncode == 0 and (self.root / argv[2]).stat().st_size > 44, 'render_failed')
                return {'ok': True}
            raw = output.read()
            if not raw:
                raise ValueError(argv[0] + '_failed')
            result = decode(raw)
            demand(isinstance(result, dict), 'bad_cli_result')
            if proc.returncode or result.get('ok') is False:
                error = result.get('error', {})
                return {'ok': False, 'code': error.get('code', 'cli_failed'),
                        'index': error.get('index'), 'message': error.get('message', '')[:300]}
            return result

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
            out = f'edit-{self.serial}.rizz'
            value = self.invoke([name, song, '-'] + ([out] if name == 'apply' else []), args)
            if name == 'apply' and value.get('ok') is True:
                demand((self.root / out).is_file() and not (self.root / out).is_symlink(), 'apply_failed')
                self.current = out
                self.applied.extend(args['actions'])
            return value
        if name == 'render':
            return self.invoke(['render', song, f'mix-{self.serial}.wav', '--range', str(self.spec.bars)])
        if name == 'critique':
            bank = ROOT / 'examples' / 'styles' / self.spec.style
            demand(not bank.is_symlink() and bank.is_dir(), 'style_unavailable')
            local = self.root / 'bank'
            local.mkdir(exist_ok=True)
            (local / 'style.json').write_bytes(sibling(bank, 'style.json', 256 << 10))
            return self.invoke(['critique', song, '--style', './bank', '--range', f'1:{self.spec.bars}'])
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
        data = {'edited': bool(self.applied), 'before': self.before,
                'riser': any(a['op'] == 'riser' for a in self.applied), 'errors': []}

        def capture(key, name, args=None):
            try:
                value = self.run(name, args or {})
                demand(value.get('ok') is not False, 'cli_failed')
                return value
            except (OSError, ValueError, subprocess.TimeoutExpired, KeyError, TypeError):
                data['errors'].append(key)
                return {}

        data['rendered'] = capture('render', 'render').get('ok', False)
        state = capture('inspect', 'inspect')
        data['inspect'] = {'tracks': state.get('tracks', []), 'tempo_bpm': state.get('tempo_bpm')}
        data['master'] = capture('master', 'listen')
        data['master'].pop('per_beat', None)
        names = {r['name'].lower(): r for r in data['inspect']['tracks']}
        if self.task == 'j3':
            data['critique'] = capture('critique', 'critique')
            bass = names.get('bass', {})
            data['bass'] = capture('bass', 'listen', {'track': bass.get('name', 'Bass')})
            data['sub'] = capture('sub', 'listen', {'track': names.get('sub', {}).get('name', 'Sub')}).get('summary', {})
            patch = bass.get('forge', {}).get('patch', {})
            data['program'] = (patch.get('set', {}).get('lfo1.pattern') or {}).get('steps', [])
            for action in self.applied:
                if action['op'] == 'wobble' and action['track'] in (bass.get('name'), bass.get('id')):
                    data['program'] = [{'length': action.get('step', '1/4'), 'rate': rate}
                                       for rate in action['pattern']]
        elif self.task == 'j7':
            for stem in ('Space', 'Parallel'):
                data[stem.lower()] = capture(stem, 'listen', {'track': stem}).get('summary', {})
        elif self.task == 'rise':
            for key, bar in [('first', 1), ('last', 8)]:
                data[key] = capture(key, 'listen', {'bars': [bar, bar]}).get('summary', {})
        return data
