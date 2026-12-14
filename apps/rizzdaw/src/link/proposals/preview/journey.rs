//! A full desktop journey using the checked-in song, the public wire and local
//! review buttons. Only the monitor buffers are inspected inside the review.
use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use egui_kittest::{Harness, kittest::Queryable};
use rizz_core::{ClipId, Db, TrackId, edit::EditCommand};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer,
};
use rizz_ui::{
    UiModel,
    model::{ModelAction, Selection},
};
use rizzdaw_cli::Staging;
use serde_json::{Value, json};
use uuid::Uuid;

use super::Stage;
use crate::{
    RizzApp, Session,
    link::{Server, pairing},
};

const PROJECT: &str = "Night Market.rizz.json";
const TRACK: &str = "5b23d5cd-5ee4-5a18-81be-a8968a04c103";
const CLIP: &str = "5a72f376-08cd-5688-806c-ce502f8e551f";
const FRAMES: usize = 96_000;

fn copy_song(dir: &Path) -> PathBuf {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/night-market");
    let path = dir.join(PROJECT);
    fs::copy(source.join(PROJECT), &path).unwrap();
    let doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let media = doc["project"]["media"].as_array().unwrap();
    assert_eq!(media.len(), 38);
    for item in media {
        let name = item["rel_path"].as_str().unwrap();
        assert_eq!(item["abs_path"], name);
        assert_eq!(Path::new(name).file_name().unwrap(), name);
        assert!(name.ends_with(".wav"));
        let wav = source.join(name);
        assert!(wav.symlink_metadata().unwrap().is_file());
        fs::copy(wav, dir.join(name)).unwrap();
    }
    path
}

fn settle(s: &mut Session) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while s.busy() {
        s.tick().unwrap();
        assert!(Instant::now() < deadline, "session did not settle");
        thread::sleep(Duration::from_millis(5));
    }
    assert!(s.media.missing.is_empty());
}

fn verify_copy(s: &Session, dir: &Path) {
    use rizz_persist::paths::{MediaLocation, resolve_media};
    let root = dir.canonicalize().unwrap();
    assert_eq!(s.document().media().len(), 38);
    for m in s.document().media().values() {
        let file = match resolve_media(m, s.project_path()) {
            MediaLocation::Relative(p) | MediaLocation::Absolute(p) => p,
            MediaLocation::Missing => panic!("unresolved source"),
        };
        assert_eq!(file.canonicalize().unwrap().parent(), Some(root.as_path()));
        assert!(s.audio.cache.contains(m.id(), 48000));
    }
}

fn exchange(pair: &Value, mut message: Value, mut pump: impl FnMut()) -> Value {
    let port = u16::try_from(pair["port"].as_u64().unwrap()).unwrap();
    message["version"] = json!(1);
    message["capability"] = json!("clip_gain.v1");
    message["token"] = pair["token"].clone();
    let client = thread::spawn(move || {
        let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        writeln!(socket, "{message}").unwrap();
        socket.shutdown(Shutdown::Write).unwrap();
        let mut reply = String::new();
        socket.take(16385).read_to_string(&mut reply).unwrap();
        reply
    });
    while !client.is_finished() {
        pump();
        thread::sleep(Duration::from_millis(5));
    }
    let reply = client.join().unwrap();
    assert!(reply.ends_with('\n') && reply.len() <= 16384);
    assert!(!reply.contains(pair["token"].as_str().unwrap()));
    assert!(!reply.contains("Glass tide") && !reply.contains(".wav"));
    let value: Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(value["ok"], true, "{value}");
    assert_eq!(value["capability"], "clip_gain.v1");
    value
}

fn gain(s: &Session) -> f32 {
    let track = s.document().track(TRACK.parse().unwrap()).unwrap();
    let clip = track.clip(CLIP.parse().unwrap()).unwrap();
    assert_eq!(clip.name(), "Glass tide");
    clip.gain_db().get()
}

// Separate reference path: compile the actual desktop document and render
// from zero without using the range helper or the private preview snapshot.
fn reference(s: &Session) -> Vec<[f32; 2]> {
    let media = MediaCacheProvider::new(s.audio.cache.clone());
    let plan = rizz_engine::compile(
        s.document(),
        &media,
        &DspProcessorFactory,
        &NoPlugins,
        EngineConfig::new(48000, 512),
    )
    .unwrap();
    let mut renderer = OfflineRenderer::new(Arc::new(plan), 512).unwrap();
    let (l, r) = renderer.render(FRAMES);
    l.into_iter().zip(r).map(|(l, r)| [l, r]).collect()
}

