# T-218 · X0 independent Linux review — bc0699a..9c71fba

**No blocking source findings. Integration required:** `rizz-dsp/src/lib.rs`
declares neither module. Until the integrator adds both declarations, normal
crate tests cannot exercise either file. Confirm discovery of all five tests
and run the DSP and engine gates before accepting integrated coverage.

## Converter

The interpolator delays the even phase by 40 lower-rate frames. The
decimator reads before shifting, pairing even time 2n−80 with odd samples
from 2n−1 through 2n−159. Both phases therefore centre on the same instant.
Round-trip delay is 2×80/2 = 80 original frames, plus 2×80/4 = 40 at 4×.
The 256-frame impulse window covers the full symmetric response. Probing
every decimation phase avoids hiding alias leakage behind interpolation.

Independent `python3 -B -` coefficient check (not execution of Rust): for
f in original-rate units, evaluated H(f) = 0.5 + Σ ODD[i] cos(πf(79−2i))
and H(f)H(f/2) every 1/20000 through each high-rate Nyquist. One-way
peak-to-peak ripple through 0.45: 0.0000568/0.0000587 dB; rejection from
0.55: 109.001 dB for both. This does not establish nonlinear alias performance.

## Contracts and RT

Fixed arrays, bounded rotations and indices, finite-value guards, and one
relaxed scalar store per nonempty Trim call. No heap operations, locks or
I/O apparent in processing/reset. Callers must keep the high-rate closure
and captured destructors RT-safe. Trim follows Processor and Smoother:
initial snap, shared stereo ramp, zero latency, applied gain telemetry.
Tests cover bypass, descriptor/value recall, ramp midpoint/end, reset,
allocation guards and all five partitions. Parameter recall is not project
reopening. Verify reader continuity across plan swaps and neutral display
when bypass skips processing during host integration.

The draft covers all eight requested kinds, stable IDs, exhaustive dispatch,
compatibility and reruns per §3.7. Approval remains with the integrator.
`git diff --check bc0699a 9c71fba` passed. No Cargo builds, runtime tests,
CPU measurements or platform gates run in this review (packet restriction).
