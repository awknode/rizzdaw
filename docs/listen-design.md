# `listen` v1 — offline evidence for an edit

A1 defines the command, measurements and [wire schema](schema/listen.schema.json).
A2–A4 implement the measurements; the lead wires dispatch and rendering. This
is a read-only CLI operation, outside `Engine::process_block`. No recipe,
desktop permission or MCP capability is implied.

```text
rizzdaw-cli listen <project.rizz|audio.wav> [--range BAR:BAR] [--track NAME] [--bpm BPM]
rizzdaw-cli listen Drop.rizz --range 25:40 --track Bass
rizzdaw-cli listen Drop.wav --bpm 140 --range 1:16
```

## Input and ordering

* `listen::parse` takes arguments after the verb. Options occur at most once.
  A project supplies its tempo. Resolve a track by exact, unique name in the
  saved snapshot. Default tap: master. Use the native `review` path including
  its revision check (pin the loaded revision internally), refusal of external
  slots, pre-roll and capture limits. Render linearly from sample zero, loops
  disabled; retain the event shoulders described below. Default end: last clip end.
  For `--track`, capture the track after inserts, pan and fader before summing
  into its parent, keeping sidechain sources live. Existing review dry passes
  exclude these effects; the lead needs a processed stem tap. Reject unavailable
  taps rather than silently substituting dry or solo audio.
* WAV: mono or stereo, native rate/scale and validation as `analysis::analyze`;
  `--track` invalid. `--bpm` supplies a 4/4 grid anchored at sample zero, not a
  tempo observation. Without it emit `grid_bpm:null`, empty musical arrays,
  null grid and half-time ratios. Still estimate tempo, key and band histories.
* Range is one-based and inclusive. `a:b` means ticks `[(a-1)*3840,b*3840)`;
  beats 1–4 span 960 ticks each. Use checked i64 math and the constant tempo
  map, rounding each absolute sample position nearest, ties away from zero.
  Require explicit ranges inside the source; never pad a missing bar. Reject
  empty, invalid or over-budget input before allocating output. For whole
  sources include only complete bars and complete beats in their respective
  arrays. `bar` always denotes the original position, even for a slice.
* Success: one UTF-8 JSON object and newline on stdout, exit 0. Failure:
  path/flag-specific diagnostic on stderr, nonzero status, no partial JSON.
  Use the schema's field order, finite f64 values, no timestamps, random IDs,
  unordered reductions or display rounding. Arrays ascend by time. `*_sample`
  means absolute sample frame per channel; `clipped_samples` counts individual
  channel samples. Intervals are half-open. Missing observations are null,
  not a fabricated zero. Check `start_sample < end_sample`, event membership,
  counts, order and beat numbering in code in addition to schema validation.

## A2 · shared frame stream and spectrum

Use `M=(L+R)/2` or the mono sample. At rate F, centre frame i on
`round(i*F/200)` for absolute nonnegative i whose centre lies in the selection.
Take offsets −1024…1023, zero outside selection. Apply periodic Hann
`w[n]=0.5−0.5 cos(2πn/2048)`. Use unscaled forward DFT, one-sided power
`P[k]=c[k]|X[k]|²/(2048 Σw²)` where c=2 except DC and Nyquist (1). Compute
in f64. A bin belongs by centre frequency kF/2048, lower inclusive, upper
exclusive. Sum linear powers first. Band dBFS is `10 log10(max(sum,1e−12))`;
empty bands use that floor except unavailable sub (see A4). This is the dB
of windowed RMS, not a peak.

| Frame field | Hz |
|---|---:|
| `sub_dbfs` | 20–120 |
| `low_mid_dbfs` | 120–500 |
| `mid_dbfs` | 500–2000 |
| `presence_dbfs` | 2000–6000 |
| `air_dbfs` | 6000–20000 |
| `wobble_dbfs` (A1) | **150–2000** |
| `journey_dbfs` (J1–J3) | **200–2000** |

