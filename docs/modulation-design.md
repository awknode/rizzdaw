# Track modulation v1 · T-217 / M0

### A7 bounded LFO depth

An LFO can carry a `depth_window` step lane, e.g.
`{"start_tick":3840,"end_tick":7680}`. From the inclusive start up to
the exclusive end, the target depths apply and pattern step one starts at
the window origin. Before and after the window this source supplies no
offset (including for unipolar targets). Other sources keep their clocks.
Both endpoints use the project time map's rounded sample, must be strictly
increasing integers and lie within 0–1,000,000,000 ticks. Without this
optional field the transport retains its original anchor and full span.
The entire graph, including this lane, participates in Forge print keys.
Older v1 readers that reject the additional field retain the graph as opaque.

[CR-013](changes/CR-013.md). The [schema](schema/modulators.schema.json)
describes the **value** of `org.rizzdaw.modulators` in track passthrough:

```json
{"version":1,"modulators":[{"slot":0,
 "source":{"type":"lfo","shape":"sine","sync":"1/8T","retrigger":"transport"},
 "targets":[{"device":"6f1c9d2e-8a4b-4c3d-9e2f-0a1b2c3d4e5f","param":"freq_hz","depth":0.7,"polarity":"bipolar"},
            {"param":"rack.macro.1","depth":-0.25,"polarity":"unipolar"},
            {"param":"forge.filter1.cutoff","depth":0.2,"polarity":"bipolar"}]}]}
```

## Compilation and identity (M2)

Off RT, bound the compact UTF-8 value to 131072 bytes inclusive. Validate
schema, finite representable numbers, unique slots (0–7) and unique addresses
within each slot (0–8 targets); repeated addresses across slots sum. Array
order has no meaning. Keep holes on deletion. Reject invalid edits atomically
with field paths, including unresolved new links. On load, oversized, malformed
or unsupported payloads (including unknown fields) stay opaque, inactive and
read-only as a whole. Preserve original data and sibling fields through CR-002
and verified saves; never serialize the resolved plan back into the document.
Missing extension or no active edges uses the exact old render path.

Resolve on the original owner TrackId before rack expansion. A device address
requires that same local DeviceId and registered continuous automatable key.
No master, hosted, temporary strip, mix-map, discrete, host tempo or modulator
targets. Rack identity is the track's rack slot plus macro number (1–8);
Forge identity is the track's single global Forge slot plus qualified key.
No fallback by label, list position or default. Missing, ambiguous, bypassed
or incompatible destinations silence **only that assignment**. Replacing a
rack or Forge patch in the same logical slot reuses its matching controls;
a new device UUID never inherits routes. Re-resolve every compile, including
undo. Dormancy means no write, offset (even unipolar), stale override, error
or data deletion. A source with no live nonzero targets consumes no DSP or
routing resources. Keep other targets and independent lanes playing.

Follower `from` is another TrackId. Reuse mix-map key buffers and solo
dependencies. Tap post-fader stereo, silence for an actually muted key;
missing key disables the whole source. Add candidate key → consumer edges
to validated audio, rack, send and sidechain dependencies before scheduling
(include expanded macro consumers). Reject self or cyclic edits. On load,
compute strongly connected components of the union; disable every follower
with an internal edge in a cyclic component, including self loops. Retain
all original audio edges. Rebuild order and PDC without disabled links.
Align key and destination inputs to the same project frame by delaying the
earlier path; keep dependent work serial. No previous-callback feedback.

## Per-sample order

1. Use Flow's existing plain-unit lane value (including monitoring), otherwise
   the unmodulated manual value. Preserve endpoint holds and segment shapes.
   Mix-map volume, pan and cutoff still operate separately. Never record the
   modulated output or feed the previous frame's result into the base.
2. For a valid plain base use the exact value. Replace invalid input with
   descriptor default. Defer `normalize` until destination composition.
   For signed sources clip x to [-1,1]; bipolar uses x and unipolar (x+1)/2.
   For follower envelope e clipped to [0,1], use 2e-1 and e respectively.
   Drop nonfinite samples before polarity conversion. Multiply by signed
   depth in fractions of full travel. Sum offsets in f64 by ascending slot.
