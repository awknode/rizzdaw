//! Generated session. Same-build null tests, not a portable audio fingerprint.
mod common;

use common::{TestMedia, assert_no_alloc};
use rizz_core::{
    BuiltinKind, Clip, ClipId, Db, DeviceId, DeviceKind, DeviceSlot, Document, MediaId, MediaRef,
    NativeInstrumentSlot, Passthrough, ProjectId, ProjectMeta, Rgb, Ticks, Track, TrackId,
    document::Blake3Hex,
    engine_api::{EngineCommandSink, TransportCmd},
    processor::Processor,
};
use rizz_engine::{
    DspProcessorFactory, Engine, EngineConfig, NoPlugins, OfflineRenderer, ProcessorFactory,
    VecMediaBuffer,
    automation::{Lane, Lanes, Parameter, Point, Shape},
    compile,
    forge_node::Patch,
    forge_patch::RecipeBanks,
    forge_score::{self, Prepared},
    mix::v2::{Patch as Routing, Role, Send, Tap},
};
use rizz_persist::{Extensions, NoCodec, SaveOptions, open_project, save_atomic};
use serde_json::json;
use std::{path::PathBuf, sync::Arc, time::Instant};

const BAR: i64 = 3840;
const BASE: u128 = 0xd32f752d_0b25_41d4_8b5e_000000000000;
fn digest(text: &str) -> Blake3Hex {
    Blake3Hex::new(blake3::hash(text.as_bytes()).to_string()).unwrap()
}
fn track(n: u128) -> Track {
    Track::new(
        TrackId::from_u128(BASE + n),
        format!("Part {n}"),
        Rgb::new(80, 165, 240),
    )
}
fn insert(n: u128, kind: BuiltinKind) -> Arc<DeviceSlot> {
    Arc::new(DeviceSlot::new(
        DeviceId::from_u128(BASE + n),
        DeviceKind::Builtin(kind),
    ))
}

// Only the pulse track has PCM. Falling back to a compatibility print cannot
// mask a disabled or missing native voice in this controlled fixture.
struct Synth;
impl ProcessorFactory for Synth {
    fn create(&self, kind: BuiltinKind, slot: &DeviceSlot) -> Result<Box<dyn Processor>, String> {
        DspProcessorFactory::new().create(kind, slot)
    }
    fn forge_patch(
        &self,
        _: &Document,
        t: &Track,
        score: &Prepared,
    ) -> Result<Patch, &'static str> {
        let slot = t.native_instrument().ok_or("missing Forge")?;
        if score.render_key != digest(&slot.patch_json) || score.notes.len() != 16 {
            return Err("unexpected score");
        }
        RecipeBanks::default()
            .bind(&slot.patch_json)
            .map_err(|_| "invalid patch")
    }
}

fn rhythm(rate: u32, bars: usize) -> (Document, TestMedia) {
    let mut doc = Document::new(ProjectMeta::new(
        ProjectId::from_u128(BASE),
        "Relay",
        "2026-01-01T00:00:00Z",
        env!("CARGO_PKG_VERSION"),
    ))
    .with_sample_rate_hint(rate);
    let frames = rate as usize * 2;
    let mut pulse = vec![0.; frames];
    for beat in 0..4 {
        pulse[beat * frames / 4] = if beat == 0 { 0.25 } else { 0.125 };
    }
    let id = MediaId::from_u128(BASE + 1);
    let mut media = TestMedia::default();
    media
        .buffers
        .insert(id, Arc::new(VecMediaBuffer::new(vec![pulse])));
    doc = doc.with_media(Arc::new(
        MediaRef::new(
            id,
            "C:/fixtures/relay.wav",
            digest("pulse"),
            1,
            rate,
            frames as u64,
        )
        .unwrap(),
    ));
    let bus = Routing {
        role: Role::Return,
        ..Default::default()
    }
    .apply(&track(2))
    .unwrap();
    let mut beat = Routing {
        sends: vec![Send {
            target: bus.id(),
            db: -12.,
            tap: Tap::PreFader,
        }],
        ..Default::default()
    }
    .apply(&track(3))
    .unwrap();
    for n in 0..bars {
        beat = beat.with_clip(Arc::new(
            Clip::new(
                ClipId::from_u128(BASE + 100 + n as u128),
                id,
                Ticks(n as i64 * BAR),
                Ticks(BAR),
            )
            .unwrap(),
        ));
    }
    (
        doc.with_track(Arc::new(bus)).with_track(Arc::new(beat)),
        media,
    )
}

fn layer(doc: Document, rate: u32, n: u128) -> Document {
    layer_with_shaper(doc, rate, n, true)
}

