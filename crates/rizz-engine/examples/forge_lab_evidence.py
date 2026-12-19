"""Reduce two fresh, partition-independent factory surveys to portable reference rows."""
import csv
import json
from pathlib import Path
import sys


def portable_reports(root, out):
    """Freeze host-neutral scores plus both engine observations, even on mismatch."""
    doc = {'schema': 1, 'workers': {}, 'schedules': {}, 'comparisons': []}
    for rate in [44100, 48000, 88200, 96000]:
        data = {}
        for kind in ['score', 'live']:
            report = json.loads((root / f'{kind}-{rate}' / 'report.json').read_bytes())
            build = report['identity']['build']
            if build['backend'] != kind or doc['workers'].setdefault(kind, build) != build:
                raise ValueError('Mixed worker identities')
            schedule = report['schedules']['portable']
            if schedule['hz'] != rate or doc['schedules'].setdefault(rate, schedule) != schedule:
                raise ValueError('Different input schedules')
            rows = report['rows']
            for row in rows:
                if (row['fixture'] != 'portable' or row['frames'] != schedule['frames']
                        or row['hz'] != rate or row['timing']['allocations'] or row['invalid']
                        or row['reused']):
                    raise ValueError('Invalid reference observation')
            data[kind] = {row['program']: row for row in rows}
            if not rows or len(data[kind]) != len(rows):
                raise ValueError('Missing or duplicate observations')
        if data['score'].keys() != data['live'].keys():
            raise ValueError('Mismatched programs')
        for i, score in data['score'].items():
            live = data['live'][i]
            fields = ['name', 'recipe_blake3', 'schedule_id', 'pcm_sha256', 'pending_tail']
            first = next((k for k in fields if live[k] != score[k]), None)
            doc['comparisons'].append(dict(hz=rate, program=i, name=live['name'],
                first_difference=first, live_block=live['block'], score_block=score['block'],
                recipe_blake3=live['recipe_blake3'], live_pcm=live['pcm_sha256'],
                score_pcm=score['pcm_sha256']))
    with out.open('x') as f:
        json.dump(doc, f, indent=2, allow_nan=False)
        f.write('\n')


def snapshot(first, second, out):
    a, b = [json.loads((p / 'report.json').read_bytes()) for p in (first, second)]
    fields = ('name', 'bank', 'recipe_blake3', 'schedule_id', 'pcm_sha256', 'frames',
              'hz', 'filters', 'pending_tail', 'mode')
    if (a['identity']['build'] != b['identity']['build'] or a['schedules'] != b['schedules']
            or set(a['schedules']) != {'survey'}):
        raise ValueError('Expected the same worker and survey')
    rows = []
    for index, (x, y) in enumerate(zip(a['rows'], b['rows'], strict=True)):
        if (x['block'] == y['block'] or any(x[k] != y[k] for k in fields)
                or any(t['reused'] or t['invalid'] or t['timing']['allocations']
                       or t['program'] != index or t['fixture'] != 'survey' for t in (x, y))):
            raise ValueError(f'Invalid pair: {index}')
        row = {k: v for k, v in x.items() if k not in ('blocks','timing','filters','key_range','reused')}
        for i, f in enumerate(x['filters'], 1):
            row.update({f'filter{i}_{k}': v for k, v in f.items()})
        row.update(x['timing'])
        row['verified_block'] = y['block']
        rows.append(row)
    if len(rows) != 128 or len({r['name'] for r in rows}) != 128:
        raise ValueError('Incomplete bank')
    with out.open('x', encoding='utf-8', newline='') as dest:
        writer = csv.DictWriter(dest, ['program', 'name', 'bank'] + sorted(
            set(rows[0]) - {'program', 'name', 'bank'}), lineterminator='\n')
        writer.writeheader()
        writer.writerows(rows)


if __name__ == '__main__':
    snapshot(*map(Path, sys.argv[1:]))