Over positive frequencies through Nyquist, centroid = ΣfP/ΣP, rolloff =
first bin reaching 85% cumulative power. Both null at ΣP ≤ 1e−12. Flux =
`Σ max(0,sqrt(Pnow)−sqrt(Pprev))/Σ sqrt(Pnow)` (zero for silent current,
zero spectrum before first). Summary values are means of defined frames.
For tilt, average power per bin over time, then least-squares fit dB power
against log2(f/100) using one vote per positive-power bin from 100 to 10000 Hz
inclusive. Report slope in dB/octave, null for fewer than two points.

### Rhythm

1. Use a **separate event stream** for onsets, kicks and dips. Same absolute
   centres and Hann, but read real audio on both sides of a range; zero-pad
   only beyond the actual source. Keep public frame spectra and modulation
   selection-local as above. Compute broadband flux on positive bins and
   independently on snare [1500,6000) and kick [35,120) Hz: restrict **both**
   sums in the flux formula to the band's bins. Compare to the preceding
   ungated spectrum, or zero only at source frame zero. **Before** threshold
   and peak picking, zero each band flux whose current band power is below
   1e−6 or below 1% of current positive-bin power. Do not zero the spectrum.

   A peak exceeds its previous value, is ≥ its next value and exceeds
   `median + 3*median_absolute_deviation + 0.05` of the centred ±20 gated
   frames (truncate at source edges, outside neighbours zero). In each
   stream keep a peak iff no other candidate within ±10 frames has higher
   flux or equal flux and earlier time. Compare all candidates, not only
   survivors, so context is bounded. Flag retained broadband hits within
   ±4 frames of a retained snare hit; append unmatched snares as flagged hits.
   Only then emit events whose absolute centres fall in the selection.
   A flux maximum can precede the physical attack by a frame. Assign by
   measured centre, never by snapping to the grid or re-picking at the cut.

   Thus read 35 extra frame centres on each side (4 merge + 10 suppression
   + 20 threshold + 1 previous spectrum), including each full Hann window,
   clipped at real source edges. Budget shoulders before capture; fail if
   unavailable for budget reasons. Never treat a range start as a new attack.
2. Place unit impulses for merged onsets on the 200 Hz clock. Smooth with
   `[1,2,3,2,1]/9`. For each BPM 60.00…200.00 in 0.01 steps, score positive
   lag 12000/BPM by the signal dot product against a linearly interpolated,
   zero-extended delayed copy, divided by total energy. Multiply by
   `1 + 0.05 exp(−0.5 ((BPM−grid_bpm)/2)²)` when a grid exists. Choose
   maximum, lower BPM on ties. Null for fewer than three hits or zero score.
3. Grid alignment = fraction of all onsets within 30 ms (inclusive) of a
   quarter-note beat (960 ticks), measured from the project origin. At
   140 BPM and 44.1 kHz the beat spacing is 18,900 samples; a sixteenth
   note at sample 4,725 is off the beat. Selecting a range does not reset
   the beat grid.
   Half-time = fraction of snare hits within 30 ms of beat 3. No denominator
   → null. Separately set `snare_on_three` per bar for **any** such hit.
   J2/J3 count bars with a hit (≥90%); a single well-placed snare in 16 bars
   can score 1.0 half-time but only 1/16 coverage.

## A3 · two independent modulation readings per beat and bar

Run the following twice, taking frame centres inside each interval. `wobble`
uses `wobble_dbfs`; `journey` uses `journey_dbfs`. Do not infer one from the
other. For **each**, report both raw envelope statistics before detrending:

* `depth_db` = P90 − P10, with quantiles linearly interpolated at `(n−1)p`
  in sorted order. This is A1's robust depth.
* `peak_to_trough_db` = max − min. J1 tests **journey.peak_to_trough_db ≥ 12**.
  For a whole hold, use max and min of the corresponding frame history over
  the hold, never the average of bar spans. Do not threshold percentile depth
  as a substitute. Both depths are zero for constant envelopes.

Subtract the least-squares offset and linear trend from dB versus time. Fit
sine/cosine pairs at trial Hz to these residuals, first projecting each basis
off that same trend. Score = clamp(1 − residual SSE / detrended SSE, 0, 1).
Skip singular fits. Search these cycles/quarter times `grid_bpm/60`:

