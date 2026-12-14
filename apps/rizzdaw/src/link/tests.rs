use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::thread;
use std::time::Instant;

use egui_kittest::{Harness, kittest::Queryable};
use rizz_ui::keymap::CommandId;
use rizzdaw_cli::Staging;
use serde_json::{Value, json};

use super::*;
use crate::RizzApp;
use rizz_ui::model::ModelAction;
use uuid::Uuid;

pub(super) fn import(session: &mut Session, path: &std::path::Path) {
    let mut wav = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for _ in 0..24000 {
        wav.write_sample(256_i16).unwrap();
    }
    wav.finalize().unwrap();
    session
        .apply(ModelAction::ImportFiles {
            paths: vec![path.to_owned()],
            track: None,
            at_ticks: 960,
        })
        .unwrap();
    let start = Instant::now();
    while session.busy() {
        session.tick().unwrap();
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(session.selection().clips.len(), 1);
}

#[test]
fn proposal_round_trip_and_real_local_buttons() {
    let dir = stage();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            |ui, app: &mut Option<RizzApp>| {
                app.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), dir.path()).unwrap())
                    .ui(ui);
            },
            None,
        );
    h.run_steps(4);
    let app = h.state_mut().as_mut().unwrap();
    import(&mut app.session, &dir.path().join("private.wav"));
    let before = app.session.undo_len();
    let path = pairing::directory(&app.session.paths)
        .unwrap()
        .join("gain.json");
    app.link.server = Some(Server::start(&app.session, &path, false, true).unwrap());
    let pair = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    h.run_steps(6);
    let hello = roundtrip(
        &pair,
        json!({"action":"negotiate","capability":"clip_gain.v1"}),
        || h.run_steps(1),
    );
    let epoch = &hello["epoch"];
    assert!(epoch.is_string(), "{hello}");
    let page = roundtrip(
        &pair,
        json!({"action":"selection","capability":"clip_gain.v1","params":{"epoch":epoch,"offset":0}}),
        || h.run_steps(1),
    );
    assert!(!page.to_string().contains("private"));
    assert_eq!(page["items"][0]["gain_db"], 0., "{page}");
    let mut submit = json!({"action":"propose","capability":"clip_gain.v1","params":{"epoch":epoch,"operation_id":Uuid::new_v4(),"expected_generation":page["generation"],"target":page["items"][0]["target"],"gain_db":-3}});
    let mut partial = connect(&pair);
    write!(partial, "{{\"action\":\"propose\",").unwrap();
    let timeout: Value = serde_json::from_reader(partial).unwrap();
    assert_eq!(timeout["error"]["code"], "timeout");
    let mut trailing = connect(&pair);
    let mut frame = submit.clone();
    frame["version"] = json!(1);
    frame["token"] = pair["token"].clone();
    writeln!(trailing, "{frame}").unwrap();
    thread::sleep(Duration::from_millis(30));
    trailing.write_all(b"x").unwrap();
    trailing.shutdown(std::net::Shutdown::Write).unwrap();
    let invalid: Value = serde_json::from_reader(trailing).unwrap();
    assert_eq!(invalid["error"]["code"], "invalid_request");
    for accept in [false, true] {
        let id = Uuid::new_v4();
        submit["params"]["operation_id"] = json!(id);
        let pending = roundtrip(&pair, submit.clone(), || h.run_steps(1));
        assert_eq!(pending["state"], "pending", "{pending}");
        assert_eq!(roundtrip(&pair, submit.clone(), || h.run_steps(1)), pending);
        h.run_steps(3);
        h.get_by_label("Review gain").click();
        h.run_steps(4);
        h.get_by_label("0 → -3 dB");
        h.get_by_label("Prepare full-mix A/B").click();
        let start = Instant::now();
        loop {
            h.run_steps(2);
            if h.query_by_label("Null audio · visual only").is_some() {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(5));
        }
        h.get_by_label("Before");
        h.get_by_label("After");
        h.get_by_label("Full mix · ticks [960–1920)");
        let session = &h.state().as_ref().unwrap().session;
        assert_eq!(session.undo_len(), before);
        assert!(!session.engine().playing);
        assert_eq!(roundtrip(&pair, submit.clone(), || h.run_steps(1)), pending);
        h.get_by_label(if accept { "Accept gain" } else { "Reject" })
            .click();
        h.run_steps(6);
        let receipt = roundtrip(
            &pair,
            json!({"action":"receipt","capability":"clip_gain.v1","params":{"epoch":epoch,"operation_id":id}}),
            || h.run_steps(1),
        );
        assert_eq!(
            receipt["state"],
            if accept { "applied" } else { "rejected" },
            "{receipt}"
        );
        if accept {
            assert_eq!(receipt["audio"], "submitted");
        }
        assert_eq!(roundtrip(&pair, submit.clone(), || h.run_steps(1)), receipt);
        assert_eq!(
            h.state().as_ref().unwrap().session.undo_len(),
            before + usize::from(accept)
        );
    }
    h.state_mut().as_mut().unwrap().command(CommandId::Record);
    h.run_steps(4);
    let busy = roundtrip(&pair, submit, || h.run_steps(1));
    assert_eq!(busy["error"]["code"], "busy");
    let app = h.state_mut().as_mut().unwrap();
    let s = &mut app.session;
    let gain = |s: &Session| s.document().tracks()[0].clips()[0].gain_db().get();
    assert_eq!(gain(s), -3.);
    s.apply(ModelAction::Undo).unwrap();
    assert_eq!(gain(s), 0.);
    s.apply(ModelAction::Redo).unwrap();
    let project = dir.path().join("song.rizz");
    s.save_as(&project).unwrap();
    let start = Instant::now();
    while s.is_saving() {
        s.tick().unwrap();
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(5));
    }
    s.open_confirmed(&project).unwrap();
    assert_eq!(gain(s), -3.);
    assert!(!app.link.server.as_ref().unwrap().active(s));
}

