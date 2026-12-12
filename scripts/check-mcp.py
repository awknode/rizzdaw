"""Black-box test of the stdio bridge with a recipe-capable RizzDAW CLI."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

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


def verify(cli, folder):
    command = [sys.executable, ROOT / 'scripts/rizz-mcp.py', '--cli', cli, '--folder', folder]
    relative = subprocess.run([*command[:-1], '.'], input=b'', capture_output=True, timeout=5)
    assert relative.returncode == 2 and not relative.stdout
    song, output = 'Écho mix.rizz.json', 'New take.rizz'
    source = Path(shutil.copyfile(DEMO, folder / song))
    original = source.read_bytes()
    (folder / 'Directory.rizz').mkdir()
    if os.name != 'nt':
        (folder / 'NUL.rizz').touch()
        (folder / 'Link.rizz').symlink_to(source)
        (folder / 'Dangling.rizz').symlink_to(folder.parent / 'outside.rizz')
        (folder / 'Hard.rizz').hardlink_to(Path(shutil.copyfile(DEMO, folder.parent / 'other.rizz')))

    def session(*messages, write=False):
        init = request('initialize', protocolVersion='2025-06-18', capabilities={},
                       clientInfo={'name': 'check', 'version': '1'})
        lines = [json.dumps(dict(init, id='start')), json.dumps(request('notifications/initialized'))]
        # A tools/call without an id must never cause a side effect, even with write access.
        if write:
            lines.append(json.dumps(apply('Unrequested.rizz')))
        for i, msg in enumerate(messages):
            lines.append(msg if isinstance(msg, str) else json.dumps(dict(msg, id=i)))
        run = subprocess.run(command + (['--allow-write'] if write else []), capture_output=True,
                             input=('\n'.join(lines) + '\n').encode(), timeout=45, check=True)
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
    readonly = {'rizz_actions', 'rizz_songs', 'rizz_inspect', 'rizz_plan'}
    assert {t['name'] for t in listing['result']['tools']} == readonly
    assert data(songs)['songs'] == [song]
    assert any(a['op'] == 'mix' for a in data(catalog)['actions'])
    revision = data(inspect)['revision']
    actions = [{'op': 'mix', 'track': 'Lead', 'pan': -0.375}]
    recipe = dict(version=1, revision=revision, actions=actions)

    def apply(dest=output, edits=recipe):
        return tool('apply', song=song, recipe=edits, output=dest)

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
    assert {t['name'] for t in listing['result']['tools']} == readonly | {'rizz_apply', 'rizz_new_song'}
    after = data(reopened)
    assert revision != after['revision'] == data(saved)['revision']
    assert next(t for t in after['tracks'] if t['name'] == 'Lead')['pan'] == -0.375
    copy = (folder / output).read_bytes()
    for reply in session(apply(), apply(song), write=True):
        data(reply, 'output_exists')
    assert source.read_bytes() == original and (folder / output).read_bytes() == copy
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
    print('MCP: discovery, guards, new song, root and one-level plan/apply/reopen passed')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    binary = 'rizzdaw-cli.exe' if os.name == 'nt' else 'rizzdaw-cli'
    parser.add_argument('--cli', type=Path, default=ROOT / 'target/debug' / binary)
    with tempfile.TemporaryDirectory() as tmp:
        workshop = Path(tmp) / 'Song folder'
        workshop.mkdir()
        verify(parser.parse_args().cli.resolve(strict=True), workshop)