fn assert_same(expected: &[[f32; 2]], actual: &[[f32; 2]]) {
    assert_eq!((expected.len(), actual.len()), (FRAMES, FRAMES));
    for (i, (x, y)) in expected
        .iter()
        .flatten()
        .zip(actual.iter().flatten())
        .enumerate()
    {
        assert!((x - y).abs() <= 1e-6, "sample {i}: {x} vs {y}");
    }
}

fn monitor(
    app: &RizzApp,
    id: Uuid,
    matched: bool,
    after: bool,
) -> (crate::capture::comparison::Pair, [f64; 2]) {
    let review = app.link.server.as_ref().unwrap().review.as_ref().unwrap();
    let preview = review.preview.as_ref().unwrap();
    assert_eq!(preview.id, id);
    assert_eq!((preview.matched, preview.after), (matched, after));
    assert!(preview.player.is_none());
    let Stage::Ready(mix) = &preview.stage else {
        panic!("preview not ready")
    };
    assert!(mix.matched.is_some());
    let monitor = mix.monitor(matched);
    (monitor.pair(), monitor.trims)
}

fn lufs(signal: &[[f32; 2]]) -> f64 {
    let samples = signal.iter().flatten().copied().map(Ok::<_, &str>);
    rizz_engine::analysis::analyze(48000, 2, None, samples)
        .unwrap()
        .integrated_lufs
        .unwrap()
}