fn layer_with_shaper(mut doc: Document, rate: u32, n: u128, shaper: bool) -> Document {
    let patch=json!({"version":1,"set":{"osc1.table":"Basic","osc1.pos":0.4,"osc1.unison":1,"osc1.level":0.35,"filter1.cutoff":0.75}}).to_string();
    let slot = NativeInstrumentSlot {
        id: DeviceId::from_u128(BASE + n),
        enabled: true,
        patch_json: patch,
    };
    let print = MediaId::from_u128(BASE + n + 1);
    let path = format!("C:/fixtures/print{n}.wav");
    doc = doc.with_media(Arc::new(
        MediaRef::new(print, &path, digest(&path), 2, rate, u64::from(rate) * 2).unwrap(),
    ));
    let notes:Vec<_>=(0..16).map(|i|json!({"start":240+(i/8)*1440,"duration":1500,"key":36+i%8+(n-10)*2,"velocity":70+i})).collect();
    let pattern = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{"version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":notes}}});
    let original = Clip::new(
        ClipId::from_u128(BASE + n + 2),
        MediaId::from_u128(BASE + 1),
        Ticks(0),
        Ticks(BAR),
    )
    .unwrap()
    .with_passthrough(Passthrough::from_json(pattern.to_string()));
    let score =
        forge_score::extension(&doc, slot.id, &[original], digest(&slot.patch_json)).unwrap();
    let print = Clip::new(ClipId::from_u128(BASE + n + 3), print, Ticks(0), Ticks(BAR))
        .unwrap()
        .with_passthrough(Passthrough::from_json(
            json!({(forge_score::KEY):score}).to_string(),
        ));
    let gain = insert(n + 4, BuiltinKind::GainPan);
    let mut lanes = Lanes::default();
    lanes.lanes.push(Lane {
        device: gain.id(),
        parameter: Parameter::Builtin {
            kind: BuiltinKind::GainPan,
            key: "gain_db".into(),
        },
        points: (0..160)
            .map(|i| Point {
                tick: i * 24,
                value: if i % 2 == 0 { -3. } else { -9. },
                shape: if i % 3 == 0 {
                    Shape::Step
                } else {
                    Shape::Linear
                },
            })
            .collect(),
    });
    let mut devices = vec![gain];
    if shaper {
        devices.push(insert(n + 6, BuiltinKind::Shaper));
    }
    let t = track(n + 5)
        .with_clip(Arc::new(print))
        .with_native_instrument(Some(slot))
        .with_volume_db(Db::new(-24.).unwrap())
        .unwrap()
        .with_devices(devices);
    let fields = lanes.apply(&t).unwrap();
    doc.with_track(Arc::new(t.with_passthrough(fields)))
}

fn mix(
    doc: &Document,
    media: &TestMedia,
    rate: u32,
    frames: usize,
    block: usize,
    live: bool,
) -> Vec<[f32; 2]> {
    let cfg = EngineConfig::new(rate, block);
    let plan = Arc::new(compile(doc, media, &Synth, &NoPlugins, cfg).unwrap());
    assert!(plan.report().is_clean(), "{:?}", plan.report());
    let (mut l, mut r) = (vec![0.; frames], vec![0.; frames]);
    let now = Instant::now();
    if live {
        let mut parts = Engine::create(cfg).unwrap();
        parts.handle.submit_plan(plan.clone()).unwrap();
        parts.engine.start_without_fade();
        for (a, b) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
            let len = a.len();
            assert_no_alloc(|| parts.engine.process_block(&mut [a, b], len));
            while parts.handle.pop_meter().is_some() {}
        }
        assert!(!parts.engine.is_faulted());
        assert_eq!(parts.engine.position_samples(), frames as i64);
    } else {
        let mut offline = OfflineRenderer::new(plan.clone(), block).unwrap();
        assert_no_alloc(|| offline.render_into(&mut l, &mut r));
        assert!(!offline.engine_mut().is_faulted());
        assert_eq!(offline.engine_mut().position_samples(), frames as i64);
    }
    let elapsed = now.elapsed();
    for t in doc.tracks() {
        for id in t
            .native_instrument()
            .map(|x| x.id)
            .into_iter()
            .chain(t.devices().iter().map(|x| x.id()))
        {
            assert_eq!(plan.device_available(id), Some(true));
            assert_eq!(plan.device_nonfinite_count(id), Some(0));
        }
    }
    assert!(l.iter().chain(&r).all(|v| v.is_finite() && v.abs() < 1.));
    let peak = l.iter().chain(&r).map(|v| v.abs()).fold(0., f32::max);
    let rms = (l
        .iter()
        .chain(&r)
        .map(|&v| f64::from(v).powi(2))
        .sum::<f64>()
        / (2 * frames) as f64)
        .sqrt();
    println!(
        "relay rate={rate} frames={frames} block={block} live={live} peak={peak:.7} rms={rms:.7} wall_ms={:.2}",
        elapsed.as_secs_f64() * 1000.
    );
    l.into_iter().zip(r).map(|(a, b)| [a, b]).collect()
}

