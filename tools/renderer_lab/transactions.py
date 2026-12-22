"""Black-box transaction vectors, not a scheduler. Emit stimuli or verify observations."""
import argparse
import json
from pathlib import Path

from fixtures import canonical, sha


def vectors():
    # Two unsmoothed test descriptors x and y, unit interval, initial .25/.75.
    # Observation rows are [frame, published x, published y, audible x].
    start, changed = [.25, .75, .25], [.5, .125, .5]
    edit = [['x', .5], ['y', .125]]
    def case(name, actions, outcomes, points, **kwargs):
        return dict(id=name, actions=actions, expected=dict(outcomes=outcomes, samples=points,
                    callback_heap_ops=0, callback_drops=0, partial_commits=0), **kwargs)
    batch = ['submit', 41, 1, 0, edit]
    apply = ['process', 64]
    return [
        case('capacity-one', [batch, ['submit', 41, 2, 0, [['x', 1]]], apply],
             [[1, 'applied'], [2, 'busy']], [[0, *changed], [63, *changed]]),
        case('reject-last', [['submit', 41, 1, 0, edit + [['unknown', 0]]], apply],
             [[1, 'invalid']], [[0, *start], [63, *start]]),
        case('late-node-refusal', [batch, apply], [[1, 'rejected']], [[0, *start], [63, *start]],
             fault='y descriptor valid but node refuses edit; include history and readback in rollback'),
        case('wrong-epoch', [['submit', 40, 1, 0, edit], apply], [[1, 'stale']], [[0, *start]]),
        case('swap-before-apply', [batch, ['install', 42], apply], [[1, 'stale']], [[0, *start]]),
        case('duplicate-sequence', [batch, apply, ['submit', 41, 1, 0, [['x', 1]]], apply],
             [[1, 'applied'], [1, 'stale']], [[0, *changed], [64, *changed]]),
        case('cancel-pending', [batch, ['cancel', 1], apply], [[1, 'cancelled']], [[0, *start]]),
        case('offset-63', [['submit', 41, 1, 63, edit], apply, apply], [[1, 'applied']],
             [[0, *start], [62, *start], [63, *changed], [64, *changed]]),
        case('offset-past-end', [['submit', 41, 1, 64, edit], apply], [[1, 'invalid']], [[63, *start]]),
        case('automation-wins', [['read-lane', 'x', 0, 64, .875], ['submit', 41, 1, 31, edit], apply, apply],
             [[1, 'applied']], [[30, .25, .75, .875], [31, .5, .125, .875], [64, *changed]]),
        case('queue-limit', [['submit', 41, 1, 0, edit], apply], [[1, 'capacity']], [[0, *start]],
             max_entries=1),
        case('retire-backpressure', [batch, ['stall-retire'], apply, ['resume-retire'], apply],
             [[1, 'applied']], [[0, *start], [63, *start], [64, *changed]]),
    ]


def specification():
    return dict(schema='rizz-transaction-proposal/v1', epoch=41, mailbox_capacity=1,
                frames=64, initial={'x': .25, 'y': .75}, vectors=vectors())


def check(report):
    spec = specification()
    if report['plan_sha256'] != sha(canonical(spec)):
        raise ValueError('different transaction plan')
    rows = report['observations']
    if set(rows) != {v['id'] for v in spec['vectors']}:
        raise ValueError('missing or extra vector')
    return [v['id'] for v in spec['vectors'] if canonical(rows[v['id']]) != canonical(v['expected'])]


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('receipt', type=Path, nargs='?')
    args = parser.parse_args()
    if args.receipt is None:
        print(canonical(specification()).decode())
    else:
        try:
            failures = check(json.loads(args.receipt.read_bytes()))
            print(json.dumps(dict(total=len(vectors()), failures=failures)))
            raise SystemExit(bool(failures))
        except (OSError, ValueError, KeyError, TypeError) as error:
            parser.error(str(error))
