"""Deterministic host-side stimuli. No DSP or graph implementation."""
import hashlib
import json
from pathlib import Path
import subprocess

STUDIO = '0baab77ecffe394c8d6ac7697ab7958d112ef2d9'
FORGE = '3dcc0c70aff133f6c48bfb591c3ea5a9e7e7cd02'
TAIL = '51573d65850fd022a11ae9460ea0e269e612a121'
ROOT = Path(__file__).resolve().parents[2]
PROJECTS = {'afterglow': 'examples/afterglow/Afterglow-Mix.rizz.json',
            'night-market': 'examples/night-market/Night Market.rizz.json'}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def canonical(obj):
    return json.dumps(obj, sort_keys=True, separators=(',', ':'), allow_nan=False).encode()


def original(path, revision=STUDIO):
    return subprocess.check_output(['git', 'show', f'{revision}:{path}'], cwd=ROOT)


def item(name, frames, *, rate=48000, blocks=(127, 512, 31, 1), outputs=('master',), **kwargs):
    return dict(id=name, frames=frames, rate=rate, blocks=list(blocks), outputs=list(outputs), **kwargs)


def projects():
    for name, path in PROJECTS.items():
        data = original(path)
        p = json.loads(data)['project']
        assert p['tempo_bpm'] == 120 and len(p['media']) == (4 if name == 'afterglow' else 38)
        yield item(name, 768000, blocks=(512,), project=path, project_sha256=sha(data), bars=8)


def live():
    # All sample offsets absolute from start, ties stable in list order.
    yield item('forge-expression', 48000, preset='Wobble 1/8T', events=[
        [1, 'on', 0, 60, 101, .75], [127, 'on', 1, 60, 102, .5],
        [128, 'cc64', 0, 127], [511, 'pitch14', 0, 10240], [512, 'pressure', 0, 96],
        [2048, 'off', 0, 60, 101], [2048, 'on', 0, 62, 101, .625],
        [8191, 'off', 1, 60, 102], [8192, 'cc64', 0, 0], [12000, 'off', 0, 62, 101],
        [16384, 'all_notes_off'], [32768, 'panic']])
    yield item('tempo-history', 48000, preset='Wobble 1/8T', latency=257,
               events=[[0, 'tempo', 120], [1, 'on', 0, 62, 7, .875], [23999, 'tempo', 90],
                       [24000, 'fader_db', -12], [24001, 'fader_db', -6], [36000, 'off', 0, 62, 7]])
    yield item('swap-active', 32768, blocks=(256,), preset='Wobble 1/8T',
               events=[[0, 'on', 0, 60, 1, 1.0], [4096, 'swap', 'same-identity'],
                       [8192, 'swap', 'add-unity-bus'], [12288, 'reject-stale-generation'],
                       [16384, 'off', 0, 60, 1]])
    # Input impulses are stereo pairs. Return and dry paths meet before the master.
    yield item('nested-key', 16384, inputs={'dry': [[31, .5, -.25], [511, -.25, .5]],
                                         'key': [[31, .75, .75], [511, .5, .5]]},
               routes=[['dry', 'inner'], ['inner', 'outer'], ['inner', 'return', 'post', -6],
                       ['return', 'outer'], ['key', 'outer.compressor', 'sidechain'], ['outer', 'master']],
               latency_frames={'inner': 17, 'return': 240, 'key': 31},
               effects={'outer': ['compressor'], 'master': ['limiter']},
               outputs=('master', 'stem-dry', 'stem-return', 'stem-outer'))
    yield item('pdc-continuity', 8192, blocks=(128,), inputs={'fast': [[1023, .25, -.25]],
                                                           'slow': [[1023, -.25, .25]]},
               routes=[['fast', 'master'], ['slow', 'master']], latency_frames={'slow': 257},
               events=[[1024, 'swap', 'same-identity']], expected_silence=True)
    yield item('monitor-exclusion', 4096, inputs={'monitor': [[0, .25, .25], [255, -.25, .25]]},
               latency_frames={'playback': 257}, outputs=('live', 'master'), silent_outputs=['master'])


def plan(group):
    if group == 'live':
        cases = list(live())
    elif group == 'studio':
        cases = list(projects())
    elif group == 'production':
        cases = [item('private-production', 9600000, blocks=(512,),
                      outputs=['master'] + [f'stem-{i:02}' for i in range(1, 8)])]
    else:
        raise ValueError('unknown suite')
    return dict(schema='rizz-render-lab/v1', group=group, baseline=STUDIO, channels='LR f32le', cases=cases)