3. Clamp `normalize(base) + total_offset` **once after addition** to [0,1].
   Thus .8 + .6 − .5 gives .9,
   not .5. Apply descriptor `denormalize` once (log included); zero total
   offset returns the exact plain base. Feed Flow's private parameter block
   before the device's existing smoothing, never the shared UI atomics.
   Macro travel is linear [0,1]; map the composed position through existing
   rack ranges (including reversed ranges), smoothing at destination only.
   This finalization belongs to the destination. For Forge, **do not finalize
   in the track engine**. Send the exact plain base and unclamped f64 sum of
   normalized offsets (ascending track slots) per target and absolute sample.
   Forge adds internal offsets in ascending matrix slot order to that sum,
   then clamps the normalized result once, applies taper once and smooths
   once at the destination. If combined offset is zero, preserve the plain
   base bit-for-bit without a normalize/denormalize round trip. Global LFO
   controls are computed once per sample; reject per-voice routes into them.

## Clock and state

Batch on absolute project intervals [32k,32k+32), splitting further at host
ends, tempo edges and transport jumps. Use Flow's actual delayed positions
per consumer (input and upstream latency), not output counters. Negative
preroll contributes nothing. Compute every sample in each fragment; no
lookahead, hold or restart at callback boundaries. Cache once per track
source per timeline sample, retaining history for latency differences.

Use the tempo map from tick zero, PPQ 960. Division `1/n` = 3840/n ticks,
D ×3/2, T ×2/3. Convert absolute boundaries with SPEC §3.1 rounding,
never add rounded periods. The boundary sample belongs to the new interval;
M2 chooses the interval by comparing the frame against rounded absolute
starts (including swung starts), then supplies M1/V4 its snapped start tick
on equality, otherwise the inverse-map fractional tick within that interval.
For example frame 6857 at 48 kHz/140 BPM starts tick 320 despite inverse
319.9933… . V4 uses transport sync, phase default zero, unity rate, no delay
or fade. No note retrigger here. Loop wraps chase the destination tick;
continuous audio histories (including follower) flow through wraps.

For exact seek PCM and offline ranges, restore complete state immediately
before the requested frame by silent replay from origin off callback, or
from an equivalent checkpoint (including PDC, filter, voice, smoother and
follower histories). Install the prepared plan at a block boundary only if
its revision and transport request still match; skip normal state transfer
so live histories cannot overwrite it. Compare PCM before transport fades.
Existing live `TransportCmd::Seek` alone only chases position, not historical
PCM; exact playback requires this prepared-seek path. Phase alone cannot restore
filter memory. Carry unchanged source state by track, slot, source config,
rate and key path across edits; new or reactivated followers start silent.
Keep unchanged devices by ID. Retire old storage via collector. Preallocate
eight source states and 64 links per participating track, scratch, delay
rings and indices in plan compilation; reject unsupported latency budgets
there. No parsing, allocation/free, locks, logging, I/O or panic paths on RT.

## Source conventions (M1)

Step index is absolute, table access modulo length. Delay odd starts by
swing × division, leaving even starts fixed. Glide ramps linearly during
the final fraction of the swung interval toward the next effective value.
Probability misses yield zero. Random holds a signed value or interpolates
to the next using smoothstep. Use counter-based draws for both: seed = XOR
of big-endian UUID halves and slot, SplitMix64 finalizer on seed plus
`0x9e3779b97f4a7c15 * (index+1)` wrapping, top 24 bits / 2²⁴ gives u;
hit iff u < probability, random = 2u−1. No seek-time iteration.

Follower: optional V2 SVF band-pass per channel (Q=1, cap center at
0.45 × sample rate), then stereo max absolute magnitude and dB gain.
One-pole rise reaches −3 dB of a unit step at attack; decay falls 3 dB
at release. Sanitize nonfinite input to silence and flush denormal state.
Authoring defaults: gain 0, attack 10 ms, release 100 ms, no focus;
steps glide/swing zero, probability one; polarity unipolar for follower,
bipolar otherwise. Resolve names and fill defaults before validation.
M5 resolves unique track/device names to UUIDs, qualifies `forge:k` as
`forge.k` and `rack:macro.n` as `rack.macro.n` (validate 1–8 **before**
subtracting one for the internal index). Expand numeric steps to objects;
default sync `1/4`, random stepped, LFO sine/transport, depth required.
Assign lowest free slot. Validate against shared registry keys, flags,
units, defaults and ranges, not UI labels. M7 owns a coordinated pattern
schema, reader, writer and phase extension; do not emit patterns before
that revision. This closed subset treats them as opaque for the whole track
extension, never as a fallback constant rate.