fn stage() -> Staging {
    Staging::new(&std::env::temp_dir()).unwrap()
}

fn connect(pair: &Value) -> TcpStream {
    let port = pair["port"].as_u64().unwrap();
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, u16::try_from(port).unwrap())).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
}

fn roundtrip(pair: &Value, request: Value, mut tick: impl FnMut()) -> Value {
    let mut stream = connect(pair);
    let mut req = request;
    req["version"] = json!(1);
    if req.get("token").is_none() {
        req["token"] = pair["token"].clone();
    }
    writeln!(stream, "{req}").unwrap();
    if req.get("capability").is_some() {
        stream.shutdown(std::net::Shutdown::Write).unwrap();
    }
    let worker = thread::spawn(move || {
        let mut text = String::new();
        stream.read_to_string(&mut text).unwrap();
        text
    });
    let start = Instant::now();
    while !worker.is_finished() {
        tick();
        assert!(start.elapsed() < Duration::from_secs(4));
        thread::sleep(Duration::from_millis(5));
    }
    let text = worker.join().unwrap();
    assert!(text.len() <= 16384 && text.ends_with('\n'));
    assert!(!text.contains(pair["token"].as_str().unwrap()));
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["version"], 1);
    value
}

fn pair_app(app: &mut RizzApp, allow: bool) -> Value {
    let path = pairing::directory(&app.session.paths)
        .unwrap()
        .join("fresh.json");
    app.link.server = Some(Server::start(&app.session, &path, allow, false).unwrap());
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn proposals_require_separate_consent_even_with_transport() {
    let dir = stage();
    let mut app = RizzApp::null_audio(&Context::default(), dir.path()).unwrap();
    let pair = pair_app(&mut app, true);
    let server = app.link.server.as_mut().unwrap();
    server.poll(&mut app.session, true);
    let reply = roundtrip(
        &pair,
        json!({"action":"negotiate","capability":"clip_gain.v1"}),
        || server.poll(&mut app.session, true),
    );
    assert_eq!(reply["error"]["code"], "proposals_denied");
    assert!(reply.get("epoch").is_none());
    assert!(!app.session.is_dirty());
}

#[test]
fn legacy_pairings_reject_every_proposal_verb_without_negotiation() {
    for transport in [false, true] {
        let dir = stage();
        let mut app = RizzApp::null_audio(&Context::default(), dir.path()).unwrap();
        let pair = pair_app(&mut app, transport);
        let epoch = Uuid::new_v4();
        let id = Uuid::new_v4();
        let server = app.link.server.as_mut().unwrap();
        server.poll(&mut app.session, true);
        for request in [
            json!({"action":"negotiate"}),
            json!({"action":"selection","params":{"epoch":epoch,"offset":0}}),
            json!({"action":"receipt","params":{"epoch":epoch,"operation_id":id}}),
            json!({"action":"propose","params":{"epoch":epoch,"operation_id":id,
                "target":Uuid::new_v4(),"expected_generation":1,"gain_db":-3}}),
        ] {
            let mut request = request;
            request["capability"] = json!("clip_gain.v1");
            let reply = roundtrip(&pair, request, || server.poll(&mut app.session, true));
            assert_eq!(reply["error"]["code"], "proposals_denied", "{reply}");
            assert!(reply.get("epoch").is_none() && reply.get("items").is_none());
            assert!(server.review.is_none());
        }
        assert!(!app.session.is_dirty());
    }
}

#[test]
fn palette_consent_is_keyboard_accessible_and_never_remembered() {
    let dir = stage();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            |ui, app: &mut Option<RizzApp>| {
                app.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), dir.path()).unwrap())
                    .ui(ui);
            },
            None,
        );
    h.run_steps(4);
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run_steps(3);
    h.event(egui::Event::Text("Agent Link".into()));
    h.run_steps(3);
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert!(h.get_by_label("Allow transport").is_focused());
    h.get_by_label("Start · Status only…");
    h.key_press(Key::Space);
    h.run_steps(3);
    h.key_press(Key::Tab);
    h.run_steps(3);
    assert!(h.query_by_label("Allow clip gain proposals").is_none());
    assert!(h.get_by_label("Start with transport…").is_focused());
    h.key_press(Key::Escape);
    h.run_steps(3);
    let app = h.state_mut().as_mut().unwrap();
    assert!(!app.link.dialog_open() && !app.session.engine().playing);
    assert!(!app.session.paths.local.join("Link").exists());
    app.command(CommandId::AgentLink);
    h.run_steps(4);
    h.get_by_label("Start · Status only…");
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    let pair = pair_app(h.state_mut().as_mut().unwrap(), true);
    h.run_steps(5);
    h.get_by_label("Transport allowed");
    let status = roundtrip(&pair, json!({"action":"status"}), || h.run_steps(1));
    assert_eq!(status["status"]["transport_allowed"], true, "{status}");
    h.state_mut().as_mut().unwrap().open_wav_export();
    let busy = roundtrip(&pair, json!({"action":"play"}), || h.run_steps(1));
    assert_eq!(busy["error"]["code"], "busy");
    h.key_press_modifiers(Modifiers::CTRL | Modifiers::ALT, Key::D);
    h.run_steps(3);
    assert!(h.state().as_ref().unwrap().link.server.is_none());
}