#[test]
fn night_market_paired_gain_journey() {
    let stage = Staging::new(&std::env::temp_dir()).unwrap();
    let song = copy_song(stage.path());
    let original = fs::read(&song).unwrap();
    let profile = stage.path().join("profile");
    fs::create_dir(&profile).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440., 900.))
        .build_ui_state(
            |ui, app: &mut Option<RizzApp>| {
                app.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), &profile).unwrap())
                    .ui(ui);
            },
            None,
        );
    h.run_steps(4);
    let app = h.state_mut().as_mut().unwrap();
    let s = &mut app.session;
    s.open(&song).unwrap();
    settle(s);
    verify_copy(s, stage.path());
    assert_eq!(gain(s), -2.);
    assert_eq!(s.document().master().volume_db().get(), 3.5);
    // An unsaved 6 dB cut: a preview rendered from disk cannot match this.
    s.apply(ModelAction::Edit(EditCommand::SetMasterVolume {
        volume_db: Db::new(-2.5).unwrap(),
    }))
    .unwrap();
    settle(s);
    let clip: ClipId = CLIP.parse().unwrap();
    let track: TrackId = TRACK.parse().unwrap();
    let select = || ModelAction::Select(Selection::single(clip, track));
    s.apply(select()).unwrap();
    let baseline = s.document().clone();
    let undo = s.undo_len();
    assert!(s.is_dirty());
    let before = reference(s);
    let path = pairing::directory(&s.paths).unwrap().join("journey.json");
    app.link.server = Some(Server::start(s, &path, false, true).unwrap());
    let pair: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    macro_rules! request {
        ($body:expr) => {{
            h.run_steps(3);
            exchange(&pair, $body, || h.run_steps(1))
        }};
    }
    macro_rules! click {
        ($button:expr) => {{
            h.get_by_label($button).click();
            h.run_steps(4);
        }};
    }
    let epoch = request!(json!({"action":"negotiate"}))["epoch"].clone();
    assert!(epoch.is_string());
    let page = || json!({"action":"selection","params":{"epoch":epoch,"offset":0}});
    let first = request!(page());
    assert_eq!(
        first["items"][0],
        json!({"target":CLIP,"track":TRACK,"gain_db":-2.0})
    );
    let propose = |id: Uuid, selection: &Value| {
        json!({"action":"propose","params":{
        "epoch":epoch,"operation_id":id,"expected_generation":selection["generation"],
        "target":selection["items"][0]["target"],"gain_db":-3}})
    };
    let receipt = |id: Uuid| json!({"action":"receipt","params":{"epoch":epoch,"operation_id":id}});

    let rejected = Uuid::new_v4();
    assert_eq!(request!(propose(rejected, &first))["state"], "pending");
    h.run_steps(3);
    click!("Review gain");
    click!("Reject");
    assert_eq!(request!(receipt(rejected))["state"], "rejected");
    let s = &h.state().as_ref().unwrap().session;
    assert!(Arc::ptr_eq(&baseline, s.document()));
    assert_eq!(s.undo_len(), undo);

    let stale = Uuid::new_v4();
    assert_eq!(request!(propose(stale, &first))["state"], "pending");
    h.run_steps(3);
    click!("Review gain");
    let s = &mut h.state_mut().as_mut().unwrap().session;
    s.apply(ModelAction::Edit(EditCommand::SetClipGain {
        clip,
        gain_db: Db::new(-4.).unwrap(),
    }))
    .unwrap();
    assert_eq!(gain(s), -4.);
    s.apply(ModelAction::Undo).unwrap();
    settle(s);
    assert!(Arc::ptr_eq(&baseline, s.document()));
    s.apply(select()).unwrap();
    assert_eq!(request!(receipt(stale))["state"], "stale");
    assert!(h.query_by_label("Accept gain").is_none());

    let fresh = request!(page());
    assert_ne!(fresh["generation"], first["generation"]);
    let id = Uuid::new_v4();
    let submit = propose(id, &fresh);
    let pending = request!(submit.clone());
    assert_eq!(pending["state"], "pending");
    h.run_steps(3);
    click!("Review gain");
    h.get_by_label("-2 → -3 dB");
    click!("Prepare full-mix A/B");
    let deadline = Instant::now() + Duration::from_secs(35);
    while h.query_by_label("Null audio · visual only").is_none() {
        assert!(Instant::now() < deadline, "A/B did not become ready");
        thread::sleep(Duration::from_millis(10));
        h.run_steps(1);
    }
    h.get_by_label("Full mix · ticks [0–3840)");
    let (matched, [x, y]) = monitor(h.state().as_ref().unwrap(), id, true, false);
    h.get_by_label(&format!("Monitor A {x:+.2} / B {y:+.2} dB"));
    click!("After");
    click!("Match loudness");
    let (raw, trims) = monitor(h.state().as_ref().unwrap(), id, false, true);
    assert_eq!(raw.rate, 48000);
    assert_eq!(trims, [0., 0.]);
    assert_same(&before, &raw.a);
    let a = lufs(&raw.a);
    let b = lufs(&raw.b);
    let residual = raw
        .a
        .iter()
        .flatten()
        .zip(raw.b.iter().flatten())
        .map(|(a, b)| f64::from(a - b).powi(2))
        .sum::<f64>()
        / (2 * FRAMES) as f64;
    assert!(residual > 1e-10 && residual.is_finite());
    assert!(x.min(y) < 0. && x.max(y) == 0. && (a + x - b - y).abs() < 0.001);
    for (input, output, trim) in [(&raw.a, &matched.a, x), (&raw.b, &matched.b, y)] {
        let multiplier = 10_f64.powf(trim / 20.);
        assert_eq!(output.len(), FRAMES);
        for (&src, &dst) in input.iter().flatten().zip(output.iter().flatten()) {
            assert!((f64::from(src) * multiplier - f64::from(dst)).abs() < 1e-6);
        }
    }
    assert!((lufs(&matched.a) - lufs(&matched.b)).abs() < 0.01);
    eprintln!(
        "Glass tide: A {a:.5} B {b:.5} LUFS, trims {x:+.5}/{y:+.5} dB, residual RMS {:.5} dBFS",
        10. * residual.log10()
    );
    click!("Before");
    assert_eq!(request!(receipt(id)), pending);
    let s = &h.state().as_ref().unwrap().session;
    assert!(Arc::ptr_eq(&baseline, s.document()) && !s.engine().playing);
    assert_eq!(s.undo_len(), undo);
    click!("Accept gain");
    let applied = request!(receipt(id));
    assert_eq!(applied["state"], "applied");
    assert_eq!(request!(submit), applied);
    let s = &mut h.state_mut().as_mut().unwrap().session;
    assert_eq!(s.undo_len(), undo + 1);
    assert_eq!(gain(s), -3.);
    assert_same(&reference(s), &raw.b);
    s.apply(ModelAction::Undo).unwrap();
    assert!(Arc::ptr_eq(&baseline, s.document()));
    assert_eq!(s.undo_len(), undo);
    s.apply(ModelAction::Redo).unwrap();
    settle(s);
    let output = stage.path().join("Reviewed.rizz");
    s.save_as(&output).unwrap();
    settle(s);
    s.open(&output).unwrap();
    settle(s);
    verify_copy(s, stage.path());
    assert_eq!(gain(s), -3.);
    assert_eq!(s.document().master().volume_db().get(), -2.5);
    assert_same(&reference(s), &raw.b);
    assert_eq!(fs::read(song).unwrap(), original);
    h.run_steps(2);
    assert!(h.state().as_ref().unwrap().link.server.is_none());
}