Integration gates: test slot/address duplicates, 131072/131073 bytes,
unrepresentable numerics, graph validation and registry failures in compiler
tests; verify opaque and dormant save/edit/reopen with persistence. Test
bounded ring wrap and plan transfer, denormals, finite output, repeats,
range parity, RT guard and release CPU separately from these red fixtures.

## Standalone red contracts

Each Rust fence is an independent test crate. Replace the inert adapters
in M1/M2; these are acceptance fixtures, not runtime implementations.

```rust
pub struct Step { pub value: f32, pub glide: f32, pub probability: f32 }
pub struct Position { pub tick: f64, pub division: u32, pub seed: u64 }
pub fn steps(_: &[Step], _: f32, _: Position) -> f32 { 0.0 }
pub fn random(_: Position, _: bool) -> f32 { 0.0 } // smooth flag
pub struct Follower { envelope: f32, _svf: [[f64; 2]; 2] }
impl Follower {
    pub fn new(_rate: u32, _attack_ms: f32, _release_ms: f32,
               _gain_db: f32, _focus_hz: Option<f32>) -> Self {
        Self { envelope: 0.0, _svf: [[0.0; 2]; 2] }
    }
    pub fn push(&mut self, _: [f32; 2]) -> f32 { self.envelope }
}
fn at(tick: f64) -> Position { Position { tick, division: 480, seed: 0 } }
fn pair(glide: f32) -> [Step; 2] {
    [-1.0, 1.0].map(|value| Step { value, glide, probability: 1.0 })
}
#[test] fn boundaries() {
    let sample = |t| steps(&pair(0.0), 0.0, at(t));
    assert_eq!([sample(479.99), sample(480.0), sample(960.0)], [-1.0, 1.0, -1.0]);
    assert_eq!(steps(&pair(0.0), 0.5, at(719.0)), -1.0);
    assert_eq!(steps(&pair(0.0), 0.5, at(720.0)), 1.0);
}
#[test] fn glide() {
    assert_eq!(steps(&pair(1.0), 0.0, at(360.0)), 0.5);
    assert_eq!(steps(&pair(1.0), 0.0, at(480.0)), 1.0);
}
#[test] fn attack() {
    let mut f = Follower::new(48000, 10.0, 100.0, 0.0, None);
    let crossing = (1..=505).find(|_| f.push([1.0; 2]) >= 0.70794576);
    assert!(matches!(crossing, Some(456..=504)));
}
#[test] fn stereo_focus() {
    let mut a = Follower::new(48000, 1.0, 100.0, 0.0, Some(1000.0));
    let mut b = Follower::new(48000, 1.0, 100.0, 0.0, Some(1000.0));
    let mut peak = 0.0f32;
    for i in 0..2400 {
        let x = (std::f32::consts::TAU * i as f32 / 48.0).sin();
        let y = a.push([x, -x]);
        assert!((y - b.push([0.0, x])).abs() < 1e-5);
        peak = peak.max(y);
    }
    assert!(peak > 0.5);
}
#[test] fn repeat() {
    let x = random(at(0.0), false);
    assert_ne!(x, random(at(480.0), false));
    assert_eq!(x, random(at(0.0), false));
    assert_eq!(x, 2.0 * 0xe220a8 as f32 / 16777216.0 - 1.0);
}
```

M2 adapter: `render` drives a 48 kHz, 120 BPM sustained saw through a
Filter with transport sine 1/8T on freq_hz. Return pre-fade mono PCM bits
after prepared seek to `start`. `guarded` must count **active** routes and
measure process_block allocations and frees using the engine guard.

