# WSP2 · 5f112d239 · HISTORICAL EVIDENCE ONLY

**FAIL — Forge integrity.** See [current acceptance](wsp2-qualification-d39538b44.md). Stretch changed retained backing and made Save fail even with Forge disabled. Audio paste into disabled direct MIDI also blocked Save. Muted MIDI conversion produced signal with −∞ still displayed. The initial dispatch table below describes entry conditions; the following closeout supersedes its pending statuses.

### RE1 independent closeout

[Build](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7965576606) · [engine](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7965579570) · [Rune](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7965582523) · [corrected T0](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7965633467). Clean exact parent/tree pre/post. Rust 1.100.1 locked. SHA-256 and bytes:

| Program | SHA-256 | Bytes |
|---|---|---:|
| Studio | `1bfeee207700740ac5d09abcbdc3347dc7d095487374d6b818560570dadf9e24` | 97966592 |
| rune_delivery | `d570bdd5f5e4e9213df887af7ec5c9123a72efe3ee4b33c64596936b93d3284e` | 14926704 |
| CLI | `561a5f8524a78eb6603596d13ff4b66fc3aaed61e6a569cf81fd67486e9578ab` | 74623776 |
| Rune lib test | `c2e17aeab051de47193bcb501add7e5e46ad4cdab07c7334437cc9538f88b68e` | 27352264 |
| Studio test | `cb8dd570d9023c0334dbc193b5076aa023e218b8181056047d073c0a9b4480df` | unreported |

PASS: routing 11, RT 19, meter 1, exact Forge pair 2. S3 zero parity tests void. T0 `notes::midi_parity::actual_cli_apply_396_notes_round_trip` 1/1, 954 filtered, 2.37 s, same CLI hash confirmed. Closed. [Genuine Studio](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7966913766): velocity +10 undo/redo, pitch cold reopen, independent Collect, tone −1 dB persisted and meter response, keyboard audition/release. Tidemarks repeat-checked 215040 ticks, 6720000 frames at 48 kHz, no silent stems or above-full-scale samples. No separate successor Tidemarks edit digest supplied. [Editor](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7967076766) 63 passed, 1 ignored; controls 3/3. Null PCM does not qualify human listening.

[Independent negative control](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7967110168) `fb3da12f6` locked release lib `c471d9b1b228dafc634c1d6ee124577cf80ede16d9a202d485aac3364fb2d153`: both earlier gain guards failed as expected, then passed on `5f112d239`. These cases did not test assignment, audio paste or Stretch.

### Callback reliability · BLOCKED

[T2–6](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7965636534) · [T7–8](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7965639414) · [measurements](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7966913766) · [bursts](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7967076766). Each open 128 warmups then 4096 loop and 4096 scripted at 48 kHz. 23 opens, 188416 measured; overlapping edge slices excluded. Microseconds p50/p95/p99/max; dash = unavailable in summary. Five-repeat ranges are extrema across per-repeat quantiles.

| Series | Loop | Scripted | Strict misses L+S | Max consecutive in series |
|---|---|---|---|---|
| A64 | 42/71/78/209 | 45/67/86/210 | 0+0 | 1 (A) |
| A128 | 88/142/162/340 | 89/131/195/271 | 0+0 | |
| A256 | 171/286/361/623 | 178/287/337/7937 | 0+1 | |
| A512 | 342/566/656/5351 | 353/706/774/10687 | 0+1 | |
| B64 | 46/142/403/1519 | 46/93/166/4189 | 2+1 | 2 (B) |
| B128 | 95/234/738/10323 | 104/296/662/4112 | 7+8 | |
| B256 | 175/–/–/– | – (both phases ≤680) | 0+0 | |
| B512 | 339/562/624/1339 | 352/700/718/10350 | 0+0 | |
| Ordinary 256 ×5 | 170–176/285–343/316–663/603–11950 | 177–178/285–296/341–391/708–10284 | 10+1 | 1 |
| Probed 256 ×5 | 174–176/287–307/325–448/452–8248 | – | 2+0 | 1 |
| Load 256 ×5 | 168–260/284–475/310–589/550–6818 | 177–180/285–376/324–476/– | 1+0 | 1 |