| division | 1/2 | 1/4 | 1/4T | 1/8 | 1/8T | 1/16 | 1/16T | 1/32 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| multiplier | 0.5 | 1 | 1.5 | 2 | 3 | 4 | 6 | 8 |

Scan ±8% per division in 0.25 percentage point steps, excluding ≥100 Hz;
best score wins, ties by least absolute detuning then table order then lower
frequency. Confidence = winning score; force zero if depth < 1 dB, fewer
than 8 frames, zero variance or no fit. Below 0.3 emit `none` and null rate.
Otherwise return the **measured** trial Hz, not the ideal division Hz. Short
beats, especially half cycles, can be ambiguous; inspect adjacent beats.

J1 uses journey rates at 140 and 150 BPM (1/8T = 7 and 7.5 Hz, ±2%). J2/J3
use the bass stem's journey readings (≥75% of bass bars at programmed rates
within ±3%). Count all complete bass bars scheduled for the drop, including
silent or missing renders. For one programmed rate throughout a bar, require
the bar's `journey` division and measured Hz to match. For a changing pattern
require **every programmed beat** to match its division and Hz; a silent,
missing or `none` reading on a programmed beat fails that bar. Exclude only
explicit score rests from beat comparisons; no programmed beats means a
non-passing bar. Never infer rests from the measured audio. A3's
synthetic acceptance uses `wobble`. Keep both in the same report.

## A4 · low end, level and key

* Per stereo frame use separate L/R transforms below 120 Hz excluding DC.
  Sum powers and real cross-power with the same weights across frames/bins.
  Correlation = `cross/sqrt(LL*RR)` clamped to ±1. Side/mid = RMS ratio
  `sqrt((LL+RR−2cross)/(LL+RR+2cross))`, clamping roundoff-negative powers
  to zero. Null for a zero denominator. For mono duplicate the channel for
  these two fields only. Do not downmix before measuring polarity.
* With no positive bin below 120 Hz (`F ≥ 245760`, e.g. 384 kHz), report
  `sub_dbfs`, both sub ratios, `kicks` and `sidechain_dip_db` as null. At
  supported rates `kicks:[]` means the detector ran but found no hits.
* Detect kicks on the master even for a processed bass tap; WAV uses its own
  kicks. Measure 120–500 Hz linear power on the **selected** event stream.
  At kick index i take mean power over i−10…i−1 (preceding 50 ms) and minimum
  over i…i+12 (through +60 ms), inclusive on the nominal 200 Hz clock, not
  rounded sample differences. `dip_db` = pre dB minus minimum dB (same floor).
  If any required Hann window extends beyond real audio or pre power ≤1e−12,
  keep the kick with null dip. Summary = median of defined dips or null if
  none. J2/J3 require a nonempty list covering the programmed kicks and ≥3 dB
  **per kick**. Missing hits, nulls and empty lists cannot pass. A mixed WAV
  can mask a dip; use the processed stem to test routing.
* Reuse `analysis::analyze` for sample peak, rail count, integrated gated LUFS
  and RMS. Crest = peak dBFS minus RMS dBFS, null for silence. Share the
  mastering estimator (`apps/rizzdaw/src/export/mastering/audio.rs::true_peak`)
  via lead extraction: sample maximum plus normalized 24-tap Hann-sinc at
  ¼, ½, ¾ offsets, zero-extended ends, maximum magnitude across channels,
  20 log10 or null on silence. Always label this **estimate** in dBTP.
* Chroma: local power maxima (strict left, non-strict right) 65–2000 Hz,
  refine bin by parabolic interpolation of three log powers (floor 1e−12,
  offset clamped ±0.5). For blended peaks, use the unrefined bin frequency
  when any other positive, non-Nyquist bin within two bins has strictly
  greater power. This prevents a stronger partial from pulling a weaker
  neighbor across a semitone (C4 to B3 on the 44.1 kHz A-minor fixture;
  [independent measurements](evidence/T-253-review-linux.md)). Keep the same
  peak set and weights. Round `69+12 log2(f/440)` to nearest MIDI pitch,
  accumulate peak magnitude by pitch class over frames. Use K1's rotated
  major/minor profiles and Pearson correlation (Krumhansl, *Cognitive
  Foundations of Musical Pitch*, 1990). Highest wins; ties by ascending
  root from C, then major before minor. Null for flat/empty chroma.

