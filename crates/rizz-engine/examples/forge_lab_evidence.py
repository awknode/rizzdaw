"""Reduce two fresh, partition-independent factory surveys to portable reference rows."""
import csv
import json
from pathlib import Path
import sys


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
