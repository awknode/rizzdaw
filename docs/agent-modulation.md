# Track modulation and device automation

Use `plan` before `apply`. These actions accept a track UUID or unique name
and enabled local built-in inserts by UUID, palette name or stable type.
Use UUIDs for repeated inserts. Only continuous registry keys are eligible;
host tempo, discrete parameters, plug-ins, Forge and rack macros are excluded.

```json
{"version":1,"actions":[
  {"op":"modulate","track":"Bass","source":{"type":"follower","from":"Kick"},"targets":[{"device":"Filter","param":"freq_hz","depth":-0.4}]},
  {"op":"automate","track":"Bass","target":"device:Filter/freq_hz","generator":{"shape":"triangle","from_tick":0,"to_tick":960,"period":"1/4","min":200,"max":800}}
]}
```

`modulate` appends the lowest free slot (0–7). Supply 1–8 distinct targets
with depth −1…1. `lfo` defaults to sine, quarter-note transport sync;
optional `phase_deg` and structural `pattern` follow the M2 decoder.
`steps` uses `steps` with 2–64 values in −1…1 or objects containing `value`,
optional `glide` and `probability` (defaults 0 and 1). Default sync is `1/4`
and swing is zero. Both default to bipolar. `follower` is unipolar, with
`from` required, 10 ms attack, 100 ms release, 0 dB gain and no focus.
Self-keys and feedback through outputs, sends, sidechains or other followers
are rejected. Existing assignments retain their IDs and order.

Device automation replaces one lane. Use `points` (strictly increasing
integer `tick` and plain-unit `value`, linear interpolation; `[]` clears)
or `generator`. The legacy `lane` form retains its original parser.
The example writes 200, 800, 200 Hz at ticks 0, 480, 960. The endpoint is
inclusive. Periods use `1/1` through `1/64` powers of two with optional D/T.
Sine starts midrange rising, sampled at 16 subdivisions; triangle starts low;
square starts high. Ramps reach the opposite extreme one tick before reset.
`steps` takes 2–64 normalized 0…1 fractions of min…max. Square and steps
hold their values. Subdivision ticks round down from each cycle origin.
Reject colliding steps or more than 1,024 points before expansion.

Catalog follow-up for lead (b86e600): publish closed source variants with
their defaults and ranges; expose target/points versus generator versus
legacy lane as schema alternatives, forbid extra point properties and
describe normalized steps and the expansion limit. Current top-level
checks alone do not express these constraints.
