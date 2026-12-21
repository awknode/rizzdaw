"""Opt-in file-format regression: ABS_CLI ABS_NEW_DIRECTORY. Keeps its fixtures."""
from pathlib import Path
import sys
from unittest.mock import patch
import wave

from workspace import Workspace, blank, demand, encode, validate


class FileCheck(Workspace):
    def invoke(self, argv, body=None):
        demand(argv[0] in ('inspect', 'plan', 'apply'), 'unexpected_cli_call')
        return super().invoke(argv, body)


def check(cli, root):
    demand(cli.is_absolute() and cli.is_file() and root.is_absolute(), 'expected_absolute_paths')
    root.mkdir(mode=0o700)
    ws = FileCheck('j3', cli, root, None)
    before = ws.run('inspect', {})
    demand(before['tracks'] == [] and before['revision'] == ws.initial and not ws.assets, 'not_blank')
    original = (root / ws.current).read_bytes()
    demand(original == encode(blank()).encode(), 'blank_bytes')
    print('blank', ws.initial)
    for op in [dict(op='compose', track='Bass', spec=dict(style='bass', root=41, scale='minor')),
               dict(op='style', style='dubstep', section='Drop', at_bar=1, bars=32, seed=7)]:
        probe = dict(version=1, revision=ws.initial, actions=[op])
        validate('j3', 'plan', probe, ws.assets)
        result = ws.run('plan', probe)
        print('blank plan', op['op'], result.get('code', 'ok'), result.get('message', ''))

    # Test the binary suffix on a separate throwaway branch. Never hand a
    # decoded/re-encoded clone to the judge under the binary receipt's hash.
    tempo = dict(version=1, revision=ws.initial, actions=[dict(op='tempo', bpm=140)])
    binary = ws.invoke(['apply', ws.current, '-', 'binary.rizz'], tempo)
    demand((root / 'binary.rizz').read_bytes().startswith(b'RIZZPROJ'), 'expected_container')
    demand(ws.invoke(['inspect', 'binary.rizz'])['revision'] == binary['revision'], 'binary_revision')
    print('binary', binary['revision'])

    def publish(recipe):
        validate(ws.task, 'apply', recipe, ws.assets)
        plan = ws.run('plan', recipe)
        demand(plan.get('ok') is True and plan['dry_run'] and plan['source_revision'] == ws.revision,
               'plan_failed:' + plan.get('message', ''))
        receipt = ws.run('apply', recipe)
        demand(receipt.get('ok') is True and receipt['changed'] is True, 'apply_failed')
        current = root / ws.current
        demand(current.suffix == '.rizz' and current.read_bytes() == Path(str(current) + '.json').read_bytes(),
               'copy_differs')
        state = ws.run('inspect', {})
        demand(state['revision'] == ws.revision == receipt['revision'] and not state['warnings'], 'reopen')
        ws.project_motion(state)
        print('saved', ws.current, state['revision'], len(state['tracks']), 'tracks')
        return state

    demand(publish(tempo)['tempo_bpm'] == 140, 'tempo')
    saved = ws.current
    stale = ws.run('apply', tempo)
    demand(stale.get('code') == 'stale_revision' and ws.current == saved, 'stale_selected')
    demand((root / 'Song.rizz').read_bytes() == original, 'source_changed')

    # Independent format fixture, not agent evidence. The J3 agent gets no
    # assets. Two silent 44.1 kHz bars repeated on the grid need no rendering.
    with wave.open(str(root / 'Bar.wav'), 'wb') as f:
        f.setparams((1, 2, 44100, 0, 'NONE', 'not compressed'))
        f.writeframes(bytes(151200 * 2))
    ws.assets.add('Bar.wav')
    audio = dict(op='audio', name='Bass', file='Bar.wav', repeat=16)
    publish(dict(version=1, revision=ws.revision, actions=[audio]))
    steps = [dict(length='1/4', rate=r) for r in ('1/8', '1/8T')]
    insert = dict(op='insert', track='Bass', type='builtin.auto_filter')
    move = dict(op='modulate', track='Bass',
                source=dict(type='lfo', sync='1/4', pattern=dict(mode='reset', steps=steps)),
                targets=[dict(device='builtin.auto_filter', param='cutoff_hz', depth=.2)])
    state = publish(dict(version=1, revision=ws.revision, actions=[insert, move]))
    bass, = state['tracks']
    demand(len(bass['clips']) == 16 and bass['clips'][-1]['end_ticks'] == 122880, 'wrong_length')
    motion, = bass['motion']
    demand(motion['source']['pattern']['steps'] == steps
           and motion['targets'][0]['device'] == bass['devices'][0]['id'], 'motion_lost')
    print('OK: stale rejected, 32 bars, saved modulation recovered')

    # Only check argv against the real selected path. No CLI measurement call.
    with patch.object(ws, 'invoke', return_value={}) as spy:
        for args, span in [({}, '1:32'), ({'bars': [1, 16]}, '1:16'), ({'bars': [17, 32]}, '17:32')]:
            validate('j3', 'listen', args, ws.assets)
            ws.run('listen', args)
            spy.assert_called_with(['listen', ws.current, '--range', span])
    print('argv only: listen 1:32, 1:16, 17:32')


if __name__ == '__main__':
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    check(*map(Path, sys.argv[1:]))