Status reportedly matched A/B and ordinary strict counts. Earlier 0c8c38715 A512 had three strict vs two status events; distinct timing boundaries plausibly explain the marginal miss. Neither instrument measures hardware underruns. Ordinary repeat 4 loop eight misses clustered, not consecutive. Probed loop repeats 4/5 wall 8.25/7.53 ms, CPU 8.43/8.06 ms vs 5.333 ms budget, runqueue 0/25.5 µs and slices 0/1. All pairs present but CPU advanced only 861–900/4096 per phase. Wider bracket and accounting granularity preclude DSP attribution or dismissing execution risk. External burn on 4/8 CPUs increased some tails but fewer misses cannot establish improvement or bound lock waits.

PASS in scope: zero guarded allocation/reallocation/deallocation calls, 32 acknowledged swaps and 32 collector drops per open (736 total each), zero retained before drop and after shutdown. Fixture teardown ranges in ms A 1.63–3.52, B 1.30–4.59, ordinary 1.41–4.96, probed 2.42–6.50, load 0.57–5.10. No backlog high-water or worker-exit bound. Nominal 50 ms VmRSS samples 140/149/186/198/192, ~2.5–3 MB startup to ~52–62 MB plateau, ±5–8 MB, no reported monotonic growth across five opens. T7 host observation is not sustained-open idle RSS; no per-swap attribution. No pooled reliability verdict.

### Additional predecessor-only receipts

[RE2](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7965792728) genuine `0c8c38715` Studio `7d91c77bce75f40b8409eab88070f5afffa62acef32d951f31443b092a3a7a98` (98010496 B). Strict recovery/delivery provenance supplied. Mounted Grains 11 tests, 15 passes incl repeats, median visible cue 77.258 ms, release ~452–456 ms, stale/retire ages ~124/506 ms. Genuine headless Strings 54000 and Grains 99840 stereo frames, active, no clipping or invalid samples. Mounted routing/send/Strings 34/34. Northbound 127 and 512 debug/release exact, 2972903 frames, file SHA-256 `0235dcffa297151fdb61484796f31debf254bb49f5415fb835a93e7fe9a3c46b`. No physical onset measurement.

[Windows](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7966668983) · [supplement](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7967011933): reported WW09 18 steps, WW15 tone Collect, mute, Nova insert/editor/bypass/persistence/render, Surge XT editor and persistence, automation render difference 99.8% samples (max 0.236). Earlier filenames now contain WW17 hashes; still require fresh stage linkage and actual scale transitions, solo comparison, full installed auxiliary coverage and transport pixel/counter check. Local demo card reported. No independent confirmation of collected Tidemarks or owner acceptance.

22 Dec 2026. The build input is the exact triple below, even when the [integration ledger](wsp2-integration.md) advances. [Promotion plan](wsp2-promotion.md) · [owner card](wsp2-owner-session.md) · [historical matrix](wsp2-qualification-0c8c38715.md).

| Identity | Git object |
|---|---|
| Engineering commit | `5f112d23989dd2a5debfb36c401b1d9377354acf` |
| Tree | `920804d2d8557e17540dcf5aa2de69c8c955a212` |
| Parent | `a61bd185d96affdae918683a8de121e5d209759d` |

## Finite acceptance matrix

Rows concern this candidate unless explicitly historical. [Linux assignments](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7965354741) · [Windows assignment](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7965354711). Dispatch is not admission. Preserve prior binaries, raw traces, media and checkouts locally. For every stage verify clean tracked files and exact `git rev-parse HEAD HEAD^{tree} HEAD^` in actual cwd before and after, Rust 1.100.1, locked builds, feature pair, SHA-256 and bytes of the selected Cargo artifact before reuse. Require nonzero test discovery and `profile.test=false` for genuine programs.

