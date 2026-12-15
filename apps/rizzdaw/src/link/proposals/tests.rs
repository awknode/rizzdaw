use super::*;
use crate::RizzApp;
use rizz_ui::model::ModelAction;
use rizzdaw_cli::Staging;

impl Review {
    pub(super) fn queue_test_decision(&mut self, id: Uuid, decision: Decision) {
        self.reviewing = Some(id);
        let receipt = self.receipts.iter().find(|r| r.id == id).unwrap();
        self.decision = Some(Intent {
            target: receipt.target(self.epoch),
            decision,
        });
    }
}

#[test]
fn decisions_from_other_pairings_or_targets_do_not_consume_the_receipt() {
    let (_dir, mut app, payload) = fixture();
    let s = &mut app.session;
    let mut review = Review::new();
    let id = Uuid::new_v4();
    let before = s.document().clone();
    let undo = s.undo_len();
    assert_eq!(
        review.execute(s, Request::Submit(review.epoch, id, payload))["state"],
        "pending"
    );
    let key = review.receipts[0].target(review.epoch);
    review.reviewing = Some(id);
    for target in [
        Target {
            pairing: key.pairing ^ 1,
            ..key
        },
        Target {
            operation: key.operation ^ 1,
            ..key
        },
        Target {
            generation: key.generation ^ 1,
            ..key
        },
        Target {
            clip: ClipId::new(),
            ..key
        },
    ] {
        review.decision = Some(Intent {
            target,
            decision: Decision::Accept,
        });
        review.decide(s, true);
        assert_eq!(review.pending_count(), 1);
        assert_eq!(s.undo_len(), undo);
        assert!(std::sync::Arc::ptr_eq(&before, s.document()));
    }
    review.queue_test_decision(id, Decision::Reject);
    review.decide(s, true);
    assert!(matches!(review.receipts[0].state, State::Rejected));
    assert_eq!(s.undo_len(), undo);

    let next = Uuid::new_v4();
    assert_eq!(
        review.execute(s, Request::Submit(review.epoch, next, payload))["state"],
        "pending"
    );
    review.reviewing = Some(next);
    review.prepare = Some(next);
    review.poll_preview(s, true, &mut Default::default());
    assert!(review.preview.is_some());
    review.decision = Some(Intent {
        target: key,
        decision: Decision::Accept,
    });
    review.decide(s, true);
    assert_eq!(review.reviewing, Some(next));
    assert!(review.preview.is_some());
    assert_eq!(review.pending_count(), 1);
    assert_eq!(s.undo_len(), undo);
    review.cancel_preview();
}

#[test]
fn selection_is_paged_and_redacted() {
    use rizz_core::{Clip, Ticks, edit::EditCommand};
    use rizz_ui::model::Selection;
    let (_dir, mut app, payload) = fixture();
    let session = &mut app.session;
    let track = session.document().tracks()[0].id();
    let media = session.document().tracks()[0].clips()[0].media();
    let mut clips = vec![payload.target];
    for n in 1..=16 {
        let id = ClipId::new();
        let clip = Clip::new(id, media, Ticks(2000 * n), Ticks(960))
            .unwrap()
            .with_name("private.wav");
        session
            .apply(ModelAction::Edit(EditCommand::AddClip { track, clip }))
            .unwrap();
        clips.push(id);
    }
    session
        .apply(ModelAction::Select(Selection {
            clips,
            track: Some(track),
        }))
        .unwrap();
    let mut review = Review::new();
    let epoch = review.epoch;
    let first = review.execute(session, Request::Page(epoch, 0, None));
    assert_eq!(first["items"].as_array().unwrap().len(), 16);
    assert_eq!(first["next_offset"], 16);
    assert!(first.to_string().len() < 16384);
    assert!(!first.to_string().contains("private"));
    let snapshot: Uuid = serde_json::from_value(first["snapshot"].clone()).unwrap();
    let next = || Request::Page(epoch, 16, Some(snapshot));
    let last = review.execute(session, next());
    assert_eq!(last["items"].as_array().unwrap().len(), 1);
    assert!(last["next_offset"].is_null());
    assert_eq!(first["generation"], last["generation"]);
    let mut changed = session.selection();
    changed.clips.remove(0);
    session.apply(ModelAction::Select(changed)).unwrap();
    assert_eq!(review.execute(session, next())["error"]["code"], "stale");
    review.execute(session, Request::Page(epoch, 0, None));
    assert_eq!(review.execute(session, next())["error"]["code"], "stale");
}