#[test]
fn disconnect_stays_in_place_when_local_input_pauses_requests() {
    let dir = stage();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            |ui, app: &mut Option<RizzApp>| {
                app.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), dir.path()).unwrap())
                    .ui(ui);
            },
            None,
        );
    h.run_steps(4);
    pair_app(h.state_mut().as_mut().unwrap(), false);
    h.run_steps(4);
    h.get_by_label("Status only");
    let target = h.get_by_label("Disconnect").rect();
    h.state_mut().as_mut().unwrap().command(CommandId::Record);
    h.run_steps(4);
    h.get_by_label("Requests paused");
    let button = h.get_by_label("Disconnect");
    assert_eq!(button.rect(), target);
    button.click();
    h.run_steps(4);
    assert!(h.state().as_ref().unwrap().link.server.is_none());
}

#[test]
fn studio_rejects_transport_and_disconnect_drops_pending_input() {
    let dir = stage();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            |ui, app: &mut Option<RizzApp>| {
                app.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), dir.path()).unwrap())
                    .ui(ui);
            },
            None,
        );
    h.run_steps(4);
    let pair = pair_app(h.state_mut().as_mut().unwrap(), true);
    h.run_steps(4);
    h.state_mut().as_mut().unwrap().command(CommandId::Record);
    h.run_steps(4);
    h.get_by_label("Requests paused");
    let busy = roundtrip(&pair, json!({"action":"play"}), || h.run_steps(1));
    assert_eq!(busy["error"]["code"], "busy");
    let mut socket = connect(&pair);
    writeln!(
        socket,
        "{}",
        json!({"action":"play", "version":1, "token":pair["token"]})
    )
    .unwrap();
    h.key_press_modifiers(Modifiers::CTRL | Modifiers::ALT, Key::D);
    h.run_steps(4);
    let app = h.state().as_ref().unwrap();
    assert!(app.link.server.is_none());
    assert!(!app.session.engine().playing);
}