| Gate | Owner | Result | Exit condition |
|---|---|---|---|
| A. Source reconciliation | Astra | PASS within [inventory boundaries](wsp2-deliveries.md) | Owner reservations stay isolated. |
| B. Local targeted controls | Astra | PASS within scope below | Separate direct rustc controls, no release credit. |
| B. Independent build, compensation, editor and persistence | RE1 | NOT RUN | Exact 11 routing tests incl active-plan identity, RT safety, key meter, retained and direct Forge regression tests, prior affected suites, save/reopen, fault injection, MIDI parity, paired Tidemarks, genuine edit and undo/redo. |
| B. Timing, retirement and memory | RE1 | BLOCKED on measurement | [Run sheet](rw26-callback.md), complete per-phase traces, two sweeps and two separate five-repeat series. Reconcile actual misses, CPU attribution limits, sustained RSS, contention and teardown. |
| B. Interrupted recovery, Grains and Northbound | RE2 | NOT RUN | [Strict driver](rw25-journey/README.md), fresh live PID/window through reopened PCM24 delivery; device onset, gate, UI cue/meter, cancellation/retrigger, print/reopen/export; same-source debug vs release at 127/512. |
| C. Native Studio | Windows Integrator | NOT RUN | Hash non-test Studio/delivery/CLI. Real endpoint + microphone take at operator moment, playback/reopen, approved [VST3](installed-vst3.md) width/taps/PDC/state/editor/automation/retirement, native instruments and timeline, Mixer, UIA, keyboard, floats, DPI transitions, recovery, relocation and export. |
| C. Installed CLAP and physical MIDI | Windows Integrator | DEFERRED WITH REASON | Unavailable locally; no installed or hardware credit. |
| D. Kyle supervised first play | Windows Integrator + Kyle | BLOCKED pending card | Earlier `0c8c38715` permitted with limitations below. Require tested local launch on a fresh collected copy, approved audible output and editable blank Forge, note/undo/redo/save/cold reopen. No dependency on packaging. |
| E. Monitored musician acceptance | Kyle | NOT RUN | Actual listening and music-making on the identified build. No score inferred from telemetry. |
| F. Baba Round 10 | Kyle / Baba | BLOCKED | Explicit dispatch after qualification. |
| G. Main integration | Astra / Kyle | BLOCKED | Exact-source cross-platform gates, repository checks and acceptance, review and owner authorization. |
| H. Distribution | Kyle | BLOCKED | Separate licensing, notices, version, packaging, platform and publication approvals. |

### Correction evidence

[RE1 admitted](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7965406384) the successor in a separate clean checkout; results pending. The hash-checked local Rune test binary below also ran `controller::{arrange::tests,tests,notes::tests,collect::tests,forge::tests,recovery::tests}` as a serial filter union: **89 passed, 0 failed, 0 ignored**, 391 filtered out. Includes the exact pair; do not add twice.

- On `0c8c38715` missing keyed inserts lost a 0.25 program marker at frame 157 after swap at 128. [RE1](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7965006189) confirmed `e5eb627e9` 9/11 and `d3f61fcde` 11/11 plus 19 RT and 1 meter pass; correction routing binary `676447c0436511db91d96723419d6a216d09fc835e54b75a08dba1f703d8ef9a`, 59,375,920 B. Negative executable overwritten before hashing, transcript only. Two absent processors can own compatible delays; unequal availability cannot supply an instance. Preserve matched owner, arrival, length, signature and latency; detector source/tap/delay changes still reset detector history.
- On `0c8c38715` the controller accepted gain, fades, move, duplicate or deletion of a retained wrapper, after which serialization failed. Gain/fade also failed Collect. Undo restored saveability. Direct live MIDI accepted −∞ gain or fade with identical stereo export, left peak 0.039167687. Controller probes `56e73b312fad55c2bc5831040022b100359d6705e9af79bb86e7b544bf733929` and `b3278e4b610e9706983b233ed5ac21bd7e48b5c3e5c89686df0489f35f8ea8cb`. Bounce/print in this fixture refused an active rack: no invalid print established.
- `fb3da12f6` two expected assertion failures (101; `2d53d0b0e182b0f11c644fc0a0e5e22a1de2afa19b6889d4859a1a314bf3808b`); `a61bd185d` two passes (`7a3f0b1bd0f510bdb6a9bab95e8d74ae1642c64469c0bbf345f8204fb62dfce5`). Check retained scores in memory before host transition including disabled slots, reject direct clip levels before history. No disk re-verification in callback. Check large retained sessions for UI cost; media availability still requires normal save and relocation validation.
- `5f112d239`: guarded direct rustc, edition 2024, debuginfo 0, reused local Cargo fingerprint dependencies. Recompiled engine + `--test` routing target 11/11 (`16b23e967601967f264eb4534568da90bb510c7c4c1018fffd7308cd50be437d`); both-feature Rune lib `--test` against cached dependencies (`0cff2eeafb31aa7484f8835b85480b91395a7ddd075a0645d49633ade43fa02a`), exact `controller::notes::tests::{live_forge_rejects_inaudible_clip_gain_and_fades,tempo_cannot_invalidate_a_verified_retained_forge_print}` 2/2. These are isolated checks; cached Rune dependencies do not prove a fully rebuilt graph. `python3 -B docs/rune/rw25-journey/test_re2.py -v` 6/6; changed Rust files from `ad7440cb2` pass `rustfmt --edition 2024 --config skip_children=true --check`. Full Windows PowerShell gate outstanding.