#[test]
fn proposal_wire_is_strict_and_has_no_decision_verb() {
    let mut wire = json!({"version":1,"token":"private","action":"propose","capability":"clip_gain.v1",
        "params":{"epoch":Uuid::new_v4(),"operation_id":Uuid::new_v4(),"expected_generation":1,"target":ClipId::new(),"gain_db":-3}});
    let valid = |v: &Value| Request::parse(v.to_string().as_bytes(), "private").is_ok();
    assert!(valid(&wire));
    for value in [json!(-120), json!(24), json!("-inf")] {
        wire["params"]["gain_db"] = value;
        assert!(valid(&wire));
    }
    for action in [
        "accept",
        "reject",
        "preview",
        "audition",
        "play",
        "receipt",
        "selection",
        "negotiate",
    ] {
        wire["action"] = json!(action);
        assert!(!valid(&wire));
    }
    wire["action"] = json!("propose");
    for value in [
        json!(-120.0000001),
        json!(24.0000001),
        json!(null),
        json!(true),
        json!("0"),
    ] {
        wire["params"]["gain_db"] = value;
        assert!(!valid(&wire));
    }
    wire["params"]["gain_db"] = json!(1);
    let duplicate = wire
        .to_string()
        .replace("\"gain_db\":1", "\"gain_db\":1,\"gain_db\":2");
    assert!(Request::parse(duplicate.as_bytes(), "private").is_err());
    wire["params"]["approve"] = json!(true);
    assert!(!valid(&wire));
}

#[test]
fn retained_ids_cannot_be_evicted_into_a_new_edit() {
    let (_dir, app, payload) = fixture();
    let mut review = Review::new();
    let epoch = review.epoch;
    let request = |i| Request::Submit(epoch, Uuid::from_u128(i), payload);
    for i in 1..=128 {
        assert_eq!(review.execute(&app.session, request(i))["state"], "pending");
        review.receipts.last_mut().unwrap().state = State::Rejected;
    }
    assert_eq!(
        review.execute(&app.session, request(129))["error"]["code"],
        "queue_full"
    );
    assert_eq!(
        review.execute(&app.session, request(1))["state"],
        "rejected"
    );
    assert!(std::mem::size_of::<Receipt>() <= 256);
}

pub(super) fn fixture() -> (Staging, RizzApp, Payload) {
    let dir = Staging::new(&std::env::temp_dir()).unwrap();
    let mut app = RizzApp::null_audio(&egui::Context::default(), dir.path()).unwrap();
    let session = &mut app.session;
    super::super::tests::import(session, &dir.path().join("private.wav"));
    let payload = Payload {
        generation: session.edit_generation().unwrap(),
        target: session.selection().clips[0],
        gain: -3.,
    };
    (dir, app, payload)
}