fn exact(a: &[[f32; 2]], b: &[[f32; 2]]) {
    assert_eq!(a.len(), b.len());
    if let Some(i) = a
        .iter()
        .zip(b)
        .position(|(x, y)| x.map(f32::to_bits) != y.map(f32::to_bits))
    {
        panic!("first difference at {i}: {:?} vs {:?}", a[i], b[i]);
    }
}

#[test]
fn routed_seek_loop_and_stop_keep_the_beat_grid() {
    // At 120 BPM the 960th tick is exactly half a second. Round each
    // endpoint independently; never accumulate a fractional loop length.
    for (rate, before, after) in [(44100, 161, 46), (48000, 175, 50), (96000, 350, 100)] {
        let beat = rate as usize / 2;
        let (doc, media) = rhythm(rate, 2);
        for block in [64, 127, 511, 4096] {
            let cfg = EngineConfig::new(rate, block);
            let plan = compile(&doc, &media, &Synth, &NoPlugins, cfg).unwrap();
            assert!(plan.report().is_clean());
            let mut player = OfflineRenderer::new(Arc::new(plan), block).unwrap();
            // Prime at another position, then move the playing transport.
            let _ = player.render(13);
            for base in [0, BAR] {
                let seek = Ticks(base + 953);
                player
                    .handle_mut()
                    .transport(TransportCmd::SetLoop(Some((seek, Ticks(base + 962))), true))
                    .unwrap();
                player
                    .handle_mut()
                    .transport(TransportCmd::Seek(seek))
                    .unwrap();
                let period = before + after;
                let mut left = vec![0.; period * 65 + 1];
                let mut right = vec![0.; left.len()];
                assert_no_alloc(|| player.render_into(&mut left, &mut right));
                let origin = if base == 0 {
                    beat - before
                } else {
                    5 * beat - before
                };
                assert_eq!(player.engine_mut().position_samples(), (origin + 1) as i64);
                for channel in [&left, &right] {
                    for (i, &sample) in channel.iter().enumerate() {
                        if i % period == before {
                            // 0.125 pulse, centre pan and a -12 dB pre-fader send.
                            assert!(
                                (0.10..0.12).contains(&sample),
                                "rate={rate} block={block} frame={i} peak={sample}"
                            );
                        } else {
                            assert_eq!(sample, 0., "rate={rate} block={block} frame={i}");
                        }
                    }
                }
                player.handle_mut().transport(TransportCmd::Stop).unwrap();
                assert_no_alloc(|| player.render_into(&mut left, &mut right));
                assert_eq!(player.engine_mut().position_samples(), origin as i64);
                assert_no_alloc(|| player.render_into(&mut left, &mut right));
                assert!(left.iter().chain(&right).all(|&v| v == 0.));
                assert!(!player.engine_mut().is_faulted());
                player.engine_mut().start_without_fade();
            }
        }
    }
}

#[test]
#[ignore = "extended 64-bar transport and scaling witness"]
fn long_session_never_loses_a_beat() {
    let (doc, media) = rhythm(48000, 64);
    let cfg = EngineConfig::new(48000, 511);
    let plan = compile(&doc, &media, &Synth, &NoPlugins, cfg).unwrap();
    assert!(plan.report().is_clean());
    let mut player = OfflineRenderer::new(Arc::new(plan), 511).unwrap();
    let (mut left, mut right) = ([0.; 511], [0.; 511]);
    let (mut pos, mut beats) = (0, 0);
    let frames = 64 * 96000;
    let start = Instant::now();
    while pos < frames {
        let n = (frames - pos).min(left.len());
        assert_no_alloc(|| player.render_into(&mut left[..n], &mut right[..n]));
        for (i, (&l, &r)) in left[..n].iter().zip(&right[..n]).enumerate() {
            assert!(l.is_finite() && r.is_finite() && l.abs().max(r.abs()) < 1.);
            if l.abs() > 0.01 {
                assert_eq!(pos + i, beats * 24000, "beat {beats}");
                beats += 1;
            }
        }
        pos += n;
    }
    assert_eq!(beats, 256);
    assert_eq!(player.engine_mut().position_samples(), frames as i64);
    assert!(!player.engine_mut().is_faulted());
    println!(
        "relay frames={frames} beats={beats} block=511 wall_ms={}",
        start.elapsed().as_millis()
    );
}

#[test]
fn live_chords_rhythm_send_and_automation_match_fresh_export() {
    for rate in [44100, 48000] {
        let (doc, media) = rhythm(rate, 1);
        let doc = layer(layer(doc, rate, 10), rate, 20);
        let frames = rate as usize * 2;
        let live = mix(&doc, &media, rate, frames, 127, true);
        // Exclude the beat impulses: each half must carry sustained voices.
        for start in [rate as usize / 4, rate as usize] {
            assert!(
                live[start + 128..start + 4096]
                    .iter()
                    .flatten()
                    .any(|v| v.abs() > 1e-4)
            );
        }
        exact(&live, &mix(&doc, &media, rate, frames, 512, false));
    }
}

