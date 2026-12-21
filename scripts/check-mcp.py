"""Black-box test of the stdio bridge with a Link-capable RizzDAW CLI."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import random
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import uuid
import wave
# Windows consoles commonly use a legacy code page; never let a non-ASCII
# status glyph crash the report.
sys.stdout.reconfigure(errors="replace")
sys.stderr.reconfigure(errors="replace")

ROOT = Path(__file__).resolve().parents[1]
DEMO = ROOT / 'examples' / 'afterglow' / 'Afterglow-Mix.rizz.json'


def request(method, **params):
    return {'jsonrpc': '2.0', 'method': method, 'params': params}


def tool(name, **args):
    return request('tools/call', name='rizz_' + name, arguments=args)


def data(reply, error=None):
    result = reply['result']
    value = result['structuredContent']
    assert json.loads(result['content'][0]['text']) == value
    assert result['isError'] == (error is not None) == (not value['ok']), str(value)[:400]
    if error:
        assert value['error']['code'] == error, value
    return value


def verify_live(session, folder):
    path = folder.parent / 'Private pairing.json'
    status = tool('live_status')
    play = tool('transport', action='play')
    denied = session(status, play, write=True)
    assert all(reply['error']['code'] == -32602 for reply in denied)
    flags = ['--live-session', path]
    control = [*flags, '--allow-transport']
    token = uuid.uuid4().hex
    snapshot = dict(playing=False, position_ticks=960, track_count=2, sample_rate=48000,
                    tempo_bpm=121.5, transport_allowed=True, null_audio=True)

    def success(action):
        return dict(version=1, ok=True, action=action, accepted=action != 'status',
                    status=dict(snapshot, extra=token), path=str(path))

    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as server, ThreadPoolExecutor(1) as pool:
        server.bind(('127.0.0.1', 0))
        server.listen()
        server.settimeout(5)
        pair = dict(version=1, port=server.getsockname()[1], token=token)
        path.touch(mode=0o600)
        for invalid in [dict(pair, host='127.0.0.1'), dict(pair, version=True), dict(pair, port=1023),
                        dict(pair, port=65536), dict(pair, token='A' * 32), dict(pair, port=1024.0),
                        '{"port":1024,' + json.dumps(pair)[1:], json.dumps(pair) + ' ' * 16384]:
            path.write_text(invalid if isinstance(invalid, str) else json.dumps(invalid))
            data(session(status, flags=flags)[0], 'invalid_pairing')
        path.write_text(json.dumps(pair))
        if os.name == 'posix':
            path.chmod(0o644)
            data(session(status, flags=flags)[0], 'invalid_pairing')
            path.chmod(0o600)
            link = folder.parent / 'Link.json'
            link.symlink_to(path)
            data(session(status, flags=['--live-session', link])[0], 'invalid_pairing')

        def peer(exchanges):
            for action, result in exchanges:
                connection, address = server.accept()
                with connection:
                    assert address[0] == '127.0.0.1'
                    connection.settimeout(4)
                    with connection.makefile('rb') as stream:
                        line = stream.readline(16385)
                    assert line.endswith(b'\n') and len(line) <= 16384
                    assert json.loads(line) == dict(action, version=1, token=token)
                    if result == 'slow':
                        # Each fragment arrives before a fresh timeout would expire.
                        connection.sendall(b' ')
                        time.sleep(1.2)
                        connection.sendall(b' ')
                        time.sleep(1.2)
                        try:
                            assert connection.recv(1) == b''
                        except ConnectionResetError:
                            pass
                    else:
                        if result == 'replace':
                            path.write_text(json.dumps(dict(pair, token=uuid.uuid4().hex)))
                            result = success('status')
                        raw = result if isinstance(result, bytes) else json.dumps(result).encode() + b'\n'
                        connection.sendall(raw)

        def run(exchanges, *messages, transport=True, write=False):
            done = pool.submit(peer, exchanges)
            replies = session(*messages, flags=control if transport else flags, write=write)
            done.result()
            assert token not in str(replies) and path.name not in str(replies)
            return replies

        read = dict(action='status')
        listing, observed, disabled = run([(read, success('status'))], request('tools/list'), status,
                                          play, transport=False, write=True)
        names = {item['name'] for item in listing['result']['tools']}
        assert 'rizz_live_status' in names and 'rizz_transport' not in names
        assert data(observed)['status'] == snapshot and data(observed)['accepted'] is False
        assert disabled['error']['code'] == -32602
        bad = [tool('transport', action='record'), tool('transport', action='status'),
               tool('transport', action='play', ticks=0), tool('transport', action='seek')]
        bad += [tool('transport', action='seek', ticks=v) for v in (True, 0.5, -1, 1_000_000_001)]
        actions = [dict(action=a) for a in ('play', 'pause', 'stop')]
        actions += [dict(action='seek', ticks=v) for v in (0, 1_000_000_000)]
        accepted = [(a, success(a['action'])) for a in actions]
        listing, inject, extra, *rest = run(accepted, request('tools/list'), tool('live_status', port=1234),
                                            tool('transport', action='play', token='other'), *bad,
                                            *(tool('transport', **a) for a in actions))
        catalog = {item['name']: item for item in listing['result']['tools']}
        assert 'rizz_apply' not in catalog and catalog['rizz_live_status']['annotations']['readOnlyHint']
        assert not catalog['rizz_transport']['annotations']['readOnlyHint']
        assert catalog['rizz_transport']['inputSchema']['required'] == ['action']
        assert inject['error']['code'] == extra['error']['code'] == -32602
        for i, reply in enumerate(rest[:len(bad)]):
            data(reply, 'invalid_action' if i < 2 else 'invalid_ticks')
        for reply in rest[len(bad):]:
            assert data(reply)['accepted'] and data(reply)['status'] == snapshot

        veto = dict(version=1, ok=False, error=dict(code='transport_denied', message=token))
        data(run([(dict(action='play'), veto)], play)[0], 'transport_denied')

        rejected = dict(version=1, ok=False, error=dict(code='busy', message=token + str(path)))
        malformed = [success('play'), dict(success('status'), accepted=True),
                     dict(success('status'), status=dict(snapshot, playing=token)),
                     b'{"version":1,"version":1}\n', b'\xff\n', b' ' * 16384 + b'\n',
                     json.dumps(success('status')).encode()]
        cases = [rejected, *malformed, 'slow', 'replace']
        busy, *rest = run([(read, value) for value in cases], *([status] * (len(cases) + 1)))
        data(busy, 'busy')
        for reply in rest[:-3]:
            data(reply, 'invalid_reply')
        data(rest[-3], 'timeout')
        data(rest[-2])
        data(rest[-1], 'invalid_pairing')
    print('MCP: Agent Link guards, loopback status and transport, redaction and deadline passed')


def verify_wavs(session, folder, song, recipe):
    root, sliced = 'Bar 1.WAV', 'Takes/Écho.wav'
    create = tool('beat', rack='pulse', output=root)
    denied, empty = session(create, tool('wavs'))
    assert denied['error']['code'] == -32602 and data(empty)['wavs'] == []
    missing, extra, created, duplicate = session(
        tool('beat', rack='pulse'), tool('beat', rack='pulse', output=root, cli='other'),
        create, create, write=True)
    assert missing['error']['code'] == extra['error']['code'] == -32602
    first = data(created)
    data(duplicate, 'output_exists')
    assert first['output'] == root and first['bpm'] == 120 and first['frames'] == 96000
    original = (folder / root).read_bytes()
    rack = first['rack']
    for pad in rack['pads']:
        pad['steps'] = [0] * 16
    rack['pads'][0].update(sound='slice:1', steps=[120] + [0] * 15)
    (folder / 'Takes/Deep').mkdir(parents=True)
    shutil.copyfile(folder / root, folder / 'Takes/Deep/Hidden.wav')
    (folder / 'Invalid.wav').write_bytes(b'not audio')
    (folder / 'Directory.wav').mkdir()
    inaccessible = ['Takes/Deep/Hidden.wav', 'Directory.wav']
    if os.name != 'nt':
        outside = Path(shutil.copyfile(folder / root, folder.parent / 'outside.wav'))
        (folder / 'Link.wav').symlink_to(outside)
        (folder / 'Hard.wav').hardlink_to(outside)
        (folder / 'Takes/Dead.wav').symlink_to(folder.parent / 'absent.wav')
        (folder / 'Linked').symlink_to(folder.parent)
        inaccessible += ['Link.wav', 'Hard.wav', 'Takes/Dead.wav', 'Linked/outside.wav']
        data(session(tool('beat', rack='house', output='Takes/Dead.wav'), write=True)[0], 'output_exists')

    made, = session(tool('beat', rack=rack, sample=root, output=sliced, bpm=150), write=True)
    assert data(made)['output'] == sliced and data(made)['rack'] == rack
    listed, bar, hit, invalid = session(tool('wavs'), tool('analyze', wav=root),
                                        tool('analyze', wav=sliced), tool('analyze', wav='Invalid.wav'))
    assert data(listed)['wavs'] == sorted([root, sliced, 'Invalid.wav'])
    assert data(bar)['sample_rate'] == 48000 and data(bar)['duration_seconds'] == 2
    assert data(hit)['frames'] == 76800 and data(hit)['sample_peak'] > 0
    data(invalid, 'invalid_wav')
    assert str(folder) not in str([first, made, bar, hit, invalid])

    reference, recorded = 'Cue.wav', 'Takes/Late.wav'
    cue = random.Random(97).randbytes(8192)
    for name, audio in [(reference, cue), (recorded, bytes(960) + cue)]:
        with wave.open(str(folder / name), 'wb') as out:
            out.setparams((1, 2, 48000, 0, 'NONE', 'not compressed'))
            out.writeframes(audio)
    before = [(folder / name).read_bytes() for name in (reference, recorded)]
    missing, aligned, broken = session(tool('align', recorded=recorded),
                                       tool('align', reference=reference, recorded=recorded),
                                       tool('align', reference=reference, recorded='Invalid.wav'))
    assert missing['error']['code'] == -32602
    timing = data(aligned)
    assert timing['sample_rate'] == 48000 and timing['lag_frames'] == 480
    assert timing['lag_ms'] == 10 and timing['correction_ms'] == -10 and timing['confidence'] > 0.99
    data(broken, 'invalid_wav')
    assert str(folder) not in str([aligned, broken])
    assert before == [(folder / name).read_bytes() for name in (reference, recorded)]

    unsafe = ['../outside.wav', str(folder.parent / 'outside.wav'), r'Takes\hit.wav', 'Takes//hit.wav',
              'Takes/Deep/hit.wav', 'Missing/hit.wav', 'NUL.wav', 'a:track.wav', 'other.rizz', None]
    if os.name != 'nt':
        unsafe.append('Linked/escape.wav')
    for reply in session(*(tool('align', reference=a, recorded=b) for name in unsafe + inaccessible
                           for a, b in [(name, recorded), (reference, name)])):
        data(reply, 'invalid_wav')
    for reply in session(*(tool('beat', rack='breaks', output=n) for n in unsafe), write=True):
        data(reply, 'invalid_output')
    dest = 'Bad.wav'
    blocked = []
    for n in unsafe + inaccessible:
        action = {'op': 'audio', 'file': n, 'name': 'Drums'}
        blocked.extend([tool('analyze', wav=n), tool('beat', rack=rack, sample=n, output=dest),
                        tool('plan', song=song, recipe=dict(recipe, actions=[action]))])
    replies = iter(session(*blocked, write=True))
    for read, sample, plan in zip(replies, replies, replies, strict=True):
        data(read, 'invalid_wav')
        data(sample, 'invalid_sample')
        assert data(plan, 'invalid_action')['error']['index'] == 0
    for args, error in [({'rack': str(folder.parent / 'rack.json')}, 'invalid_rack'),
                        ({'rack': rack}, 'invalid_sample'), ({'rack': 'pulse', 'sample': root}, 'invalid_sample'),
                        ({'rack': rack, 'sample': 'Invalid.wav'}, 'io'),
                        ({'rack': 'pulse', 'bpm': True}, 'invalid_option'),
                        ({'rack': dict(rack, swing=61), 'sample': root}, 'usage')]:
        data(session(tool('beat', output=dest, **args), write=True)[0], error)
    assert not (folder / dest).exists() and not (folder.parent / 'escape.wav').exists()
    assert (folder / root).read_bytes() == original


def verify_review(session, cli, folder, readonly):
    flags = ['--allow-review']
    home = folder / 'Study'
    created = subprocess.run([cli, 'new-song', '--style', 'minimal', '--bars', '2', '--seed', '7',
                              '--out', home], capture_output=True, timeout=30, check=True)
    revision = json.loads(created.stdout)['revision']
    path = 'Study/Song.rizz'
    inspect = data(session(tool('inspect', song=path))[0])
    track = inspect['tracks'][0]['name']
    master = tool('listen', song=path, range='1:1')
    tap = tool('listen', song=path, track=track, range='2:2')
    critique = tool('critique', song=path, style='minimal', range='1:2')
    original = {p: p.read_bytes() for p in home.iterdir()}
    for write in (False, True):
        for reply in session(master, critique, write=write):
            assert reply['error']['code'] == -32602
    listing, mix = session(request('tools/list'), master, flags=flags)
    stem = session(tap, flags=flags, write=True)[0]
    catalog = {entry['name']: entry for entry in listing['result']['tools']}
    assert set(catalog) == readonly | {'rizz_listen', 'rizz_critique'}
    assert all(t['annotations']['readOnlyHint'] for t in catalog.values())
    advice = session(critique, flags=flags, write=True)[0]
    for reply in (mix, stem, advice):
        assert data(reply)['revision'] == revision
        assert str(folder) not in str(data(reply)) and len(json.dumps(reply)) < 1 << 20
    report = data(mix)['report']
    assert report['tap'] == 'master' and 'frames' not in report and len(report['per_beat']) == 4
    second = data(stem)['report']
    assert second['tap'] == 'track_post_fader' and second['track'] == track
    assert second['start_sample'] == report['end_sample'] and second['per_bar'][0]['bar'] == 2
    assert data(advice)['report']['style'] == 'Glass Orchard' and data(advice)['report']['findings']
    # Obtain an actual critique suggestion on a separate, deliberately fast
    # copy. It must plan there but never apply to a different revision.
    changed = tool('apply', song=path, output='Faster.rizz', recipe=dict(
        version=1, revision=revision, actions=[{'op': 'tempo', 'bpm': 132}]))
    fast = data(session(changed, write=True)[0])
    assert fast['revision'] != revision
    faster = fast['output']
    response = data(session(tool('critique', song=faster, style='minimal', range='1:1'), flags=flags)[0])
    assert response['revision'] == fast['revision']
    correction = next(f['fix'] for f in response['report']['findings'] if f['id'] == 'tempo_bpm')
    assert correction['actions'] == [{'op': 'tempo', 'bpm': 114}]
    repair = dict(correction, revision=response['revision'])
    dry, stale, refused = session(tool('plan', song=faster, recipe=repair),
                                  tool('plan', song=path, recipe=repair),
                                  tool('apply', song=path, recipe=repair, output='Stale.rizz'), write=True)
    assert data(dry)['dry_run'] and data(dry)['source_revision'] == fast['revision']
    for reply in (stale, refused):
        data(reply, 'stale_revision')
    assert not (home / 'Stale.rizz').exists()
    original[home / 'Faster.rizz'] = (home / 'Faster.rizz').read_bytes()
    for args, code in [({'song': '../Song.rizz'}, 'invalid_song'),
                       ({'song': path, 'range': '3:1'}, 'invalid_range'),
                       ({'song': path, 'range': True}, 'invalid_range'),
                       ({'song': path, 'track': '--style'}, 'invalid_track'),
                       ({'song': path, 'track': 'unknown'}, 'review_refused')]:
        data(session(tool('listen', **args), flags=flags)[0], code)
    data(session(tool('critique', song=path, style='../minimal'), flags=flags)[0], 'invalid_style')
    assert {p: p.read_bytes() for p in home.iterdir()} == original
    # Even inactive or synth-source WAVs must be confined and current.
    source = home / inspect['media'][0]['path_relative']
    source.write_bytes(original[source][:-1] + bytes([original[source][-1] ^ 1]))
    data(session(master, flags=flags)[0], 'review_refused')
    source.write_bytes(original[source])
    if os.name != 'nt':
        external = home.parent.parent / 'private.wav'
        source.rename(external)
        for link in (source.symlink_to, source.hardlink_to):
            link(external)
            data(session(master, flags=flags)[0], 'review_refused')
            source.unlink()
        external.rename(source)
    assert {p: p.read_bytes() for p in home.iterdir()} == original
    print('MCP review: permission, confined WAVs, revision, master, track and critique passed')


def verify(cli, folder):
    command = [sys.executable, ROOT / 'scripts/rizz-mcp.py', '--cli', cli, '--folder', folder]
    relative = subprocess.run([*command[:-1], '.'], input=b'', capture_output=True, timeout=5)
    assert relative.returncode == 2 and not relative.stdout
    orphan = subprocess.run([*command, '--allow-transport'], input=b'', capture_output=True, timeout=5)
    assert orphan.returncode == 2 and not orphan.stdout
    song, output = 'Écho mix.rizz.json', 'New take.rizz'
    source = Path(shutil.copyfile(DEMO, folder / song))
    original = source.read_bytes()
    (folder / 'Directory.rizz').mkdir()
    if os.name != 'nt':
        (folder / 'NUL.rizz').touch()
        (folder / 'Link.rizz').symlink_to(source)
        (folder / 'Dangling.rizz').symlink_to(folder.parent / 'outside.rizz')
        (folder / 'Hard.rizz').hardlink_to(Path(shutil.copyfile(DEMO, folder.parent / 'other.rizz')))

    def session(*messages, write=False, flags=()):
        init = request('initialize', protocolVersion='2025-06-18', capabilities={},
                       clientInfo={'name': 'check', 'version': '1'})
        lines = [json.dumps(dict(init, id='start')), json.dumps(request('notifications/initialized'))]
        # A tools/call without an id must never cause a side effect, even with write access.
        if write:
            lines.append(json.dumps(apply('Unrequested.rizz')))
        for i, msg in enumerate(messages):
            lines.append(msg if isinstance(msg, str) else json.dumps(dict(msg, id=i)))
        run = subprocess.run([*command, *flags] + (['--allow-write'] if write else []), capture_output=True,
                             input=('\n'.join(lines) + '\n').encode(), timeout=45, check=True)
        assert not run.stderr
        hello, *replies = map(json.loads, run.stdout.splitlines())
        assert hello['id'] == 'start' and hello['result']['protocolVersion'] == '2025-06-18'
        assert 'tools' in hello['result']['capabilities'] and len(replies) == len(messages)
        assert not (folder / 'Unrequested.rizz').exists()
        for i, reply in enumerate(replies):
            assert reply['jsonrpc'] == '2.0'
            assert reply['id'] == (None if isinstance(messages[i], str) else i)
        return replies

    bad, large, duplicate, ping, unknown, extra = session(
        '{', 'x' * (2 << 20), '{"id":1,"id":2}', request('ping'), tool('render'),
        tool('actions', cli='other'))
    assert [r['error']['code'] for r in (bad, large, duplicate)] == [-32700, -32600, -32700]
    assert ping['result'] == {} and unknown['error']['code'] == extra['error']['code'] == -32602

    listing, songs, catalog, inspect = session(request('tools/list'), tool('songs'),
                                               tool('actions'), tool('inspect', song=song))
    readonly = {'rizz_actions', 'rizz_style', 'rizz_songs', 'rizz_inspect', 'rizz_plan', 'rizz_analyze', 'rizz_align', 'rizz_wavs'}
    assert {t['name'] for t in listing['result']['tools']} == readonly
    assert data(songs)['songs'] == [song]
    assert any(a['op'] == 'mix' for a in data(catalog)['actions'])
    before = set(folder.iterdir())
    styles, unexpected = session(tool('style'), tool('style', path='..'))
    expected = subprocess.run([cli, 'style', 'list'], capture_output=True, check=True, timeout=15)
    assert data(styles) == json.loads(expected.stdout)
    assert unexpected['error']['code'] == -32602 and set(folder.iterdir()) == before
    revision = data(inspect)['revision']
    actions = [{'op': 'mix', 'track': 'Lead', 'pan': -0.375}]
    recipe = dict(version=1, revision=revision, actions=actions)

    def apply(dest=output, edits=recipe):
        return tool('apply', song=song, recipe=edits, output=dest)

    verify_live(session, folder)
    before = set(folder.iterdir())
    plan, denied = session(tool('plan', song=song, recipe=recipe), apply())
    assert data(plan)['dry_run'] and data(plan)['changed']
    assert denied['error']['code'] == -32602 and set(folder.iterdir()) == before
    unsafe = ['../escape.rizz', str(folder.parent / 'escape.rizz'), r'..\escape.rizz',
              'C:bad.rizz', 'a.rizz:stream.rizz', 'CON.rizz', 'LPT².rizz.json', 'bad.json']
    for reply in session(*(apply(name) for name in unsafe), write=True):
        data(reply, 'invalid_output')
    if os.name != 'nt':
        link, hard, dangling = session(tool('inspect', song='Link.rizz'),
                                       tool('inspect', song='Hard.rizz'), apply('Dangling.rizz'), write=True)
        data(link, 'invalid_song')
        data(hard, 'invalid_song')
        data(dangling, 'output_exists')
    missing, stale, invalid = session(apply(edits=dict(version=1, actions=actions)),
                                     apply(edits=dict(recipe, revision='0' * 64)),
                                     apply(edits=dict(recipe, actions=actions + [{'op': 'bad'}])), write=True)
    data(missing, 'invalid_recipe')
    data(stale, 'stale_revision')
    assert data(invalid, 'invalid_action')['error']['index'] == 1
    assert set(folder.iterdir()) == before and not (folder.parent / 'escape.rizz').exists()

    listing, saved, reopened = session(request('tools/list'), apply(), tool('inspect', song=output), write=True)
    catalog = {t['name']: t for t in listing['result']['tools']}
    assert catalog.keys() == readonly | {'rizz_apply', 'rizz_new_song', 'rizz_beat'}
    assert {k for k, v in catalog.items() if v['annotations']['readOnlyHint']} == readonly
    assert set(catalog['rizz_beat']['inputSchema']['required']) == {'rack', 'output'}
    after = data(reopened)
    assert revision != after['revision'] == data(saved)['revision']
    assert next(t for t in after['tracks'] if t['name'] == 'Lead')['pan'] == -0.375
    copy = (folder / output).read_bytes()
    for reply in session(apply(), apply(song), write=True):
        data(reply, 'output_exists')
    assert source.read_bytes() == original and (folder / output).read_bytes() == copy
    verify_wavs(session, folder, song, recipe)
    settings = dict(folder='New idea', bars=1, bpm=144, root=57, scale='minor', swing=25)
    create = tool('new_song', **settings)
    assert session(create)[0]['error']['code'] == -32602
    assert not (folder / 'New idea').exists()
    bad_names = ['../escape', 'A/B', r'A\B', 'NUL', '.hidden', 'trailing.', 'bad ', 'C:drive', '']
    for reply in session(*(tool('new_song', **dict(settings, folder=n)) for n in bad_names), write=True):
        data(reply, 'invalid_folder')
    for field, value in [('root', 85), ('bars', True), ('scale', '--help'), ('swing', 61), ('bpm', 19)]:
        bad = tool('new_song', **{**settings, field: value})
        data(session(bad, write=True)[0], 'invalid_option')
    created, duplicate = session(create, create, write=True)
    data(duplicate, 'output_exists')
    idea = data(created)
    path = idea['song']
    assert path == idea['project'] == 'New idea/Song.rizz'
    assert idea['bars'] == 1 and idea['bpm'] == 144
    home = folder / 'New idea'
    (home / 'Deep').mkdir()
    shutil.copyfile(folder / path, home / 'Deep/Song.rizz')
    blocked = ['New idea/Deep/Song.rizz', 'New idea//Song.rizz', 'New idea/../' + song]
    if os.name != 'nt':
        (folder / 'Alias').symlink_to(home)
        (home / 'Link.rizz').symlink_to(source)
        blocked += ['Alias/Song.rizz', 'New idea/Link.rizz']
    for reply in session(*(tool('inspect', song=n) for n in blocked)):
        data(reply, 'invalid_song')
    listed, inspected = session(tool('songs'), tool('inspect', song=path))
    assert data(listed)['songs'] == sorted([song, output, path])
    assert data(inspected)['revision'] == idea['revision']
    edits = dict(song=path, recipe=dict(recipe, revision=idea['revision']))
    preview, cross, take = session(tool('plan', **edits),
                                   tool('apply', **edits, output='Directory.rizz/Copy.rizz'),
                                   tool('apply', **edits, output='Copy.rizz'), write=True)
    assert data(preview)['dry_run']
    data(cross, 'invalid_output')
    assert data(take)['output'] == 'New idea/Copy.rizz'
    original, edited = session(tool('inspect', song=path), tool('inspect', song=data(take)['output']))
    assert data(original)['revision'] == idea['revision'] != data(edited)['revision']
    assert next(t for t in data(edited)['tracks'] if t['name'] == 'Lead')['pan'] == -0.375
    groove = 'New idea/Kit.wav'
    data(session(tool('beat', rack='pulse', output=groove,
                      bpm=data(edited)['tempo_bpm']), write=True)[0])
    attachment = dict(version=1, revision=data(edited)['revision'], actions=[
        dict(op='audio', file='Kit.wav', name='Drums', repeat=4)])
    project = data(take)['output']
    preview, result = session(tool('plan', song=project, recipe=attachment),
                              tool('apply', song=project, recipe=attachment,
                                   output='Full.rizz'), write=True)
    assert data(preview)['dry_run'] and data(result)['output'] == 'New idea/Full.rizz'
    full = data(session(tool('inspect', song='New idea/Full.rizz'))[0])
    hits = next(t for t in full['tracks'] if t['name'] == 'Drums')['clips']
    assert [c['start_ticks'] for c in hits] == [0, 3840, 7680, 11520]
    verify_review(session, cli, folder, readonly)
    print('MCP: discovery, guards, beats, analysis, alignment, new song and plan/apply/reopen passed')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    binary = 'rizzdaw-cli.exe' if os.name == 'nt' else 'rizzdaw-cli'
    parser.add_argument('--cli', type=Path, default=ROOT / 'target/debug' / binary)
    with tempfile.TemporaryDirectory() as tmp:
        workshop = Path(tmp) / 'Song folder'
        workshop.mkdir()
        verify(parser.parse_args().cli.resolve(strict=True), workshop)