#[test]
fn pairing_expiry_caps_worker_and_player_and_blocks_local_accept() {
    let (_dir, mut app, payload) = fixture();
    let s = &mut app.session;
    let before = s.document().clone();
    let undo = s.undo_len();
    let expires = Instant::now() + Duration::from_secs(10);
    let mut review = Review::paired(expires);
    let id = Uuid::new_v4();
    let request = Request::Submit(review.epoch, id, payload);
    assert_eq!(review.execute(s, request)["state"], "pending");
    assert!(matches!(review.receipts[0].state, State::Pending {until, ..} if until == expires));
    review.reviewing = Some(id);
    review.prepare = Some(id);
    review.poll_preview(s, true, &mut Default::default());
    assert!(review.preview.is_some());
    review.queue_test_decision(id, Decision::Accept);
    // Simulate crossing the deadline after the initial server.active check.
    if let State::Pending { until, .. } = &mut review.receipts[0].state {
        *until = Instant::now();
    }
    review.decide(s, true);
    assert!(matches!(review.receipts[0].state, State::Expired));
    assert!(review.preview.is_none());
    assert_eq!(s.undo_len(), undo);
    assert!(std::sync::Arc::ptr_eq(&before, s.document()));
}

#[test]
fn generation_not_pointer_and_busy_rechecks() {
    let (_dir, mut app, payload) = fixture();
    let mut review = Review::new();
    let session = &mut app.session;
    let epoch = review.epoch;
    let id = Uuid::new_v4();
    let submit = || Request::Submit(epoch, id, payload);
    let baseline = session.document().clone();
    let undo = session.undo_len();
    assert_eq!(review.execute(session, submit())["state"], "pending");
    review.queue_test_decision(id, Decision::Accept);
    review.decide(session, false);
    assert_eq!(review.pending_count(), 1);
    session
        .apply(ModelAction::BeginGesture("local".into()))
        .unwrap();
    assert_eq!(
        review.execute(session, Request::Page(epoch, 0, None))["error"]["code"],
        "busy"
    );
    review.queue_test_decision(id, Decision::Accept);
    review.decide(session, true);
    session.apply(ModelAction::EndGesture).unwrap();
    let command = plan(session, payload).unwrap().command().unwrap();
    session.apply(ModelAction::Edit(command)).unwrap();
    session.apply(ModelAction::Undo).unwrap();
    session.tick().unwrap();
    assert!(std::sync::Arc::ptr_eq(&baseline, session.document()));
    assert_ne!(session.edit_generation(), Some(payload.generation));
    review.queue_test_decision(id, Decision::Accept);
    review.decide(session, true);
    review.refresh(session);
    assert_eq!(review.execute(session, submit())["state"], "stale");
    assert_eq!(session.undo_len(), undo);
    assert!(std::sync::Arc::ptr_eq(&baseline, session.document()));
}

#[test]
fn expiry_and_conflicts_survive_pressure_and_first_accept_invalidates_peers() {
    let (_dir, mut app, payload) = fixture();
    let mut review = Review::new();
    let session = &mut app.session;
    let epoch = review.epoch;
    let send = |i| Request::Submit(epoch, Uuid::from_u128(i), payload);
    let undo = session.undo_len();
    for i in 1..=4 {
        assert_eq!(review.execute(session, send(i))["state"], "pending");
    }
    assert_eq!(
        review.execute(session, send(5))["error"]["code"],
        "queue_full"
    );
    assert_eq!(
        review.execute(
            session,
            Request::Submit(
                epoch,
                Uuid::from_u128(1),
                Payload {
                    gain: 1.,
                    ..payload
                }
            )
        )["error"]["code"],
        "id_conflict"
    );
    if let State::Pending { until, .. } = &mut review.receipts[0].state {
        *until = Instant::now();
    }
    review.queue_test_decision(Uuid::from_u128(1), Decision::Accept);
    review.decide(session, true);
    assert_eq!(review.execute(session, send(1))["state"], "expired");
    assert_eq!(session.undo_len(), undo);
    review.queue_test_decision(Uuid::from_u128(2), Decision::Accept);
    review.decide(session, true);
    review.refresh(session);
    assert_eq!(review.execute(session, send(2))["state"], "applied");
    assert_eq!(review.execute(session, send(2))["audio"], "pending");
    assert_eq!(review.execute(session, send(3))["state"], "stale");
    assert_eq!(session.undo_len(), undo + 1);
    assert_eq!(
        Review::new().execute(session, send(2))["error"]["code"],
        "wrong_epoch"
    );
}
