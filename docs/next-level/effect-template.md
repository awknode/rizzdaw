# Building an effect from the X0 example

[Trim](../../crates/rizz-dsp/src/template_effect.rs) is a working stereo
processor for copying into a new module. Its one knob reduces both channels
by up to 24 dB. A read-only meter reports the actual multiplier. Follow
[context §4.1](context.md#41-adding-a-built-in-effect) in this order:

1. **Kind.** Ask the integrator for the X0 `BuiltinKind` batch and shared
   module declarations (`pub mod oversample; pub mod template_effect;`).
   Use the assigned variant, label and persisted ID. Trim is example code;
   leave it out of `ALL`.
2. **DSP.** Copy `PARAMS`, `params()`, `create()` and the processor into
   `crates/rizz-dsp/src/<name>.rs`. Import the shared meter types from
   `crate::template_effect`. Register e.g. `BuiltinKind::Shaper => shaper::params()`
   in `builtin_params` and `BuiltinKind::Shaper => shaper::create()` in
   `create_builtin` in `lib.rs`. Keep stable keys and slot order. The Trim
   descriptor supplies range, unit, default, taper and ramp time. Associate
   registry help with the same key (e.g. “Reduce both channels equally”).
   Prepare buffers off-thread. `set_sample_rate` configures the ramp;
   `reset` makes the next target immediate. `process` reads clamped values
   once per call, converts dB to amplitude, and advances the smoother once
   per stereo frame. Never restart state at block boundaries.
3. **Latency.** Trim reports zero. For a delayed processor implement
   `Processor::latency_samples()` in original frames. Return the bare effect;
   engine bypass uses `BypassState` from `latency.rs`. Align internal dry
   paths separately. See the oversampling notes below.
4. **Editor.** Put control and meter logic in a framework-free U0 view-model.
   In `crates/rizz-ui/src/views/devices/sound.rs` route to a card that draws
   those values and forwards gestures. Use descriptor labels, ranges and
   choices, accessible help and keyboard controls. Meter reads are not edits.
5. **Discovery.** Check `apps/rizzdaw/src/session/library/catalog.rs` and
   `apps/rizzdaw/src/session/rack/factory.rs` for explicit lists. Verify
   insertion on a track and master, and a rack macro targeting a stable key.
6. **Chains.** Coordinate edits to `crates/rizz-dsp/src/chains.rs`. Specify
   overrides by key, let omitted parameters use defaults and test recall.
7. **Agents.** Check `apps/rizzdaw-cli/src/agent/catalog.rs`. Inspect
   `rizzdaw-cli actions` for the exact ID, control keys, ranges and choices.
   One descriptor table supplies both recipe and editor values.
8. **Tests.** Copy the neutral and bypass checks, parameter round trip,
   allocation guard and 64/256/480/512/4096 partition test. At 48 kHz the
   example ramps from unity to −20 dB over 960 samples; expect 0.55 at
   sample 480 and 0.1 at 960. Add device-specific numerical tests. After
   registration exercise engine `rt_safety`, save/reopen a real project and
   compare its render. See [verification](verification.md) for the gates.
9. **Docs.** Add the user-facing controls, defaults, latency and listening
   example to the relevant `docs/sound-*.md` and link it from `sound.md`.

## Telemetry

During plan construction call `create_with_meter()` to obtain both the boxed
processor and its `Meter`. Keep the reader associated with the active device
instance across swaps. Clone readers and retire them off the audio thread.
The DSP owns `MeterWriter`; publish once after the frame loop, as Trim does
with `self.meter.publish(self.gain.current())`. Read `meter.load()` on the
UI thread. Relaxed atomics suffice for independent values; a group of reads
is not a synchronized snapshot. Never use these values as audio inputs.

For Squash use one writer per band, reporting signed gain change in dB;
for Pump publish the current linear gain. Explicitly label reduction-only
meters (positive dB removed). Test against measured output, including during
ramps. Reset to neutral and report neutral for internally bypassed bands.
Whole-device bypass can skip `process` entirely: gate the displayed value
on the host enable flag (0 dB change or 1 linear) to avoid stale readings.

## Oversampling a nonlinear stage

Keep one [Oversampler](../../crates/rizz-dsp/src/oversample.rs) per channel.
Construct with `Oversampler::new(Factor::X4)` or `Factor::X2`. For each input
sample use `let wet = os.process(x, |v| (drive * v).tanh());` with `x: f32`
and `drive: f64`. The closure runs four or two times in sequence. Configure
any filters inside it at the higher rate. Reset both channel histories on
processor reset. Never share histories between channels.

The two FIR passes delay the peak by 80 frames at 2× and 120 at 4×. If the
mode is automatable, keep plan latency fixed at 120: delay 1× by 120 and
2× by 40, delay dry by 120, and crossfade aligned, warmed paths. The X0
impulse tests sample the response every 0.00025·fs from DC through high-rate
Nyquist. On the standalone Linux run the 2×/4× round-trip ripples through
0.45·fs were 0.0001134/0.0001174 dB. Worst measured attenuation across both
directions from 0.55·fs was 109.000 dB. These are converter measurements;
test aliasing with the actual nonlinear transfer separately.