#[test]
fn pairing_and_status_are_private_fresh_and_read_only() {
    let dir = stage();
    let mut app = RizzApp::null_audio(&Context::default(), dir.path()).unwrap();
    let pair = pair_app(&mut app, false);
    let path = dir.path().join("Link/fresh.json");
    assert_eq!(pair.as_object().unwrap().len(), 3);
    let token = pair["token"].as_str().unwrap();
    assert_eq!(token.len(), 32);
    assert_eq!(uuid::Uuid::parse_str(token).unwrap().get_version_num(), 4);
    assert!(Server::start(&app.session, &path, true, false).is_err());
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
        pair
    );
    assert!(Server::start(&app.session, &dir.path().join("outside.json"), true, false).is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
        assert_eq!(
            path.parent().unwrap().metadata().unwrap().mode() & 0o777,
            0o700
        );
    }
    let s = &mut app.session;
    let server = app.link.server.as_mut().unwrap();
    s.tick().unwrap();
    server.poll(s, true);
    let res = roundtrip(&pair, json!({"action":"status"}), || server.poll(s, true));
    let status = &res["status"];
    assert_eq!(res["accepted"], false);
    assert_eq!(status["playing"], false);
    assert_eq!(status["position_ticks"], 0);
    assert_eq!(status["sample_rate"], s.engine().sample_rate);
    assert_eq!(status["tempo_bpm"], s.doc().tempo_bpm);
    assert_eq!(status["track_count"], s.doc().tracks.len());
    assert_eq!(status["null_audio"], true);
    assert_eq!(status["transport_allowed"], false);
    assert!(!res.to_string().contains(dir.path().to_str().unwrap()));
    for (request, code) in [
        (json!({"action":"play"}), "transport_denied"),
        (json!({"action":"status","token":"wrong"}), "unauthorized"),
        (json!({"action":"record"}), "invalid_request"),
        (
            json!({"action":"status","path":"private"}),
            "invalid_request",
        ),
        (json!({"action":"status","ticks":null}), "invalid_request"),
        (
            json!({"action":"seek","ticks":1000000001}),
            "invalid_request",
        ),
        (json!({"action":"seek","ticks":1.0}), "invalid_request"),
        (json!({"action":"seek"}), "invalid_request"),
    ] {
        let reply = roundtrip(&pair, request, || server.poll(s, true));
        assert_eq!(reply["error"]["code"], code);
    }
    let mut client = connect(&pair);
    client.write_all(&[b' '; 16384]).unwrap();
    let reply: Value = serde_json::from_reader(client).unwrap();
    assert_eq!(reply["error"]["code"], "invalid_request");
    s.tick().unwrap();
    assert!(!s.engine().playing);
}