## Predecessor only · 0c8c38715

[Windows P5/P6/P10](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7965481207): reported HDMI loopback RMS 0.00057 Forge keyboard audition, 0.00094 printed Strings, 0.00162 Grains, 0.002 Tidemarks vs ~0.00003 floor. Note edit/save, Strings print/restore, Grains prepare/edit/print/save and a 96,000-frame stereo 48 kHz float CLI Strings render reported. UIA reached 62 project descendants including transport actions and a tempo slider. Still require focus/actions through Welcome and floats. Loopback establishes signal evidence, not Kyle's listening verdict. The Tidemarks readout reportedly stayed at 001.1; compare live pixels/playhead vs stale inspection text before assigning cause. [First-play closeout requested](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7965523998).

[WW17](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7964281002) Windows release Studio `54eb125082673dc27e1601214419a0b1222b987936753a1c549cc54dd59c3cdb` (73,586,688 B), delivery `ad70dc46c2fa12027cc5e37040a702ca6f4883390283b32264f37a7d4689d14b` (8,562,176 B). Build exit 0, Welcome and close. WW18 harness `0654b3c0a` reports HDMI tone RMS 0.0124 vs zero and a Forge track. Endpoint selector and fallback silence do not prove device attribution. Require actual endpoint match, successful paired captures, signal attribution and human hearing separately. Use note velocity/track fader; avoid retained print edits, clip envelopes on Forge and missing keyed effects. Keep the handoff and evidence local.

[RE2](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7965283843): strict interruption −9, independent recovery and distinct live reopened window through opened/exported confirmations then intentional exit 0. Original stable; recovered SHA-256 `d937869f537095e12c41083cc2268005deffbd69c97ab1f63cc52899ea958023`. Master and two stems each 768,000 frames at 48 kHz. Await final executable provenance. Separate VM callback results: ordinary 64 scripted 3 misses, other sizes and five ordinary 256 repeats zero, scheduler series 45 including a two-block burst. No pooling with RE1.

[RE1](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7964641675) · [reconciliation](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7965211267). Release lib test `0f435a71de5e30a3c1b3b2ba8768987249abf2539e7dd359554aa32bd94532fb`. 18 reported opens × 8192 measured calls = 147,456 excluding warmups and overlapping slices. First sweep overwritten then rerun. Zero guarded heap calls, zero replaced plans retained after shutdown, 32 acknowledged swaps per scripted phase. Scripted µs p50/p95/p99/max:

| Frames | Sweep A | Sweep B | Strict misses loop+script A / B |
|---|---|---|---|
| 64 | 45.1/66.8/103.4/10136.9 | 45.2/70.6/150.8/6230.9 | 0+2 / 2+2 |
| 128 | 89.3/136.8/276.3/11170.4 | 89.2/132.8/222.6/1409.6 | 11+9 / 0+0 |
| 256 | 177.5/285.9/352.0/8176.8 | 177.0/285.4/352.2/462.2 | 0+1 / 0+0 |
| 512 | 353.1/704.4/752.1/10843.5 | 353.0/708.2/939.1/13743.8 | 0+3 / 2+2 |

Mean wall load 3.6–4%. Seven 512 strict events above 10.667 ms; A status count disputed. Ordinary 256 repeats: 11 loop + 11 scripted, no scheduler attribution. Probed repeat 4: loop block 4095 wall/CPU 10.221/9.999 ms, scripted block 48 5.794/5.999 ms; both zero reported runqueue/slice delta. Both CPU deltas exceed 5.333 ms in the wider, batched probe bracket. No subtraction, DSP attribution or scheduling exoneration. Peak 52.1–59.7 MB is not a growth curve. Fixture drop elapsed and weak references do not establish worker-exit timing, lock waits, backlog maximum, hardware underruns or exceptional panic-path allocation safety.