Use master for J2/J3 tempo, snare coverage, sub correlation, loudness,
estimated true peak and clipping. Compare identical ranges and taps across
edits. See [journeys](next-level/acceptance.md) for the full gates.

## Executable red suite

Run from the repository root. `RIZZ_LISTEN_CLI` selects a built binary.
This black-box suite generates its own PCM fixtures, invokes the command,
checks repeated stdout byte-for-byte and tests values independently of any
engine adapter. Missing CLI, unknown verb and missing fields are errors.
The Python standard library suffices. A2–A4 should also port these probes to
their engine modules for diagnosis before CLI wiring.

```sh
rustc --edition 2024 --test apps/rizzdaw-cli/src/listen.rs -o target/listen-tests
target/listen-tests
sed -n '/^```python$/,/^```$/{ /^```/!p; }' docs/listen-design.md | python3 -
```

```python
import json, math, os, random, struct, subprocess, tempfile, unittest, wave
from math import sin, tau

F = 44100  # exactly 18900 samples per beat at 140 BPM; fractional frame hop
CLI = os.environ.get('RIZZ_LISTEN_CLI', 'target/debug/rizzdaw-cli')

def measure(signal, beats=8, grid=True, bars=None):
    with tempfile.TemporaryDirectory() as folder:
        path = os.path.join(folder, 'test.wav')
        pcm = bytearray()
        for i in range(beats * 18900):
            pair = signal(i / F, i / 18900)
            if not isinstance(pair, tuple):
                pair = pair, pair
            pcm.extend(struct.pack('<hh', *(round(32767*x) for x in pair)))
        with wave.open(path, 'wb') as out:
            out.setparams((2, 2, F, 0, 'NONE', ''))
            out.writeframes(pcm)
        cmd = [CLI, 'listen', path] + (['--bpm', '140'] if grid else [])
        if bars is not None:
            cmd.extend(['--range', bars])
        raw = subprocess.check_output(cmd)
        if raw != subprocess.check_output(cmd):
            raise AssertionError('listen is nondeterministic')
        return json.loads(raw)

