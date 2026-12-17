# T-213 · Portable math experiment · Linux · 2026-12-16

**Keep the production renderer and reference hashes.** On Linux both portable
modes produced identical samples on the measured material. Both missed the
8× offline target and the <3% added-time criterion. Measuring a render does
not establish a callback budget. Windows comparison is pending.

## Reproduction

Use the isolated [experiment](https://github.com/mojomast/rizzdaw/tree/bb4a8f88d9790b8dad9bae82f147be0182dc1583)
at `bb4a8f88d9790b8dad9bae82f147be0182dc1583` (tree `857383cda002a5a8b14508fbc2ebc5cb5a5d4a64`).
Its control uses the `a505d58a` renderer. Only disposable exports substitute
137 calls in 45 files. The [draft](https://github.com/mojomast/rizzdaw/blob/bb4a8f88d9790b8dad9bae82f147be0182dc1583/docs/changes/CR-draft-T-213.md)
describes the substitutions, independent vectors and proposed Q8 sequencing.

```sh
cargo clippy --locked -p rizz-dsp --all-targets --features q4-soft -- -D warnings
python3 -B tools/test_q4_probe.py -v
python3 -B tools/q4_probe.py ../q4-linux
```

All three passed. `nl1-q4-bb4a8f88d9` used rustc 1.100.1, commit
`20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`, x86_64 GNU, release debug=0.
The CLI normal/build graphs show no `libm` for native, `libm` 0.2.16
`arch,default` for arch and additionally `force-soft-floats` for soft.
Selected environment options and graph logs do not capture every Cargo
configuration. Both release vector suites passed (23 scalar pairs plus
boundary cases), as did three negative controls. The clean-room check
scanned 2,272 files.

## Showcase audio

Each mode was bit-identical across 512, 64 and 4096 frames at 48 kHz stereo
Float32. The audit rechecked all 27 frame counts and diagnostics, the nine
retained 512-frame-block WAVs and their difference records. Arch and soft
matched in all 35,302,400 channel samples. No clipping or nonfinite samples.
Differences below compare native to either experimental mode. Positions are
zero-based and the maximum is absolute linear amplitude.

| Project | Stereo frames | Different samples | Maximum | First frame/channel |
|---|---:|---:|---:|---:|
| Gravity | 5,440,000 | 6,096,291 | 1.616776e-6 | 131/0 |
| Neon Cathedral | 6,451,200 | 9,403,255 | 2.130866e-6 | 128/0 |
| Paper Lanterns | 5,760,000 | 8,442,140 | 2.078712e-6 | 7,839/0 |

| Project | Native data SHA-256 | Arch and soft data SHA-256 |
|---|---|---|
| Gravity | `150f64dd2cd50dd00b4888f1db5fd92fdc68db04b57d6f4d3c70a9fbfb9aa4df` | `f622e32f9098bbcb30136f4717c2d99f75811ddf395bb35c9c221d5560eb341d` |
| Neon Cathedral | `a0504743f4079da877e78de13ca88055a46cd2f0ab6d7970a7c24b754ea982d3` | `d6d4f11d04bab4a06b6c78c7b9a9b2737aa7162655781ecb55b39feaecd655f6` |
| Paper Lanterns | `2be23be74eeba224db878515d8d2797ec2036425b813aa7ad276f964d2477d1e` | `a980681589260bbec753b16dadd3f7af76b16f2405dd0238bb7405a4412753bb` |

## R-PERF-01

Two batches of three measurements per mode, in forward then reverse mode
order. Added time uses median elapsed seconds versus control. The control
itself varied substantially and missed 8× in this completed capture.

| Mode | Six measured speeds (×) | Median × | Added time |
|---|---|---:|---:|
| Native | 5.665, 5.292, 5.356, 8.263, 7.946, 8.869 | 6.8055 | — |
| Arch | 2.792, 3.474, 3.119, 4.195, 4.309, 4.706 | 3.8345 | 74.05% |
| Soft | 3.298, 2.855, 2.688, 3.914, 4.413, 4.500 | 3.6060 | 84.80% |

Native BLAKE3: `4baa4602e3357264c1a3e102813f6dbe608ee04a4877cc0739376fd37a8297b8`.
Arch and soft: `b9f13dd38e3abafc2d233f6f7dfa6778285a81cf68af3b77ebc88de45ba96246`.
Earlier `c6b93dd0` measured 9.1935×, 4.7635× (+93.00%) and 4.7305× (+94.34%)
respectively. A Python argument type error stopped that attempt before the
showcase launches. `c66ecd2e` failed a binary64 vector. Neither constitutes
a complete capture.

Retained SHA-256:

- `sites.json`: `a9c08719817a11f2850a29d98fb5e01b348f63bdeef39334f6bbb38e29b53cf9`
- `performance.json`: `9ed15d99de4c1957db8beb940862a687fafe30a3127c4b3682a47719db5e55f2`
- `complete.json`: `cca1b5e59085a05d3ea713763aaa7183093fc8dfd38e0ac418b67d849e01d01f`

## Windows reported rows · `bb4a8f88` · 2026-12-16

The [18 native-host measurements](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7780181452)
all satisfy `abs(16 / elapsed_s - realtime_x) < 0.001`. Each triplet uses
the same 256-frame benchmark. The three showcase block sizes belong to a
different step. The second pass was faster for every mode. Use all six
measurements, with the cost ratio computed from elapsed medians.

| Mode | Forward median s | Reverse median s | Overall median s | Median × | Added time |
|---|---:|---:|---:|---:|---:|
| Native | 5.151827 | 1.916785 | 3.3613485 | 5.630 | — |
| Arch | 7.458320 | 2.897082 | 3.7502755 | 4.387 | 11.57% |
| Soft | 6.468968 | 2.877691 | 3.8397810 | 4.401 | 14.23% |

Reparsed all six archived Linux portable WAVs. The reported Windows data
hashes match both Linux modes for Gravity and Neon Cathedral. For Paper
Lanterns the reported Windows hash for both modes is
`78233490660a9f30fc82c3ba4aca3c8334e2fe5d86b9c97a2e7e63cbab21889f`,
different from the Linux `a9806815…` above. [Requested the original MSVC
capture](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7780236719)
to check project identity and localize the discrepancy. Receipt SHA-256
`ab9fa59b55712fd65bac1e3df8cf48f1696b0001f7d8a13a7bf1c3ee793d317c`.

### Paper Lanterns input isolation

The pinned `df1138e6086970f08d5e6d0d6720a3231d2ad3cb5ad4e5a9c13c30ea423136be`
project distinguishes this song from both matching controls. Counting
placements without `org.rizzdaw.pattern` gives 857/857 at 48 kHz in Gravity
and 334/334 in Neon Cathedral. For Paper Lanterns all 36 such placements
use other rates: 15 at 22,050 Hz, six at 18,000, seven at 16,200 and eight
at 19,200. The first piano placement starts at tick zero (`Felt 01.wav`).

The 25 original files are mono PCM16, 11,418,103 input frames total. At
48 kHz the sum of the individually rounded-up lengths is 35,367,624 frames.
The experiment's substitutions cover `rizz-dsp` and `rizz-engine`. Sample
rate conversion in `rizz-media` uses a separate sinc implementation. Compare
file, decoded PCM and resampled PCM digests before attributing any drift to
the conversion stage.

Linux ran the [media-only diagnostic](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7780936458)
inside a disposable `bb4a8f88` export. The release test and strict lint
passed. All 25 input BLAKE3 hashes matched the project. A separate reader
verified each WAV header and calculated the converted length from its rate.

```sh
export CARGO_PROFILE_RELEASE_DEBUG=0
cargo test --locked --release -p rizz-media --test q4_media -- --nocapture --test-threads=1
cargo clippy --locked --release -p rizz-media --test q4_media -- -D warnings
```

| Input Hz | Files | Native frames | Converted frames |
|---:|---:|---:|---:|
| 8,000 | 16 | 2,081,027 | 12,486,162 |
| 16,200 | 2 | 1,512,128 | 4,480,380 |
| 18,000 | 2 | 1,440,128 | 3,840,342 |
| 19,200 | 2 | 2,048,128 | 5,120,320 |
| 22,050 | 3 | 4,336,692 | 9,440,420 |

For `Felt 01.wav` the BLAKE3 of mono little-endian f32 samples was
`bd40463f8858401a2e3c592383e663d65a7b5424df075a8621c574f434c17eb4`
at 22,050 Hz and `4583093d32259b22398f1c44fb65497c635dcc26aa8af352bd746206dd9cb440`
at 48 kHz. Compare Windows rows by filename at both boundaries.
Log SHA-256 `63e0daff86d605cf6e36c06cf80619b7a80b76ed73d70458c13dc72cd0e883a8`;
audit `c2350aa123963d4d99093b69ace5b1f14e2d6151159b612e52cf43cfed029b7d`.

Compared all 25 [Windows rows](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7784409449)
by filename with the pinned Linux capture. The source BLAKE3, frame counts
and decoded mono f32 hashes match for **25/25**. Converted 48 kHz hashes
match for **0/25**, across all five rates above. For example, Windows
`Felt 01.wav` converts to `4fc72551754cbee762730ae10dc379b4425980ceeb64561359c67302a30c7bf6`.
The first observed divergence is in rate conversion before the mix. These
hashes cannot distinguish sinc coefficients from arithmetic in the sample
loop or rule out further differences downstream. The full WAV comparison
and elapsed-cost decision remain open.

Archived comment body SHA-256 `b19c653cef7da7ef86f67174e92120ff65d2386f7984541af16440b738f98d6c`;
row comparison `c9a33dfbdfd78ebb67bfcb86ef7021c8ad5a43e79944abb87419331c6d800090`.
The Windows report contains verbatim media rows and a test summary. This
comparison used those rows; the native test log has not been audited.

### Coefficients and accumulation · `bb4a8f88` · 2026-12-16

The [second media probe](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7786103134)
uses the locked rubato 5.1.0 interpolators directly. It compares a 256×256
Blackman-Harris² table with the scalar implementation and measures 256 dot
products with independent dyadic taps, then another 256 using the table.
On Linux all five source rates select AVX and produce the same table as
scalar. Cutoff bits `3f72722d`, table BLAKE3
`fc55b255adf297c1874627fc0c0f0d958366e5c788ee26ce1822b4270abec3d5`.

Fixed-tap dot products differ between scalar and AVX on this host:
`117293056db22fe4521536f3c4edf5225bfd0009b3c29eca16fd87cd7d685b0f`
versus `f623880fbff1d1be90baf2a2a0a82fbe8d007c80e37e7d845af442c06adb12cc`.
This is a local arithmetic control. Compare like implementations on both
hosts before attributing any inter-host drift to a particular backend.

`cargo test --locked --release -p rizz-media --test q4_sinc -- --nocapture --test-threads=1`
passed 1/1. `cargo clippy --locked --release -p rizz-media --test q4_sinc -- -D warnings`
passed. Log SHA-256 `dd5d8ad56110b7e60905d1a5e688654a50444cefa96a701f6415504c89d07dc2`;
audit `a0f54e076bcf55b65ad8c56ac400cffda5cafbc5bf9d11ee4ee8b6d45666a21a`.

### Windows capture independently compared · `bb4a8f88`

Received the [MSVC capture](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7788575033),
391,973,744 bytes, SHA-256 `8ed0df77e67192e7bf63cf867f1aa15e9e5e3d486893483665318ffd26cb754c`.
Validated 106 members and rechecked their hashes after staging. At the
experimental pin, `python3 -B tools/q4_probe.py <linux> --compare <q4-win>`
verified compiler revision, options, feature graphs, vectors, raw timing
rows, projects and WAV statistics. The comparison exited 1 for Paper Lanterns
in both portable modes. Differing channel samples:

| Project | Native | Arch | Soft |
|---|---:|---:|---:|
| Gravity | 4,738,418 | 0 | 0 |
| Neon Cathedral | 7,150,068 | 0 | 0 |
| Paper Lanterns | 6,588,356 | 6,323,942 | 6,323,942 |

In both portable modes, Paper Lanterns first differs at frame 7,855,
channel 0 (Linux/Windows f32 bits 679664904/679664905), maximum absolute
delta 1.7881393432617188e−7. Both hosts also exceed the elapsed-cost limit.
The raw comparison confirms the mismatch but does not distinguish sinc
table generation from accumulation or rule out additional downstream drift.
Comparison log SHA-256 `dbbfe3fd7cbbea63f7705742f8512d7fe72689c6c2dcf164834ad4b648116aca`.

### Sinc generation isolated · `bb4a8f88` · 2026-12-17

The [Windows rows](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7790619984)
have the same inputs, cutoff and AVX selection. The scalar fixed-tap and AVX
fixed-tap results each match their Linux counterpart. Only the table and the
two outputs using generated taps differ. Windows table BLAKE3
`54e35c8c4c04e9df34acb73d5577a058a0f348007089d5365802a76783219108`.
This confirms one source of drift before DSP. Comparison SHA-256
`94175b11b08667b3576d3f07575b0ff4947acd2b2ebae0af881a8cc142ad7e25`.

The [isolated installer and tests](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7790843963)
verify the locked crate archives and copy them only into disposable Git
exports. Rubato's f32 sinc sine and windowfunctions' four f64 cosine terms
use pinned libm 0.2.16. For each of `arch` and `soft`, run
`python3 -B q4_coefficients.py export MODE OUT` at the pin, then in
`OUT/snapshot` with `CARGO_PROFILE_RELEASE_DEBUG=0` run
`cargo test --offline --locked --release -p rizz-media --test q4_sinc --test q4_media -- --nocapture --test-threads=1`.
Both Linux modes passed 2/2 and agree on the table and all 25 conversions.
Table BLAKE3 `12d95baa462b645423ae876f77c353b2e016631136b2368c65cab1d8a01bf32e`;
media rows SHA-256 `8a022ae1fab1b59b2d918e6b93d951fa62ffad71ad7aab11ac1ec2ec5424679d`;
audit `84ca832c159b421ac4a9ba3b52bd23fc9846f542d8777982333b535843cf7e95`.
Source bytes and native-rate PCM match the Linux controls but **all 25**
converted hashes change. Production activation, Q8 and render-reference
replacement remain separate owner decisions.

### Full Linux coefficient experiment · `bb4a8f88`

`python3 -B q4_coefficients.py probe OUT` initially stopped before any
measurements: the compiler cache socket path exceeded `SUN_LEN`. The
uncached retry completed both vector suites, 18 timings and 27 showcase
renders (512, 64 and 4,096 frames). Reparsed all nine archived WAVs, feature
graphs and benchmark rows. All three native payloads and both portable modes
of Gravity and Neon Cathedral match the earlier Linux capture exactly.

Only portable Paper Lanterns changed: 6,358,389 channel samples per mode
versus earlier Linux portable math. The first change is at frame 7,855,
channel 0, maximum absolute delta 1.7881393432617188e−7. Arch and soft now
both yield PCM SHA-256 `9c4e8b26b4a9cb73d60018248c6e19e6c879c7783124022113c51ada63d87af6`.
These are within-host comparisons. They do not establish Windows equality.

| Mode | Median seconds | Median × | Added elapsed |
|---|---:|---:|---:|
| Native | 1.7425215 | 9.1830 | — |
| Arch | 3.3870040 | 4.7240 | +94.37% |
| Soft | 3.4506555 | 4.6365 | +98.03% |

All performance fixture fingerprints match the corresponding prior modes.
The overhead is for the entire portable intervention, not the table alone.
Both modes fail the 3% cost threshold. Audit SHA-256
`b801c813ddfa448bda334e45a2cc47c72bfa826b6ba8717a3fb9af9ec4f9c4c7`.

## Linux compressor attribution · `bb4a8f88` · 2026-12-16

In a disposable export with the same 137 substitutions, restore just the
compressor detector `level.log10()` and/or output gain conversion
`10f32.powf((self.gain_db + makeup) / 20.0)`. Other uses of `db_to_lin`
stay portable. This isolates two per-sample calls on R-PERF-01.

Ten balanced passes, five builds per pass, three timings per build. Every
build occupied each position twice and every directed pair of neighbors
occurred twice. Rechecked all 150 timing rows against the raw logs, verified
the 16-second throughput relation and all eight paired contrasts for both
elapsed and CPU time. All five audio fingerprints were stable and distinct.

| Build | Median seconds | Median × |
|---|---:|---:|
| Native | 1.693969 | 9.4450 |
| Portable arch | 3.310056 | 4.8340 |
| Portable arch, native detector only | 3.308744 | 4.8355 |
| Portable arch, native gain conversion only | 2.047902 | 7.8130 |
| Portable arch, both restored | 1.706173 | 9.3780 |

Within each pass, subtract medians of three elapsed times. Report the median
of those ten differences. Full arch cost +1.634333 s over native. Restoring
gain conversion saved 1.287139 s with the portable detector, or 1.613099 s
with the native detector, positive in 10/10 passes each. Restoring just the
detector with portable gain saved 0.006359 s (5/10 positive). The interaction
is −0.327871 s, so single-site costs cannot simply be added. Restoring both
saved 1.607785 s wall time and 1.587053 s batch CPU per render (including
launch, load and verification). The paired elapsed residual was +0.019826 s.

The gain conversion is the primary cost on this workload. The fast hybrid
has different output bytes and no proof of cross-host identity. Production
adoption still requires a separate decision. `nl1-q4-sites-bb4a8f88d9`
summary SHA-256 `9a0b977b27cca818b7d9f22dacb776cdb0ff0c354e01014f54683474a4d91aa4`.