// Compare like-for-like DSP histories: each player enters the held chord,
// crosses a second attack, wraps repeatedly and jumps past both releases.
fn chase_chords(
    doc: &Document,
    media: &TestMedia,
    rate: u32,
    block: usize,
    shaper: bool,
) -> Vec<[f32; 2]> {
    let cfg = EngineConfig::new(rate, block);
    let plan = compile(doc, media, &Synth, &NoPlugins, cfg).unwrap();
    assert!(plan.report().is_clean());
    let mut player = OfflineRenderer::new(Arc::new(plan), block).unwrap();
    let mut output = Vec::new();
    for repeat in [true, false] {
        let range = repeat.then_some((Ticks(1660), Ticks(1760)));
        let handle = player.handle_mut();
        handle
            .transport(TransportCmd::SetLoop(range, repeat))
            .unwrap();
        handle
            .transport(TransportCmd::Seek(Ticks(if repeat { 1660 } else { 3550 })))
            .unwrap();
        let n = if repeat { 10001 } else { 4096 };
        let (mut left, mut right) = (vec![0.; n], vec![0.; n]);
        assert_no_alloc(|| player.render_into(&mut left, &mut right));
        assert!(!player.engine_mut().is_faulted());
        for channel in [&left, &right] {
            assert!(channel.iter().all(|v| v.is_finite() && v.abs() < 1.));
            if repeat {
                // No pulse falls in this loop. The first 400 frames precede
                // the second attack, so silence here would mean no chase.
                assert!(channel[..400].iter().any(|v| v.abs() > 1e-5));
                assert!(
                    channel
                        .as_chunks::<1024>()
                        .0
                        .iter()
                        .all(|part| part.iter().any(|v| v.abs() > 1e-5))
                );
            } else if shaper {
                // Once the source is silent the Shaper's 10 Hz DC blocker
                // keeps decaying. Check the whole trace, not just its peak.
                let tail = &channel[3072..];
                if block == 64 {
                    println!(
                        "post-seek {rate} Hz wet tail start={} end={}",
                        tail[0], tail[1023]
                    );
                }
                let pole = -std::f64::consts::TAU * 10. / f64::from(rate);
                for (i, &sample) in tail.iter().enumerate() {
                    let expected = f64::from(tail[0]) * (pole * i as f64).exp();
                    assert!(
                        (f64::from(sample) - expected).abs() < 1e-9 + expected.abs() * 1e-3,
                        "{rate} Hz, block {block}, tail frame {i}: {sample} vs {expected}"
                    );
                }
            } else {
                assert!(
                    channel[3072..].iter().all(|&v| v == 0.),
                    "residual dry signal after seek at {rate} Hz, block {block}"
                );
            }
        }
        output.extend(left.into_iter().zip(right).map(|(l, r)| [l, r]));
    }
    output
}

#[test]
fn repeated_loop_chases_held_chords_and_seek_clears_them() {
    for rate in [44100, 48000] {
        for shaper in [false, true] {
            let (doc, media) = rhythm(rate, 1);
            let doc = layer_with_shaper(doc, rate, 10, shaper);
            let doc = layer_with_shaper(doc, rate, 20, shaper);
            let reference = chase_chords(&doc, &media, rate, 64, shaper);
            for block in [511, 4096] {
                exact(&reference, &chase_chords(&doc, &media, rate, block, shaper));
            }
        }
    }
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn save_reopen_preserves_bar_grid_and_routing() {
    let dir = std::env::temp_dir().join(format!("relay-{}", ProjectId::new()));
    std::fs::create_dir(&dir).unwrap();
    let dir = Scratch(dir);
    let path = dir.0.join("Relay.rizz");
    let (mut doc, media) = rhythm(48000, 4);
    let before = mix(&doc, &media, 48000, 384000, 480, true);
    for i in 0..3 {
        save_atomic(
            &path,
            &doc,
            &Extensions::default(),
            &NoCodec,
            &SaveOptions::default(),
        )
        .unwrap();
        let loaded = open_project(&path, &NoCodec).unwrap();
        assert_eq!(loaded.document.as_ref(), &doc);
        doc = (*loaded.document).clone();
        exact(
            &before,
            &mix(&doc, &media, 48000, 384000, [64, 257, 1024][i], false),
        );
    }
    let hits: Vec<_> = before
        .iter()
        .enumerate()
        .filter_map(|(i, p)| (p[0].abs() > 0.01).then_some(i))
        .collect();
    assert_eq!(hits, (0..16).map(|i| i * 24000).collect::<Vec<_>>());
}