class A2(unittest.TestCase):
    def test_centroid_and_unguided_grid(self):
        d = measure(lambda t,b: .4*sin(tau*1000*t), grid=False)
        self.assertAlmostEqual(d['summary']['centroid_hz'], 1000, delta=20)
        self.assertIsNone(d['grid_bpm'])
        self.assertEqual((d['per_bar'], d['per_beat']), ([], []))
        self.assertEqual([x['at_sample'] for x in d['frames']],
                         [(i*F+100)//200 for i in range(686)])

    def test_pink(self):
        # Equal variance per octave by independent held-noise layers.
        rng = random.Random(219)
        layers = [0.0]*14
        def pink(t,b):
            i = round(t*F)
            for j in range(len(layers)):
                if i % (1 << j): break
                layers[j] = rng.uniform(-.06, .06)
            return sum(layers)
        d = measure(pink, 32)
        self.assertAlmostEqual(d['summary']['tilt_db_per_octave'], -3, delta=.5)

    def test_unbiased_tempo(self):
        clicks = measure(lambda t,b: .6 if b%1 < .003 else 0, 32, False)
        self.assertAlmostEqual(clicks['summary']['tempo_bpm'], 140, delta=.5)

    def test_snare_placement(self):
        for hits, expected in [({2}, 1), ({1,3}, 0)]:
            def snare(t,b):
                return .5*sin(tau*3200*t) if int(b)%4 in hits and b%1 < .08 else 0
            d = measure(snare, 16)
            self.assertAlmostEqual(d['summary']['half_time_ratio'], expected, delta=.1)
            self.assertEqual([r['snare_on_three'] for r in d['per_bar']], [bool(expected)]*4)

def filtered_saw(pattern):
    y = 0
    def sample(t,b):
        nonlocal y
        cycles = pattern[int(b)%len(pattern)]
        cutoff = 450 * 2**(2*sin(tau*cycles*(b%1)))
        y += (1-math.exp(-tau*cutoff/F))*((55*t)%1-.5-y)
        return y
    return sample

class A3(unittest.TestCase):
    def test_triplet(self):
        d = measure(filtered_saw([3]), 12)
        for band in ('wobble','journey'):
            r = d['per_bar'][1][band]
            self.assertEqual(r['division'], '1/8T')
            self.assertGreaterEqual(r['confidence_ratio'], .8)
            self.assertAlmostEqual(r['rate_hz'], 7, delta=.14)

    def test_pattern(self):
        d = measure(filtered_saw([1,2,3,4]), 12)
        self.assertEqual([x['wobble']['division'] for x in d['per_beat'][4:8]],
                         ['1/4','1/8','1/8T','1/16'])

    def test_flat(self):
        r = measure(filtered_saw([0]), 12)['per_bar'][1]['wobble']
        self.assertEqual(r['division'], 'none')
        self.assertLess(r['confidence_ratio'], .3)

    def test_depth_and_band_separation(self):
        # Independent analytic depth: a sinusoid in dB with ±10 dB excursions.
        d = measure(lambda t,b: .2*sin(tau*800*t)*10**(.5*sin(tau*b)), 12)
        for band in ('wobble', 'journey'):
            r = d['per_bar'][1][band]
            self.assertAlmostEqual(r['depth_db'], 20*math.cos(math.pi/10), delta=1.5)
            self.assertAlmostEqual(r['peak_to_trough_db'], 20, delta=1.5)
            self.assertGreater(r['peak_to_trough_db'], r['depth_db']+.4)
        x = measure(lambda t,b: .4*sin(tau*172*t))['frames'][100]
        self.assertGreater(x['wobble_dbfs'], x['journey_dbfs']+10)

def pump(offset, stop=12):
    def signal(t,b):
        age = ((b-offset)%1)*60/140 if offset <= b < stop else 1
        kick = .45*sin(tau*62*age)*sin(math.pi*age/.05)**2 if age < .05 else 0
        fade = sin(math.pi*.5*min(1,t/.1))**2
        return kick + fade*.35*sin(tau*320*t)*(10**(-6/20) if age < .1 else 1)
    return signal

class A4(unittest.TestCase):
    def test_polarity_and_crest(self):
        for sign in (-1,1):
            def sub(t,b):
                x = .5*sin(tau*70*t)
                return x, sign*x
            s = measure(sub)['summary']
            self.assertAlmostEqual(s['sub_correlation_ratio'], sign, delta=1e-6)
            self.assertAlmostEqual(s['crest_db'], 3.01, delta=.05)

    def test_duck(self):
        d = measure(pump(.5))
        self.assertEqual(len(d['kicks']), 8)
        for i,k in enumerate(d['kicks']):
            self.assertAlmostEqual(k['at_sample'], (i+.5)*18900, delta=F*.005)
            self.assertAlmostEqual(k['dip_db'], 6, delta=.5)
        self.assertAlmostEqual(d['summary']['sidechain_dip_db'], 6, delta=.5)

    def test_kick_shoulders(self):
        # Downbeat needs pre-roll; a late hit needs the following bar.
        # Leave the next downbeat empty so its early flux cannot cross the cut.
        for offset,stop in ((0,8), (.95,12)):
            full = measure(pump(offset,stop), 12)['kicks']
            self.assertEqual(len(full), stop)
            cut = measure(pump(offset,stop), 12, bars='2:2')['kicks']
            self.assertEqual(cut, [k for k in full if 75600 <= k['at_sample'] < 151200])
            self.assertEqual(len(cut), 4)
            for i,k in enumerate(cut):
                self.assertAlmostEqual(k['at_sample'], (4+i+offset)*18900, delta=F*.005)
                self.assertAlmostEqual(k['dip_db'], 6, delta=.5)
            self.assertIsNone(full[0 if offset == 0 else -1]['dip_db'])

    def test_keys(self):
        for notes,key in [((60,64,67),'C major'), ((57,60,64),'A minor')]:
            def chord(t,b):
                return sum(a*sin(tau*440*2**((n-69)/12)*t)
                           for n,a in zip(notes,(.35,.2,.2)))
            self.assertEqual(measure(chord)['summary']['key'], key)

unittest.main()
```