#[test]
fn pause_holds_the_observed_tick_and_stop_returns_to_the_resume_point() {
    let dir = stage();
    let mut app = RizzApp::null_audio(&Context::default(), dir.path()).unwrap();
    let pair = pair_app(&mut app, true);
    let s = &mut app.session;
    let server = app.link.server.as_mut().unwrap();
    s.tick().unwrap();
    server.poll(s, true);
    let mut send = |request| {
        let reply = roundtrip(&pair, request, || {
            server.poll(s, true);
            s.tick().unwrap();
        });
        assert_eq!(reply["ok"], true);
        reply["status"].clone()
    };
    fn wait(send: &mut impl FnMut(Value) -> Value, playing: bool, min_tick: i64) -> Value {
        let start = Instant::now();
        loop {
            let status = send(json!({"action":"status"}));
            if status["playing"] == playing
                && status["position_ticks"].as_i64().unwrap() >= min_tick
            {
                break status;
            }
            assert!(start.elapsed() < Duration::from_secs(3), "{status}");
        }
    }
    send(json!({"action":"seek", "ticks":3840}));
    wait(&mut send, false, 3840);
    send(json!({"action":"play"}));
    wait(&mut send, true, 4800);
    let paused = send(json!({"action":"pause"}));
    let held = paused["position_ticks"].as_i64().unwrap();
    assert!(held >= 4800);
    assert_eq!(wait(&mut send, false, 0)["position_ticks"], held);
    assert_eq!(send(json!({"action":"status"}))["position_ticks"], held);
    send(json!({"action":"play"}));
    wait(&mut send, true, held + 960);
    send(json!({"action":"stop"}));
    assert_eq!(wait(&mut send, false, 0)["position_ticks"], held);
}

#[test]
fn null_transport_is_observed_and_stale_requests_never_play() {
    let dir = stage();
    let mut app = RizzApp::null_audio(&Context::default(), dir.path()).unwrap();
    let pair = pair_app(&mut app, true);
    let s = &mut app.session;
    let server = app.link.server.as_mut().unwrap();
    s.tick().unwrap();
    server.poll(s, true);
    let expired = roundtrip(&pair, json!({"action":"play"}), || {});
    assert_eq!(expired["error"]["code"], "timeout");
    server.poll(s, true);
    assert!(!s.audio.pending());
    let busy = roundtrip(&pair, json!({"action":"play"}), || server.poll(s, false));
    assert_eq!(busy["error"]["code"], "busy");
    server.poll(s, true);
    assert!(!s.audio.pending());
    for (request, playing) in [
        (json!({"action":"seek","ticks":960}), false),
        (json!({"action":"play"}), true),
        (json!({"action":"pause"}), false),
        (json!({"action":"stop"}), false),
    ] {
        let reply = roundtrip(&pair, request, || {
            server.poll(s, true);
            s.tick().unwrap();
        });
        assert_eq!(reply["accepted"], true);
        // Let the real null driver consume the request independently of the
        // UI response; the callback cadence can lag under test runner load.
        let start = Instant::now();
        while s.engine().playing != playing
            || (reply["action"] == "seek" && s.engine().position_samples == 0)
        {
            assert!(start.elapsed() < Duration::from_secs(2));
            thread::sleep(Duration::from_millis(5));
        }
        let observed = roundtrip(&pair, json!({"action":"status"}), || server.poll(s, true));
        assert_eq!(observed["status"]["playing"], playing);
        if reply["action"] == "seek" {
            assert_eq!(observed["status"]["position_ticks"], 960);
        }
    }
    assert!(!s.is_dirty());
    s.new_confirmed().unwrap();
    assert!(!server.active(s));
    app.link.poll(&Context::default(), s, true);
    assert!(app.link.server.is_none());
}