`Context` borrows compiled graph inputs after cycle pruning: eligible local
registry destinations (fixture devices are Filters), plain manual values,
Flow linear point lists in ticks, and available stereo taps. Production
substitutes compiled Flow curves and tempo map. Compile copies/resolves
these off RT. Each process call handles one sample within a grid fragment.
Fixed buffers use destination order (≤64) and tap order (≤8 distinct key
tracks); no name lookup. For history size H = 1 + maximum compensated
consumer lag, retain H samples per source plus actual transport positions.
Frame `now` is the common PDC-aligned source evaluation position. Each
`keys[i]` is tap i aligned to `now` using its compiled path latency. Read
control history `lag` frames back for each destination at `at[i]` (actual
delayed frame, **not** `now-lag` across wraps). Compute Flow there. Empty
history gives no modulation. Return a fresh assignment write per destination
or None for inactive; Flow still runs independently. Prevalidate lengths and
H against engine capacity off RT. `transfer` swaps matching histories into
an ordinary replacement plan; retired storage remains on the old plan.

```rust
#[derive(Clone, Copy)]
pub enum Address<'a> { Device(u128, &'a str), Macro(u8), Forge(&'a str) }
pub struct Route<'a> { pub slot: u8, pub target: Address<'a>, pub depth: f32, pub bipolar: bool }
pub enum Source<'a> {
    Lfo { shape: &'a str, division_ticks: u32, phase_deg: f32 },
    Steps { table: &'a [(f32, f32, f32)], division_ticks: u32, swing: f32 },
    Follower { from: u128, attack_ms: f32, release_ms: f32, gain_db: f32, focus_hz: Option<f32> },
    Random { division_ticks: u32, smooth: bool },
}
pub struct Dest<'a> {
    pub address: Address<'a>, pub lag: usize, pub manual: f32, pub lane: &'a [(i64, f32)],
}
pub struct Context<'a> {
    pub track: u128, pub rate: u32, pub bpm: f64, pub taps: &'a [(u128, usize)],
    pub destinations: &'a [Dest<'a>], pub slots: &'a [Option<Source<'a>>; 8],
    pub routes: &'a [Route<'a>],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Write { Plain(f32), Forge { base: f32, offset: f64 } }
pub struct Plan;
impl Plan {
    pub fn compile(_: Context<'_>) -> Result<Self, String> { Ok(Self) }
    pub fn transfer(&mut self, _old: &mut Self) {}
    pub fn active(&self) -> usize { 0 }
    pub fn process(&mut self, _now: i64, _at: &[i64], _keys: &[[f32; 2]],
                   _out: &mut [Option<Write>]) {}
}
fn followers(_: &[(u8,u8)], _: &[(u8,u8)]) -> Vec<bool> { vec![] }
fn compose(plain: f64, _: &[f64]) -> f64 { plain } // log descriptor 10..1000
fn span(_: usize, remaining: usize) -> usize { remaining }
fn render(_block: usize, _start: usize, frames: usize, _depth: f32) -> Vec<u32> { vec![0; frames] }
fn guarded(_: usize, _: usize, _: usize) -> Option<(usize,usize,usize)> { None }
#[test] fn normalized_sum() {
    assert!((compose(100.0, &[0.75, -0.5]) - 316.227766).abs() < 0.001);
    assert_eq!(compose(100.0, &[0.8]), 1000.0);
    assert_eq!(compose(100.0, &[-0.8]), 10.0);
}
fn device(id: u128) -> Address<'static> { Address::Device(id, "freq_hz") }
fn fixture(ids: &[u128], bpm: f64) -> Plan {
    let destinations: Vec<_> = ids.iter().map(|&id| Dest { address: device(id), lag: 0,
        manual: 800.0, lane: &[(0,200.0),(960,600.0)] }).collect();
    let mut slots = std::array::from_fn(|_| None);
    slots[3] = Some(Source::Steps { table: &[(1.,0.,1.),(-1.,0.,1.)],
        division_ticks: 320, swing: 0.0 });
    let routes = [7,8].map(|id| Route { slot: 3, target: device(id),
        depth: 1.0/3.0, bipolar: true });
    Plan::compile(Context { track: 1, rate: 48000, bpm, taps: &[],
        destinations: &destinations, slots: &slots, routes: &routes }).unwrap()
}
fn check(x: Option<Write>, expected: f32) {
    assert!(matches!(x, Some(Write::Plain(v)) if (v-expected).abs() < 0.02), "{x:?}");
}
#[test] fn flow_plus_steps() {
    // Filter 20..20000 Hz: ±1/3 travel multiplies by 10 or 0.1.
    let mut plan = fixture(&[7],120.0);
    let mut out = [None];
    for t in 0..=12000 {
        plan.process(t,&[t],&[],&mut out);
        match t {
            0 => check(out[0],2000.0),
            6000 => check(out[0],3000.0),
            12000 => check(out[0],40.0),
            _ => (),
        }
    }
}
#[test] fn rounded_start() {
    let mut plan = fixture(&[7],140.0);
    let mut out = [None];
    for t in 0..=6857 {
        plan.process(t,&[t],&[],&mut out);
        if t == 6856 { assert!(matches!(out[0],Some(Write::Plain(v)) if v > 3300.0)); }
    }
    check(out[0],33.3333);
}
#[test] fn dormant_and_undo() {
    let mut plan = fixture(&[7,8],120.0);
    let mut out = [None;2];
    for (t,ids) in [[7,8],[9,8],[7,8]].into_iter().enumerate() {
        let mut next = fixture(&ids,120.0);
        next.transfer(&mut plan);
        plan = next;
        plan.process(t as i64,&[t as i64;2],&[],&mut out);
        assert_eq!(plan.active(), if t == 1 {1} else {2});
        let expected = 2000.0 + t as f32 / 6.0;
        if t == 1 { assert_eq!(out[0],None); } else { check(out[0],expected); }
        check(out[1],expected);
    }
}
#[test] fn feedback() {
    assert_eq!(followers(&[(1,2)], &[(2,1),(3,3),(1,4)]), [false,false,true]);
}
#[test] fn separate_keys() {
    let mut slots = std::array::from_fn(|_| None);
    for (i,from) in [2,3].into_iter().enumerate() {
        slots[i] = Some(Source::Follower { from, attack_ms: 1., release_ms: 100.,
            gain_db: 0., focus_hz: None });
    }
    let routes = [0,1].map(|slot| Route { slot, target: device(7+slot as u128),
        depth: 0.5, bipolar: false });
    let destinations = [7,8].map(|id| Dest { address: device(id), lag: 0,
        manual: 200., lane: &[] });
    let mut plan = Plan::compile(Context { track: 1, rate: 48000, bpm: 120.,
        taps: &[(3,0),(2,64)], destinations: &destinations, slots: &slots, routes: &routes }).unwrap();
    let mut out = [None;2];
    for t in 0..480 {
        plan.process(t,&[t,t],&[[0.,0.],[0.,1.]],&mut out);
    }
    assert!(matches!(out[0],Some(Write::Plain(v)) if v > 6000.0));
    check(out[1],200.0);
}
#[test] fn lag_across_wrap() {
    let mut slots = std::array::from_fn(|_| None);
    slots[0] = Some(Source::Steps { table: &[(1.,0.,1.),(-1.,0.,1.)],
        division_ticks: 320, swing: 0. });
    let routes = [7,8].map(|id| Route { slot: 0, target: device(id),
        depth: 1.0/3.0, bipolar: true });
    let destinations = [7,8].map(|id| Dest { address: device(id), lag: (id-7) as usize,
        manual: 400., lane: &[] });
    let mut plan = Plan::compile(Context { track: 1, rate: 48000, bpm: 120., taps: &[],
        destinations: &destinations, slots: &slots, routes: &routes }).unwrap();
    let mut out = [None;2];
    for t in 0..12000 { plan.process(t,&[t,t-1],&[],&mut out); }
    plan.process(0,&[0,11999],&[],&mut out);
    check(out[0],4000.);
    check(out[1],40.);
}
#[test] fn forge_unclamped() {
    let target = Address::Forge("forge.filter1.cutoff");
    let mut slots = std::array::from_fn(|_| None);
    let routes = [1,0].map(|slot| {
        slots[slot as usize] = Some(Source::Steps { table: &[(1.,0.,1.),(-1.,0.,1.)],
            division_ticks: 320, swing: 0. });
        Route { slot, target, depth: 0.75, bipolar: true }
    });
    let mut plan = Plan::compile(Context { track: 1, rate: 48000, bpm: 120., taps: &[],
        destinations: &[Dest { address: target, lag: 0, manual: 743.125, lane: &[] }],
        slots: &slots, routes: &routes }).unwrap();
    let mut out = [None];
    plan.process(0,&[0],&[],&mut out);
    assert_eq!(out[0],Some(Write::Forge { base: 743.125, offset: 1.5 }));
}
#[test] fn absolute_grid() {
    assert_eq!([span(31,64), span(32,64), span(35,3)], [1,32,3]);
}
#[test] fn blocks() {
    let reference = render(64,0,16001,0.3);
    assert_eq!(reference.len(),16001);
    assert_ne!(reference,render(64,0,16001,0.0));
    assert!(reference.windows(2).any(|x| x[0] != x[1]));
    for n in [17,256,480,512,4096] {
        assert_eq!(reference, render(n,0,16001,0.3));
    }
}
#[test] fn seek() {
    let tail = render(480,8003,1024,0.3);
    assert_ne!(tail,render(480,8003,1024,0.0));
    assert!(tail.windows(2).any(|x| x[0] != x[1]));
    assert_eq!(tail, render(256,0,9027,0.3)[8003..]);
}
#[test] fn full_plan() { assert_eq!(guarded(8,8,8), Some((512,0,0))); }
```

