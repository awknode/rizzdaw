"""Generate worker taps or check the Rust stream against two independent oracles."""
from pathlib import Path
import sys

import numpy as np

from forge_pulse_decimator import carrier_signal, decimate, fir
from forge_pulse_reference import N, error, load, project


def validate(folder, speed):
    def control(t):
        return 0.5 - 0.5 * np.cos(2 * np.pi * speed * t)

    amounts = control(np.arange(N) / N)
    ideal = project(137, control, 64)
    previous = load(folder.parent, f'legacy-move-{speed}')
    existing = load(folder, f'stream-1-{speed}')
    assert np.array_equal(previous, existing)
    existing += 1.96 * amounts / np.pi
    print(speed, 'legacy error %', error(existing, ideal))
    for rate in (2, 4):
        taps = fir(rate, 16)
        assert taps.tobytes() == (folder / f'{rate}x.f32').read_bytes()
        model = decimate(carrier_signal(137, amounts, rate), taps, rate)
        lagged = decimate(carrier_signal(137, np.roll(amounts, 1), rate), taps, rate)
        # State is warm and periodic. Filter delay plus one sample for width
        # interpolation, fixed by construction rather than best-fit alignment.
        stream = np.roll(load(folder, f'stream-{rate}-{speed}'), -17)
        peak_delta = abs(stream - model).max()
        print(f'{speed} {rate}x error {error(stream, ideal):.5f}% '
              f'vs model peak difference {peak_delta:.3g}; '
              f'one-frame width lag control {error(lagged, ideal):.5f}%')
        assert peak_delta < 1e-5


if __name__ == '__main__':
    root = Path(sys.argv[1])
    if sys.argv[2:] == ['--prepare']:
        root.mkdir()
        for rate in (2, 4):
            fir(rate, 16).tofile(root / f'{rate}x.f32')
    else:
        for speed in (1, 29):
            validate(root, speed)
