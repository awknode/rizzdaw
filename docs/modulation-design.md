# Track modulation v1 · T-217 / M0

Proposed [contract](changes/CR-draft-T-217.md). The [schema](schema/modulators.schema.json)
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
2. Bound base to descriptor range (default if nonfinite), then `normalize`.
   For signed sources clip x to [-1,1]; bipolar uses x and unipolar (x+1)/2.
   For follower envelope e clipped to [0,1], use 2e-1 and e respectively.
   Drop nonfinite samples before polarity conversion. Multiply by signed
   depth in fractions of full travel. Sum offsets in f64 by ascending slot.
3. Clamp **once after addition** to [0,1]. Thus .8 + .6 − .5 gives .9,
   not .5. Apply descriptor `denormalize` once (log included); zero total
   offset returns the exact plain base. Feed Flow's private parameter block
   before the device's existing smoothing, never the shared UI atomics.
   Macro travel is linear [0,1]; map the composed position through existing
   rack ranges (including reversed ranges), smoothing at destination only.
   Forge receives one global control stream before its internal voice matrix.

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
phase is fractional musical distance within it, snapped to zero on that
sample. V4 uses transport sync, phase default zero, unity rate, no delay
or fade. No note retrigger here. Loop wraps chase the destination tick;
continuous audio histories (including follower) flow through wraps.

For exact seek PCM and offline ranges, restore complete state immediately
before the requested frame by silent replay from origin off callback, or
from an equivalent checkpoint (including PDC, filter, voice, smoother and
follower histories). Install at a block boundary. Phase alone cannot restore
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

## Standalone red contracts

Each Rust fence is an independent test crate. Replace the inert adapters
in M1/M2; these are acceptance fixtures, not runtime implementations.

```rust
pub struct Step { pub value: f32, pub glide: f32, pub probability: f32 }
pub struct Position { pub tick: f64, pub division: u32, pub seed: u64 }
pub fn steps(_: &[Step], _: f32, _: Position) -> f32 { 0.0 }
pub fn random(_: Position, _: bool) -> f32 { 0.0 } // smooth flag
pub struct Follower { pub rate: u32, pub attack_ms: f32, pub release_ms: f32,
                      pub gain_db: f32, pub focus_hz: Option<f32>, pub state: f32 }
impl Follower { pub fn push(&mut self, _: [f32; 2]) -> f32 { self.state } }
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
    let mut f = Follower { rate: 48000, attack_ms: 10.0, release_ms: 100.0,
                           gain_db: 0.0, focus_hz: None, state: 0.0 };
    let crossing = (1..=505).find(|_| f.push([1.0; 2]) >= 0.70794576);
    assert!(matches!(crossing, Some(456..=504)));
}
#[test] fn repeat() {
    let x = random(at(0.0), false);
    assert_ne!(x, random(at(480.0), false));
    assert_eq!(x, random(at(0.0), false));
    assert_eq!(x, 2.0 * 0xe220a8 as f32 / 16777216.0 - 1.0);
}
```

M2 adapter: `render` drives a 48 kHz, 120 BPM sustained saw through a
Filter with transport sine 1/8T depth .3 on freq_hz. Return mono PCM bits.
`guarded` must measure process_block allocations and frees using the engine
guard, with all routes live. `resolve` returns active device IDs in route order.

```rust
pub enum Address<'a> { Device(u128, &'a str), Macro(u8), Forge(&'a str) }
pub struct Route<'a> { pub slot: u8, pub target: Address<'a>, pub depth: f32, pub bipolar: bool }
pub enum Source<'a> {
    Lfo { shape: &'a str, division_ticks: u32, phase_deg: f32 },
    Steps { table: &'a [(f32, f32, f32)], division_ticks: u32, swing: f32 },
    Follower { from: u128, attack_ms: f32, release_ms: f32, gain_db: f32, focus_hz: Option<f32> },
    Random { division_ticks: u32, smooth: bool },
}
pub trait Plan {
    fn compile(track: u128, slots: &[Option<Source<'_>>; 8], routes: &[Route<'_>])
        -> Result<Self, String> where Self: Sized;
    fn process(&mut self, absolute: i64, keys: &[[f32; 2]], bases: &[f32], out: &mut [f32]);
}
fn resolve(_: &[u128], _: &[u128]) -> Vec<u128> { vec![] }
fn followers(_: &[(u8,u8)], _: &[(u8,u8)]) -> Vec<bool> { vec![] }
fn compose(plain: f64, _: &[f64]) -> f64 { plain } // log descriptor 10..1000
fn span(_: usize, remaining: usize) -> usize { remaining }
fn render(_: usize, _: usize, frames: usize) -> Vec<u32> { vec![0; frames] }
fn guarded(_: usize, _: usize, _: usize) -> Option<usize> { None }
#[test] fn normalized_sum() {
    assert!((compose(100.0, &[0.75, -0.5]) - 316.227766).abs() < 0.001);
    assert_eq!(compose(100.0, &[0.8]), 1000.0);
    assert_eq!(compose(100.0, &[-0.8]), 10.0);
}
#[test] fn dormant_and_undo() {
    let routes = [7, 8];
    assert_eq!(resolve(&routes, &[9, 8]), [8]);
    assert_eq!(resolve(&routes, &[8, 7]), routes);
}
#[test] fn feedback() {
    assert_eq!(followers(&[(1,2)], &[(2,1),(3,3),(1,4)]), [false,false,true]);
}
#[test] fn absolute_grid() {
    assert_eq!([span(31,64), span(32,64), span(35,3)], [1,32,3]);
}
#[test] fn blocks() {
    let reference = render(64,0,16001);
    assert!(reference.iter().any(|&x| x != 0));
    for n in [17,256,480,512,4096] {
        assert_eq!(reference, render(n,0,16001));
    }
}
#[test] fn seek() {
    let tail = render(480,8003,1024);
    assert!(tail.iter().any(|&x| x != 0));
    assert_eq!(tail, render(256,0,9027)[8003..]);
}
#[test] fn full_plan() { assert_eq!(guarded(8,8,8), Some(0)); }
```

Run from the worktree root:

    sed -n '/^```python$/,/^```$/p' docs/modulation-design.md | sed '1d;$d' | python3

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
assert not v.is_valid(dict(version=1, modulators=[mod]*9))
mod['targets'][0]['depth'] = 1.01
assert not v.is_valid(example)
blocks = re.findall(r'```rust\n(.*?)```', doc, re.S)
assert len(blocks) == 2
with tempfile.TemporaryDirectory(dir='.') as d:
    for name, code, count in zip(['m1','m2'], blocks, [4,7]):
        exe = d+'/'+name
        subprocess.run(['rustc','--edition=2021','--test','-','-o',exe],
                       input=code, text=True, check=True)
        result = subprocess.run([exe], capture_output=True, text=True)
        print(name, result.stdout.strip().splitlines()[-1])
        assert result.returncode == 101 and f'0 passed; {count} failed;' in result.stdout
```
