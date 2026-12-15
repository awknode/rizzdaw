"""Offline checks for the three G3 studies. Run with python3 -B, no CLI."""
import json
import math
from pathlib import Path
import sys

import jsonschema

STYLES = Path(__file__).resolve().parents[1]
ROOT = STYLES.parents[1]
SCHEMA = json.loads((ROOT / 'docs/schema/style.schema.json').read_bytes())
PRESETS = (ROOT / 'crates/rizz-dsp/src/forge/presets/library.rs').read_text(encoding='utf8')


def unique(pairs):
    obj = dict(pairs)
    assert len(obj) == len(pairs), 'duplicate JSON key'
    return obj


def check(name, low, high):
    raw = (STYLES / name / 'style.json').read_bytes()
    assert len(raw) <= 256 * 1024
    pack = json.loads(raw, object_pairs_hook=unique)
    jsonschema.validate(pack, SCHEMA)
    bpm = pack['meta']['bpm']
    assert low == bpm['min'] <= bpm['default'] <= bpm['max'] == high
    sections = pack['sections']
    rows = {t['role']: t for t in pack['tracks']}
    assert len(rows) == len(pack['tracks'])
    assert set(rows) == {r for part in sections for r in part['active']}
    assert len({s['name'].casefold() for s in sections}) == len(sections)
    assert all(s['bars'] == 4 for s in sections)
    mix = pack['mix']
    assert not mix['buses'] and not mix['sends']
    for duck in mix['ducks']:
        assert duck['duck_from'] == 'kick' and duck['track'] in rows
        assert all('kick' in s['active'] for s in sections if duck['track'] in s['active'])
    for hint in pack['agent']:
        assert all(a['track'] in rows for a in hint['actions'])

    # G0: one clip per active role here; a compose edit precedes each MIDI clip.
    actions = len(mix['ducks']) + len(mix['master'])
    for role, row in rows.items():
        src = row['source']
        assert isinstance(row['chain'], list) and 'bus' not in row['mix']
        actions += 1 + len(row['chain']) + len(row.get('modulators', []))
        actions += int('forge' in src) + int('rack' in src)
        actions += sum(1 + int('compose' in src) for s in sections if role in s['active'])
        if 'forge' in src:
            assert json.dumps(src['forge']['preset']) in PRESETS
        if 'rack' in src:
            rack = src['rack']
            assert rack['length'] == 64
            for pad in rack['pads']:
                assert abs(pad.get('pitch', 0)) <= 12 and abs(pad.get('pan', 0)) <= 100
                assert 0 <= pad.get('cycle', 0) <= 64
                if 'extra' in pad:
                    assert len(pad['extra']) == 3
                    for page in pad['extra']:
                        assert len(page) == 16 and all(type(v) is int and 0 <= v <= 127 for v in page)
    assert actions <= 128

    # G6: one four-bar section at each authored position, at the slowest
    # listed tempo. Charge even borrowed backing as fresh stereo, plus a
    # full 30 s tail and one tick of rounding per origin-aligned Forge print.
    bar = 48000 * 240 / low
    assert 4 * bar <= 2_000_000
    budgets = []
    for i, part in enumerate(sections):
        active = [rows[r] for r in part['active']]
        prints = sum('forge' in t['source'] for t in active)
        cost = prints + sum(2 + len(t['chain']) + len(t.get('modulators', [])) for t in active)
        assert cost <= 128
        dry = math.ceil(4 * bar) * 8 + 4096
        wet = math.ceil((i + 1) * 4 * bar + 30 * 48000 + bar / 3840 + 1) * 8 + 4096
        budgets.append(len(active) * dry + prints * wet)
    assert max(budgets) <= 64 * 1024**2
    print(name, actions, 'recipe actions;', max(budgets), 'bytes max estimated section')
    return pack, rows


def hits(row, pad=0):
    p = row['source']['rack']['pads'][pad]
    grid = p['steps'] + sum(p.get('extra', []), [])
    return [i for i in range(64) if grid[i % p.get('cycle', 64)]]


def chops(row, swing):
    motion, = row['modulators']
    src = motion['source']
    assert (src['type'], src['sync'], src['swing']) == ('steps', '1/16', swing)
    target, = motion['targets']
    base = row['source']['forge']['set']['osc1.level']
    assert target['param'] == 'forge:osc1.level' and target['depth'] >= base
    assert all(-1 <= x <= 1 for x in src['steps'])
    assert -1 in src['steps'] and 1 in src['steps']
    return src['steps']


def main():
    _, house = check('house', 122, 126)
    assert hits(house['kick']) == list(range(0, 64, 4))
    assert hits(house['hats']) == list(range(2, 64, 4))
    pump, = house['chords']['chain']
    assert pump['enabled'] and pump['type'] == 'builtin.pump'
    assert pump['params']['curve'] == 0 and pump['params']['depth'] > 0
    assert len(chops(house['chords'], 0)) == 16

    pack, techno = check('techno', 128, 134)
    assert techno['fx']['source'] == techno['kick']['source']
    chain = techno['fx']['chain']
    assert [d['type'] for d in chain if d['enabled']][:2] == ['builtin.reverb', 'builtin.squash']
    assert chain[0]['params']['mix'] == 100
    assert any(d['track'] == 'fx' and d['duck_db'] > 0 for d in pack['mix']['ducks'])
    lead = techno['lead']['source']['compose']
    assert lead['style'] == 'hook'
    assert lead['progression'] == techno['bass']['source']['compose']['progression']
    assert [s['hook'] for s in pack['sections'] if 'lead' in s['active']] == [
        {'seed': 7}, {'seed': 19, 'section': 'intro'}, {'seed': 31}]

    pack, ukg = check('ukg', 130, 134)
    assert pack['meta']['feel'] == 'swing:58'
    assert all(ukg[r]['source']['rack']['swing'] == 16 for r in ('kick', 'hats'))
    assert hits(ukg['kick']) == [0, 10, 16, 23, 32, 41, 48, 54]
    assert hits(ukg['kick'], 1) == list(range(4, 64, 8))
    assert len(chops(ukg['chords'], 0.16)) == 32
    assert ukg['sub']['source']['forge']['set']['mode'] == 'mono'


def saved_hook(path):
    """Optional seed-7 D minor full-song JSON from either generator."""
    tracks = json.loads(path.read_bytes(), object_pairs_hook=unique)['project']['tracks']
    lead, = [t for t in tracks if t['name'] == 'lead']
    clips = sorted(lead['clips'], key=lambda c: c['start_ticks'])
    assert [c['start_ticks'] for c in clips] == [15360, 30720, 46080]
    for clip, attacks, velocity, roots in zip(clips, [6, 3, 6], [106, 110, 103],
                                            [[62, 62, 64, 62], [74, 76, 74, 74], [64, 62, 62, 62]]):
        notes = clip['org.rizzdaw.pattern']['midi']['notes']
        assert len(notes) == 4 * attacks and notes[0]['velocity'] == velocity
        assert [n['key'] for n in notes[::attacks]] == roots
        assert [n['start'] for n in notes] == [
            bar * 3840 + tick for bar in range(4) for tick in (0, 480, 960, 1920, 2400, 2880)[:attacks]]
    print(path, 'saved hook OK')


if __name__ == '__main__':
    main()
    for filename in sys.argv[1:]:
        saved_hook(Path(filename))