Run from the worktree root:

    sed -n '/^```python$/,/^```$/p' docs/modulation-design.md | sed '1d;$d' | python3 -B

This M0 check expects all cases red; remove that expectation when wiring adapters.

```python
import json, pathlib, re, subprocess, tempfile
from jsonschema import Draft202012Validator as Validator
doc = pathlib.Path('docs/modulation-design.md').read_text()
schema = json.loads(pathlib.Path('docs/schema/modulators.schema.json').read_text())
Validator.check_schema(schema)
v = Validator(schema)
example = json.loads(doc.split('```json')[1].split('```')[0])
v.validate(example)
mod = example['modulators'][0]
for source in [dict(type='random', sync='1/4D', mode='smooth'),
               dict(type='steps', sync='1/4', swing=.6,
                    steps=[dict(value=-1, glide=1, probability=.5)]*64),
               dict(type='follower', attack_ms=.1, release_ms=2000, gain_db=24,
                    **{'from':mod['targets'][0]['device']})]:
    mod['source'] = source
    v.validate(example)
def reject(value, keyword):
    assert any(e.validator == keyword for e in v.iter_errors(value)), keyword
# Probe only the cardinality keyword; slot uniqueness is a compiler rule.
limit = schema['properties']['modulators']['maxItems']
assert limit == 8 and not Validator({'maxItems':limit}).is_valid(list(range(9)))
def package(**changes):
    return dict(version=1, modulators=[dict(mod, **changes)])
device = mod['targets'][0]
reject(package(targets=[dict(device, param=f'key{i}') for i in range(9)]), 'maxItems')
reject(package(targets=[dict(device, param='rack.macro.1')]), 'unevaluatedProperties')
reject(package(extra=True), 'additionalProperties')
for n in (1,65):
    reject(package(source=dict(type='steps', sync='1/4', swing=0,
        steps=[dict(value=0, glide=0, probability=1)]*n)), 'oneOf')
mod['targets'][0]['depth'] = 1.01
assert not v.is_valid(example)
blocks = re.findall(r'```rust\n(.*?)```', doc, re.S)
assert len(blocks) == 2
with tempfile.TemporaryDirectory(dir='/tmp/opencode') as d:
    for name, code, count in zip(['m1','m2'], blocks, [5,12]):
        exe = d+'/'+name
        subprocess.run(['rustc','--edition=2021','--test','-','-o',exe],
                       input=code, text=True, check=True)
        result = subprocess.run([exe], capture_output=True, text=True)
        print(name, result.stdout.strip().splitlines()[-1])
        assert result.returncode == 101 and f'0 passed; {count} failed;' in result.stdout
    mutant = blocks[1].replace('vec![0; frames]', 'vec![0.25f32.to_bits(); frames]')
    assert mutant != blocks[1]
    subprocess.run(['rustc','--edition=2021','--test','-','-o',d+'/constant'],
                   input=mutant, text=True, check=True)
    probe = subprocess.run([d+'/constant','blocks','seek'], capture_output=True, text=True)
    assert probe.returncode == 101 and '0 passed; 2 failed;' in probe.stdout
    print('Constant PCM rejected by both render tests')
```
