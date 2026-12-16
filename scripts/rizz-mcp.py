"""Local RizzDAW MCP stdio server (Python 3.10+). See docs/mcp.md."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import socket
import stat
import subprocess
import sys
import tempfile
import time
# Windows consoles commonly use a legacy code page; never let a non-ASCII
# status glyph crash the report.
sys.stdout.reconfigure(errors="replace")
sys.stderr.reconfigure(errors="replace")

PROTOCOL = '2025-06-18'
MAX_LINE = 1 << 20
MAX_ENTRIES = 4096
TIMEOUT = 30
LINK_LIMIT = 16384
LINK_TIMEOUT = 2
TRANSPORT = ['play', 'pause', 'stop', 'seek']
MAX_TICKS = 1_000_000_000
RESERVED = re.compile(r'CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|(?:COM|LPT)[0-9¹²³]', re.I)
SONG_OPTIONS = {
    'bars': {'type': 'integer', 'minimum': 1, 'maximum': 16},
    'bpm': {'type': 'number', 'minimum': 20, 'maximum': 999},
    'root': {'type': 'integer', 'minimum': 24, 'maximum': 84, 'description': 'MIDI note'},
    'scale': {'type': 'string', 'enum': ['major', 'minor']},
    'swing': {'type': 'integer', 'minimum': 0, 'maximum': 60, 'description': 'Percent'},
}
PRESETS = ['pulse', 'house', 'breaks', 'empty']
SOUNDS = ['kick', 'snare', 'hat', 'clap', 'perc'] + [f'slice:{i}' for i in range(1, 17)]


def encode(value):
    return json.dumps(value, ensure_ascii=False, allow_nan=False, separators=(',', ':'))


def unique_object(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError('Duplicate JSON field')
    return obj


def failure(code, message):
    return {'ok': False, 'error': {'code': code, 'message': message}}


def plain_name(name):
    return (isinstance(name, str) and 0 < len(name) <= 255 and name.isprintable()
            and name[0] not in ' .-' and name[-1] not in ' .'
            and '..' not in name and not re.search(r'[<>:"/\\|?*]', name)
            and not RESERVED.fullmatch(name.partition('.')[0].rstrip()))


def project_name(name):
    return plain_name(name) and name.lower().endswith(('.rizz', '.rizz.json'))


def wav_name(name):
    return plain_name(name) and name.lower().endswith('.wav')


def ordinary(path, directory=False):
    try:
        info = path.lstat()
    except FileNotFoundError:
        return False
    if getattr(info, 'st_file_attributes', 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT:
        return False
    if directory:
        return stat.S_ISDIR(info.st_mode)
    return stat.S_ISREG(info.st_mode) and info.st_nlink == 1


def workshop_path(folder, name, accepts):
    if not isinstance(name, str):
        return None
    # Validate raw components before Path can normalize away separators or dots.
    parent, slash, filename = name.partition('/')
    if not slash:
        return folder / name if accepts(name) else None
    if plain_name(parent) and accepts(filename) and ordinary(folder / parent, directory=True):
        return folder / parent / filename
    return None


def input_wav(folder, name):
    path = workshop_path(folder, name, wav_name)
    return path if path is not None and ordinary(path) else None


def list_files(folder, key, accepts):
    files, pending = [], [folder]
    remaining = MAX_ENTRIES
    while pending:
        current = pending.pop()
        with os.scandir(current) as entries:
            for entry in entries:
                remaining -= 1
                if remaining < 0:
                    return failure('too_large', f'Choose a smaller workshop (limit {MAX_ENTRIES} entries).')
                path = current / entry.name
                if accepts(entry.name) and ordinary(path):
                    files.append(path.relative_to(folder).as_posix())
                elif current == folder and plain_name(entry.name) and ordinary(path, directory=True):
                    pending.append(path)
    return {'ok': True, key: sorted(files)}


def object_schema(optional=(), **fields):
    return {'type': 'object', 'properties': fields, 'additionalProperties': False,
            'required': [key for key in fields if key not in optional]}


def rack_schema():
    pad = object_schema(
        sound={'type': 'string', 'enum': SOUNDS},
        gain_db={'type': 'number', 'minimum': -60, 'maximum': 6},
        steps={'type': 'array', 'minItems': 16, 'maxItems': 16,
               'items': {'type': 'integer', 'minimum': 0, 'maximum': 127},
               'description': 'Sixteenth-note velocities; 0 is a rest.'})
    rack = object_schema(version={'type': 'integer', 'const': 1}, swing=SONG_OPTIONS['swing'],
                         pads={'type': 'array', 'minItems': 4, 'maxItems': 4, 'items': pad})
    return {'oneOf': [{'type': 'string', 'enum': PRESETS}, rack]}


def tools(write, live, transport, review=False):
    song = {'type': 'string', 'description': 'Project from rizz_songs, e.g. Idea/Song.rizz'}
    wav = {'type': 'string', 'description': 'Workshop WAV from rizz_wavs, e.g. Idea/Drums.wav'}
    recipe = object_schema(
        version={'type': 'integer', 'const': 1},
        revision={'type': 'string', 'description': 'Source revision from rizz_inspect'},
        actions={'type': 'array', 'items': {'type': 'object'},
                 'description': 'Ordered edits from rizz_actions'})

    def tool(name, description, optional=(), **fields):
        return {'name': name, 'description': description,
                'inputSchema': object_schema(optional, **fields),
                'annotations': {'readOnlyHint': name not in ('rizz_apply', 'rizz_new_song', 'rizz_beat', 'rizz_transport'),
                                'openWorldHint': False, 'destructiveHint': False}}

    catalog = [
        tool('rizz_actions', 'Discover supported recipe actions, limits and examples.'),
        tool('rizz_style', 'List installed style IDs, names and BPM ranges for style recipes.'),
        tool('rizz_songs', 'List projects here and one folder deep.'),
        tool('rizz_wavs', 'List WAV files here and one folder deep.'),
        tool('rizz_analyze', 'Measure WAV sample peak, clipping, RMS, correlation and loudness.', wav=wav),
        tool('rizz_align', 'Estimate recorded lag against a same-rate reference WAV. No changes are applied.',
             reference=wav, recorded=wav),
        tool('rizz_inspect', 'Read tracks, clips, IDs and source revision.', song=song),
        tool('rizz_plan', 'Preview all edits without saving.', song=song, recipe=recipe),
    ]
    if review:
        saved = {'type': 'string', 'description': 'Saved .rizz in the workshop, e.g. Idea/Song.rizz'}
        bars = {'type': 'string', 'pattern': '^[1-9][0-9]{0,8}:[1-9][0-9]{0,8}$',
                'description': 'Inclusive first:last bar, e.g. 1:4'}
        catalog.extend([
            tool('rizz_listen', 'Measure the saved mix or a unique post-fader track.',
                 optional=('range', 'track'), song=saved, range=bars,
                 track={'type': 'string', 'minLength': 1, 'maxLength': 128}),
            tool('rizz_critique', 'Compare a saved mix with an installed style from rizz_style.',
                 optional=('range',), song=saved, range=bars,
                 style={'type': 'string', 'pattern': '^[a-z0-9][a-z0-9_-]{0,31}$'}),
        ])
    if live:
        catalog.append(tool('rizz_live_status', 'Read the paired desktop transport snapshot (960 ticks per quarter).'))
    if transport:
        control = tool('rizz_transport', 'Request desktop playback control. Check rizz_live_status for actual state.',
                       action={'type': 'string', 'enum': TRANSPORT}, optional=('ticks',),
                       ticks={'type': 'integer', 'minimum': 0, 'maximum': MAX_TICKS,
                              'description': 'Absolute position at 960 PPQ. Required only for seek.'})
        control['inputSchema'].update({'if': {'properties': {'action': {'const': 'seek'}}},
                                       'then': {'required': ['ticks']}, 'else': {'not': {'required': ['ticks']}}})
        catalog.append(control)
    if write:
        catalog.append(tool('rizz_beat', 'Write one bar from a preset or rack. Supply sample only for slice pads.',
                            optional=('bpm', 'sample'), rack=rack_schema(), sample=wav,
                            bpm={**SONG_OPTIONS['bpm'], 'default': 120},
                            output={'type': 'string', 'description': 'New .wav here or one folder deep'}))
        catalog.append(tool('rizz_new_song', 'Create Chords, Bass and Lead in a new folder. Inspect the returned song.',
                            folder={'type': 'string', 'description': 'One unused plain folder name'}, **SONG_OPTIONS))
        catalog.append(tool('rizz_apply', 'Save approved edits to a new sibling project.',
                            song=song, recipe=recipe,
                            output={'type': 'string', 'description': 'New sibling .rizz or .rizz.json filename'}))
    return {item['name']: item for item in catalog}


def link_object(raw):
    value = json.loads(raw.decode('utf-8'), object_pairs_hook=unique_object)
    if not isinstance(value, dict) or type(value.get('version')) is not int or value['version'] != 1:
        raise ValueError
    encode(value).encode('utf-8')  # No non-finite numbers or lone surrogates, including in extras.
    return value


def pairing(path):
    # Only the host selects this file. Do not follow links or read devices/pipes.
    try:
        if (not path.is_absolute() or str(path).startswith(('//', '\\\\')) or '..' in path.parts
                or not all(ordinary(p, directory=True) for p in reversed(path.parents)) or not ordinary(path)):
            return None
        with path.open('rb') as source:
            info = os.fstat(source.fileno())
            if os.name == 'posix' and (info.st_uid != os.geteuid() or info.st_mode & 0o077):
                return None
            raw = source.read(LINK_LIMIT + 1)
        if len(raw) > LINK_LIMIT:
            return None
        value = link_object(raw)
        if (value.keys() == {'version', 'port', 'token'} and type(value['port']) is int
                and 1024 <= value['port'] <= 65535 and isinstance(value['token'], str)
                and re.fullmatch('[0-9a-f]{12}4[0-9a-f]{3}[89ab][0-9a-f]{15}', value['token'])):
            return value
    except (OSError, ValueError, RecursionError):
        pass
    return None


def exchange(pair, action):
    request = encode({'version': 1, 'token': pair['token'], **action}).encode('utf-8') + b'\n'
    deadline = time.monotonic() + LINK_TIMEOUT

    def remaining():
        seconds = deadline - time.monotonic()
        if seconds <= 0:
            raise TimeoutError
        return seconds

    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as peer:
        peer.settimeout(remaining())
        peer.connect(('127.0.0.1', pair['port']))
        peer.settimeout(remaining())
        peer.sendall(request)
        reply = bytearray()
        while len(reply) < LINK_LIMIT:
            peer.settimeout(remaining())
            chunk = peer.recv(LINK_LIMIT - len(reply))
            if not chunk:
                break
            reply.extend(chunk)
            if b'\n' in chunk:
                if chunk.index(b'\n') != len(chunk) - 1:
                    raise ValueError
                return link_object(reply)
    raise ValueError


def link_result(reply, action):
    # Never relay peer strings: even a loopback port may have changed hands.
    if reply.get('ok') is False:
        problem = reply.get('error')
        if (not isinstance(problem, dict) or not isinstance(problem.get('code'), str)
                or not isinstance(problem.get('message'), str)):
            raise ValueError
        code = problem['code']
        if code not in ('busy', 'expired', 'unauthorized', 'transport_denied', 'invalid_request', 'timeout', 'rejected'):
            code = 'link_rejected'
        return failure(code, 'Check Agent Link permissions and current transport in the desktop app.')
    status = reply.get('status')
    accepted = action != 'status'
    if (reply.get('ok') is not True or reply.get('action') != action or not isinstance(status, dict)
            or reply.get('accepted', accepted) is not accepted
            or type(status.get('playing')) is not bool or type(status.get('transport_allowed')) is not bool
            or type(status.get('position_ticks')) is not int or status['position_ticks'] < 0
            or type(status.get('track_count')) is not int or status['track_count'] < 0
            or type(status.get('sample_rate')) is not int or status['sample_rate'] <= 0
            or type(status.get('tempo_bpm')) not in (int, float) or status['tempo_bpm'] <= 0):
        raise ValueError
    snapshot = {key: status[key] for key in ('playing', 'transport_allowed', 'position_ticks',
                                             'track_count', 'sample_rate', 'tempo_bpm')}
    if type(status.get('null_audio')) is bool:
        snapshot['null_audio'] = status['null_audio']
    if type(status.get('position_samples')) is int:
        snapshot['position_samples'] = status['position_samples']
    return {'ok': True, 'action': action, 'status': snapshot, 'accepted': accepted}


def live_call(config, args):
    action = args['action']
    if action == 'seek':
        if type(args.get('ticks')) is not int or not 0 <= args['ticks'] <= MAX_TICKS:
            return failure('invalid_ticks', 'Seek requires integer ticks from 0 to 1000000000.')
    elif 'ticks' in args:
        return failure('invalid_ticks', 'Only seek accepts ticks.')
    if not config.pair or config.pair != pairing(config.live_session):
        return failure('invalid_pairing', 'Restart the bridge with a fresh private Agent Link pairing file.')
    try:
        return link_result(exchange(config.pair, args), action)
    except TimeoutError:
        return failure('timeout', 'Agent Link timed out. Check desktop state before retrying.')
    except OSError:
        return failure('link_unavailable', 'Check the desktop session and Agent Link before retrying.')
    except (ValueError, RecursionError):
        return failure('invalid_reply', 'Unexpected Agent Link reply. Check desktop state before retrying.')


def invoke(command, data=b''):
    proc = subprocess.run(command, input=data, capture_output=True, timeout=TIMEOUT)
    # new-song reports failures on stdout, recipe commands on stderr.
    result = json.loads((proc.stdout or proc.stderr).decode('utf-8'))
    if not isinstance(result, dict) or result.get('ok') is not (proc.returncode == 0):
        raise ValueError('unexpected CLI response')
    return result


def review_input(path, limit, deadline, dest=None):
    """Read only a pinned regular file; check names again after copying."""
    def checked():
        if not all(ordinary(p, directory=True) for p in reversed(path.parents)) or not ordinary(path):
            raise ValueError('unavailable review source')
        return path.lstat()

    def stamp(info):
        if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or not info.st_ino:
            raise ValueError('not an ordinary file')
        return info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns, info.st_ctime_ns

    before = checked()
    if not 0 < before.st_size <= limit:
        raise ValueError('invalid review source size')
    flags = (os.O_RDONLY | getattr(os, 'O_BINARY', 0) | getattr(os, 'O_NOFOLLOW', 0)
             | getattr(os, 'O_NONBLOCK', 0))
    digest = hashlib.sha256()
    with os.fdopen(os.open(path, flags), 'rb') as src:
        if stamp(os.fstat(src.fileno())) != stamp(before) or stamp(checked()) != stamp(before):
            raise ValueError('review input changed')
        remaining = before.st_size
        while remaining:
            if time.monotonic() >= deadline:
                raise subprocess.TimeoutExpired('review', TIMEOUT)
            chunk = src.read(min(remaining, 65536))
            if not chunk:
                raise ValueError('short review read')
            if dest is not None:
                dest.write(chunk)
            digest.update(chunk)
            remaining -= len(chunk)
        if (src.read(1) or stamp(os.fstat(src.fileno())) != stamp(before)
                or stamp(checked()) != stamp(before)):
            raise ValueError('review input changed')
    return before.st_size, stamp(before), digest.digest()


def review(config, name, args):
    """Private, revision-bound copy for the no-plugin review CLI."""
    song = workshop_path(config.folder, args['song'], project_name)
    if song is None or song.suffix.lower() != '.rizz' or not ordinary(song):
        return failure('invalid_song', 'Choose a regular .rizz from rizz_songs.')
    options = []
    if 'range' in args:
        bars = args['range']
        if (not isinstance(bars, str) or not re.fullmatch('[1-9][0-9]{0,8}:[1-9][0-9]{0,8}', bars)
                or int(bars.split(':')[0]) > int(bars.split(':')[1])):
            return failure('invalid_range', 'Use an inclusive first:last bar range.')
        options.extend(['--range', bars])
    if name == 'rizz_critique':
        style = args['style']
        if not isinstance(style, str) or not re.fullmatch('[a-z0-9][a-z0-9_-]{0,31}', style):
            return failure('invalid_style', 'Use an installed ID from rizz_style.')
        options.extend(['--style', style])
    if 'track' in args:
        track = args['track']
        if (not isinstance(track, str) or not track.isprintable() or not track.strip()
                or len(track) > 128 or track.startswith('--')):
            return failure('invalid_track', 'Choose one exact track name.')
        options.extend(['--track', track])

    deadline = time.monotonic() + TIMEOUT
    def query(*argv, limit):
        # Do not send path-bearing diagnostics or arbitrary inspect fields to MCP.
        with tempfile.TemporaryFile() as output:
            child = subprocess.run([config.cli, *argv], stdin=subprocess.DEVNULL,
                                   stdout=output, stderr=subprocess.DEVNULL,
                                   timeout=max(0, deadline - time.monotonic()))
            if child.returncode or not 0 < output.tell() <= limit:
                raise ValueError('review refused')
            output.seek(0)
            obj = json.loads(output.read().decode('utf-8'), object_pairs_hook=unique_object)
        if (not isinstance(obj, dict) or obj.get('ok') is not True
                or type(obj.get('version')) is not int or obj['version'] != 1):
            raise ValueError('invalid review receipt')
        return obj

    try:
        with tempfile.TemporaryDirectory(prefix='rizz-review-') as folder:
            copy = Path(folder) / 'snapshot.rizz'
            with copy.open('xb') as out:
                sources = [(song, review_input(song, 2 << 20, deadline, out))]
            inspection = query('inspect', copy, limit=8 << 20)
            revision = inspection['revision']
            if (not re.fullmatch('[0-9a-f]{64}', revision) or inspection['read_only']
                    or inspection['warnings'] or len(inspection['media']) > MAX_ENTRIES):
                raise ValueError('invalid project')
            remaining = 96 << 20
            for row in inspection['media']:
                rel = row['path_relative']
                if not isinstance(rel, str):
                    raise ValueError('no relative media')
                # Enforce workshop depth including the song's own directory.
                prefix = args['song'].rpartition('/')[0]
                source = input_wav(config.folder, prefix + '/' + rel if prefix else rel)
                if source is None or row['path_absolute'] not in (rel, str(source)):
                    raise ValueError('nonportable media')
                target = copy.parent / rel
                target.parent.mkdir(exist_ok=True)
                with target.open('xb') as out:
                    identity = review_input(source, remaining, deadline, out)
                remaining -= identity[0]
                sources.append((source, identity))
            result = query('workshop-report', copy, '--revision', revision, *options, limit=400 << 10)
            report = result['report']
            if (result['revision'] != revision or not isinstance(report, dict) or 'frames' in report
                    or ('findings' if name == 'rizz_critique' else 'summary') not in report):
                raise ValueError('wrong report')
            result = dict(ok=True, version=1, revision=revision, report=report)
            if len(json.dumps(result, separators=(',', ':'))) > 400 << 10:
                raise ValueError('large report')
            # Verify the selected project last, including every inactive WAV.
            for source, identity in reversed(sources):
                if review_input(source, identity[0], deadline) != identity:
                    raise ValueError('stale source')
        if time.monotonic() >= deadline:
            raise subprocess.TimeoutExpired('review', TIMEOUT)
        return result
    except (KeyError, OSError, TypeError, ValueError, RecursionError):
        return failure('review_refused', 'Check the saved revision, local media, style and range.')


def analyze(config, name):
    path = input_wav(config.folder, name)
    if path is None:
        return failure('invalid_wav', 'Choose a regular WAV from rizz_wavs.')
    # Analyze emits a bare report on success and path-bearing text on stderr on failure.
    proc = subprocess.run([config.cli, 'analyze', path], stdin=subprocess.DEVNULL,
                          capture_output=True, timeout=TIMEOUT)
    if proc.returncode:
        return failure('invalid_wav', 'Check that this is a readable mono or stereo WAV.')
    report = json.loads(proc.stdout.decode('utf-8'))
    if not isinstance(report, dict) or 'sample_peak' not in report:
        raise ValueError('unexpected analysis report')
    return {**report, 'ok': True, 'wav': name}


def beat(config, args):
    output = workshop_path(config.folder, args['output'], wav_name)
    if output is None:
        return failure('invalid_output', 'Choose a new .wav here or in one existing folder.')
    if os.path.lexists(output):
        return failure('output_exists', 'Choose an unused WAV name.')
    bpm = args.get('bpm', 120)
    if type(bpm) not in (int, float) or not 20 <= bpm <= 999:
        return failure('invalid_option', 'Choose a tempo from 20 to 999 BPM.')

    rack = args['rack']
    data = b''
    sliced = False
    if isinstance(rack, dict):
        pads = rack.get('pads')
        if (not isinstance(pads, list) or len(pads) != 4
                or not all(isinstance(p, dict) and p.get('sound') in SOUNDS for p in pads)):
            return failure('invalid_rack', 'Supply four pads with valid sounds.')
        sliced = any(p['sound'].startswith('slice:') for p in pads)
        data = encode(rack).encode('utf-8')  # The CLI validates the complete rack before decoding.
        source = '-'
    elif rack in PRESETS:
        source = rack  # Never pass an arbitrary string: the CLI also accepts JSON paths.
    else:
        return failure('invalid_rack', 'Supply a preset name or a rack object.')

    command = [config.cli, 'beat', source, output, '--bpm', str(bpm)]
    if sliced != ('sample' in args):
        return failure('invalid_sample', 'Supply one sample WAV exactly when using slice pads.')
    if sliced:
        sample = input_wav(config.folder, args['sample'])
        if sample is None:
            return failure('invalid_sample', 'Choose a regular WAV from rizz_wavs.')
        command.extend(['--sample', sample])
    result = invoke(command, data)
    if result['ok']:
        result['output'] = args['output']
    elif result['error']['code'] == 'io':
        return failure('io', 'Check sample format and size (16 MiB max), and output permissions.')
    return result


def new_song(config, args):
    folder = args['folder']
    if not plain_name(folder):
        return failure('invalid_folder', 'Supply one plain folder name.')
    target = config.folder / folder
    if os.path.lexists(target):
        return failure('output_exists', 'Choose an unused folder name.')
    command = [config.cli, 'new-song', target]
    for key, spec in SONG_OPTIONS.items():
        value = args[key]
        if 'enum' in spec:
            valid = value in spec['enum']
        else:
            types = (int, float) if spec['type'] == 'number' else (int,)
            valid = type(value) in types and spec['minimum'] <= value <= spec['maximum']
        if not valid:
            return failure('invalid_option', f'Check {key} against the rizz_new_song schema.')
        command.extend(['--' + key, str(value)])
    result = invoke(command)
    if result['ok']:
        result['song'] = result['project'] = f'{folder}/Song.rizz'
    return result


def execute(config, name, args):
    if name == 'rizz_live_status':
        return live_call(config, {'action': 'status'})
    if name == 'rizz_transport':
        if args['action'] not in TRANSPORT:
            return failure('invalid_action', 'Choose play, pause, stop or seek.')
        return live_call(config, args)
    folder = config.folder
    if not ordinary(folder, directory=True):
        return failure('io', 'Workshop unavailable.')
    if name in ('rizz_listen', 'rizz_critique'):
        if not getattr(config, 'allow_review', False):
            return failure('disabled', 'Saved project review is disabled.')
        return review(config, name, args)
    if name == 'rizz_songs':
        return list_files(folder, 'songs', project_name)
    if name == 'rizz_style':
        return invoke([config.cli, 'style', 'list'])
    if name == 'rizz_wavs':
        return list_files(folder, 'wavs', wav_name)
    if name == 'rizz_analyze':
        return analyze(config, args['wav'])
    if name == 'rizz_align':
        reference = input_wav(folder, args['reference'])
        recorded = input_wav(folder, args['recorded'])
        if reference is None or recorded is None:
            return failure('invalid_wav', 'Choose two regular WAV files from rizz_wavs.')
        return invoke([config.cli, 'align', reference, recorded])
    if name == 'rizz_beat':
        return beat(config, args)
    if name == 'rizz_new_song':
        return new_song(config, args)

    command = [config.cli, name.removeprefix('rizz_')]
    data = b''
    if 'song' in args:
        song = workshop_path(folder, args['song'], project_name)
        if song is None or not ordinary(song):
            return failure('invalid_song', 'Choose a regular project from rizz_songs.')
        command.append(song)
    if 'recipe' in args:
        recipe = args['recipe']
        revision = recipe.get('revision') if isinstance(recipe, dict) else None
        if not isinstance(revision, str) or not revision:
            return failure('invalid_recipe', 'Supply recipe.revision from rizz_inspect.')
        actions = recipe.get('actions')
        if not isinstance(actions, list):
            return failure('invalid_recipe', 'Supply an array of actions.')
        for index, action in enumerate(actions):
            if isinstance(action, dict) and action.get('op') == 'audio':
                file = action.get('file')
                if not wav_name(file) or not ordinary(song.parent / file):
                    result = failure('invalid_action', 'Audio requires a regular sibling WAV filename.')
                    result['error']['index'] = index
                    return result
        data = encode(recipe).encode('utf-8')
        command.append('-')
    if 'output' in args:
        dest = args['output']
        output = song.parent / dest if project_name(dest) else workshop_path(folder, dest, project_name)
        if output is None or output.parent != song.parent:
            return failure('invalid_output', 'Supply a sibling .rizz or .rizz.json filename.')
        # Includes dangling links. The CLI also publishes atomically without replacement.
        if os.path.lexists(output):
            return failure('output_exists', 'Choose an unused project name.')
        command.append(output)

    result = invoke(command, data)
    if 'output' in args and result['ok']:
        result['output'] = output.relative_to(folder).as_posix()
    return result


def call(config, name, args):
    try:
        result = execute(config, name, args)
    except subprocess.TimeoutExpired:
        result = failure('timeout', 'CLI timed out. Check rizz_songs or rizz_wavs before retrying a write.')
    except OSError:
        result = failure('io', 'Check the configured CLI and folder permissions.')
    except (ValueError, RecursionError):
        result = failure('cli_error', 'Expected a JSON response from a compatible RizzDAW CLI.')
    return {'isError': not result['ok'], 'structuredContent': result,
            'content': [{'type': 'text', 'text': encode(result)}]}


def error(code, message, request_id=None):
    return {'jsonrpc': '2.0', 'id': request_id, 'error': {'code': code, 'message': message}}


class Server:
    def __init__(self, config):
        self.config = config
        config.pair = pairing(config.live_session) if config.live_session else None
        self.catalog = tools(config.allow_write, bool(config.live_session), config.allow_transport,
                             getattr(config, 'allow_review', False))
        self.phase = 'new'

    def handle(self, request):
        if (not isinstance(request, dict) or request.get('jsonrpc') != '2.0'
                or not isinstance(request.get('method'), str)):
            return error(-32600, 'Invalid request')
        method = request['method']
        params = request.get('params', {})
        if 'id' not in request:
            if method == 'notifications/initialized' and self.phase == 'starting':
                self.phase = 'ready'
            return None  # Never run tools from notifications.
        key = request['id']
        if type(key) not in (str, int):
            return error(-32600, 'Invalid request id')
        if not isinstance(params, dict):
            return error(-32602, 'Expected object params', key)

        if method == 'ping':
            result = {}
        elif method == 'initialize' and self.phase == 'new':
            if not isinstance(params.get('protocolVersion'), str):
                return error(-32602, 'Missing protocolVersion', key)
            self.phase = 'starting'
            result = {'protocolVersion': PROTOCOL, 'capabilities': {'tools': {}},
                      'serverInfo': {'name': 'rizzdaw', 'version': '1.0.0'}}
        elif self.phase != 'ready':
            return error(-32002, 'Complete MCP initialization first', key)
        elif method == 'tools/list':
            result = {'tools': list(self.catalog.values())}
        elif method == 'tools/call':
            name = params.get('name')
            args = params.get('arguments', {})
            if not isinstance(name, str) or name not in self.catalog:
                return error(-32602, 'Unknown or disabled tool', key)
            schema = self.catalog[name]['inputSchema']
            if (not isinstance(args, dict) or not args.keys() <= schema['properties'].keys()
                    or not args.keys() >= set(schema['required'])):
                return error(-32602, 'Check required and unexpected tool arguments', key)
            result = call(self.config, name, args)
        else:
            return error(-32601, 'Method not found', key)
        return {'jsonrpc': '2.0', 'id': key, 'result': result}


def serve(server):
    stream = sys.stdin.buffer
    while line := stream.readline(MAX_LINE + 1):
        if len(line) > MAX_LINE:
            while line and not line.endswith(b'\n'):
                line = stream.readline(MAX_LINE + 1)
            reply = error(-32600, 'Request exceeds 1 MiB')
        else:
            try:
                message = json.loads(line.decode('utf-8'), object_pairs_hook=unique_object)
                encode(message).encode('utf-8')  # Reject non-finite numbers and lone surrogates.
                reply = server.handle(message)
            except (ValueError, RecursionError):
                reply = error(-32700, 'Invalid JSON')
        if reply is not None:
            wire = json.dumps(reply, separators=(',', ':')).encode('ascii') + b'\n'
            if len(wire) > MAX_LINE:
                wire = encode(error(-32603, 'Response too large', reply['id'])).encode('utf-8') + b'\n'
                if len(wire) > MAX_LINE:  # Even the id alone is too large to echo safely.
                    wire = encode(error(-32603, 'Response too large')).encode('utf-8') + b'\n'
            sys.stdout.buffer.write(wire)
            sys.stdout.buffer.flush()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument('--cli', type=Path, required=True)
    parser.add_argument('--folder', type=Path, required=True)
    parser.add_argument('--allow-write', action='store_true', help='Enable new songs, beat WAVs and project copies')
    parser.add_argument('--allow-review', action='store_true', help='Enable read-only listening and critique of saved workshop projects')
    parser.add_argument('--live-session', type=Path, help='Read desktop status via this private Agent Link pairing file')
    parser.add_argument('--allow-transport', action='store_true', help='Enable live play, pause, stop and seek requests')
    options = parser.parse_args()
    if options.allow_transport and not options.live_session:
        parser.error('--allow-transport requires --live-session.')
    for path in (options.cli, options.folder):
        if not path.is_absolute() or str(path).startswith(('//', '\\\\')) or path.is_symlink():
            parser.error('Use absolute local paths without links.')
    if '..' in options.folder.parts or not all(ordinary(p, directory=True) for p in
                                               [*reversed(options.folder.parents), options.folder]):
        parser.error('Expected a local workshop without symlink ancestors or traversal.')
    if not options.cli.is_file() or not os.access(options.cli, os.X_OK):
        parser.error('Expected an existing folder and executable CLI.')
    if os.name == 'nt' and options.cli.suffix.lower() != '.exe':
        parser.error('Expected a CLI executable (.exe).')
    serve(Server(options))
