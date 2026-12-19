"""Score-only octave placement for held Breath chords under a Prism line."""

from itertools import combinations, product


# One beat against velocity 48 costs 100 for a unison. Approximate shared
# partials in semitones: a low bed's harmonics can cover the lead fundamental,
# while the reverse mainly obscures its overtones. Include adjacent pitches.
_UNIT = 960 * 48**2
_PARTIALS = {0: 100, 7: 12, 12: 42, 19: 23, 24: 14, 28: 8,
             -7: 10, -12: 20, -19: 10, -24: 6}


def _clash(note, key, melody):
    cost = 0
    for on, off, pitch, velocity, _ in melody:
        ticks = min(off, note[1]) - max(on, note[0])
        if ticks > 0 and velocity < 96:
            d = pitch - key
            weight = max(_PARTIALS.get(d, 0), _PARTIALS.get(d - 1, 0) // 2,
                         _PARTIALS.get(d + 1, 0) // 2, 20 if abs(d) == 2 else 0)
            cost += ticks * (96 - velocity)**2 * weight
    return cost


def _spacing(keys):
    ordered = sorted(keys)
    return sum(2 * max(0, b - a - 12) + 6 * max(0, 3 - (b - a))
               for a, b in zip(ordered, ordered[1:]))


def _choices(chord, melody):
    # Chord is in written pitch order. Anchor the bass and try at most 3**3
    # placements. Allow an inner voice to cross if that avoids a very wide gap.
    written = tuple(n[2] for n in chord)
    options = []
    for note in chord:
        k = note[2]
        # A soft-note benefit must not move a backing note onto an accented
        # response. Retain the original as an option even for written unisons.
        accents = {pitch for on, off, pitch, velocity, _ in melody
                   if velocity >= 110 and on < note[1] and note[0] < off}
        keys = [k] + [p for p in (k - 12, k + 12)
                       if k > written[0] and p > written[0] and 40 <= p <= 84
                       and p not in accents]
        options.append({p: _clash(note, p, melody) for p in keys})
    for keys in product(*options):
        if keys != written and len(set(keys)) != len(keys):
            continue
        moved = [p for p, k in zip(keys, written) if p != k]
        penalty = sum(7 + max(0, 48 - p, p - 73)**2 for p in moved)
        penalty += 8 * sum(a > b for a, b in combinations(keys, 2))
        penalty += max(0, _spacing(keys) - _spacing(written))
        cost = sum(table[p] for table, p in zip(options, keys))
        yield keys, cost + penalty * _UNIT, len(moved)


def _leaps(previous, current):
    # Only charge for leaps introduced or enlarged by the edit. No incentive
    # to rewrite a passage merely because the original contains large jumps.
    cost = 0
    for lane in previous.keys() & current.keys():
        old, a = previous[lane]
        new, b = current[lane]
        cost += max(0, abs(b - a) - max(5, abs(new - old)))**2
    return cost * _UNIT // 3


def revoice(lead, bed):
    """Return a fresh [end_tick, [[on, off, key, velocity, lane], ...]]."""
    notes = [list(n) for n in bed[1]]
    bars = {}
    for note in notes:
        bars.setdefault(note[0] // 3840, []).append(note)
    chords = [sorted(bars[b], key=lambda n: n[2]) for b in sorted(bars)]

    # Best prefix per ending voicing, then fewest edits, then pitches for ties.
    # The entire unchanged path competes at zero arrangement penalty.
    paths = [({}, (0, 0, ()))]
    for chord in chords:
        following = []
        for keys, local, edits in _choices(chord, lead[1]):
            voices = {n[4]: (n[2], p) for n, p in zip(chord, keys)}
            best = min((cost + _leaps(prev, voices), count, path)
                       for prev, (cost, count, path) in paths)
            cost, count, path = best
            following.append((voices, (cost + local, count + edits, path + (keys,))))
        paths = following

    _, _, winner = min(rank for _, rank in paths)
    for chord, keys in zip(chords, winner):
        for note, key in zip(chord, keys):
            note[2] = key
    return [bed[0], notes]
