use super::super::{Request, tests::fixture};
use super::*;
use rizz_ui::model::ModelAction;

#[test]
fn unsaved_two_track_mix_preserves_context_without_source_files_or_history() {
    let (dir, mut app, mut payload) = fixture();
    let s = &mut app.session;
    let other = dir.path().join("layer.wav");
    crate::link::tests::import(s, &other);
    std::fs::remove_file(other).unwrap();
    std::fs::remove_file(dir.path().join("private.wav")).unwrap();
    let doc = s.document().clone();
    let history = s.undo_len();
    let decodes = s.audio.cache.stats().decodes;
    payload.target = s.selection().clips[0];
    payload.generation = s.edit_generation().unwrap();
    let edit = plan(s, payload).unwrap();
    let input = Snapshot::capture(s).unwrap();
    assert!(input.clone().render(edit, &mut || true).is_err());
    let mix = input.render(edit, &mut || false).unwrap();
    let pair = mix.monitor(false).pair();
    assert_eq!(
        (pair.rate, pair.a.len(), pair.b.len()),
        (48000, 24000, 24000)
    );
    // Two identical overlapping tracks, one reduced by 3 dB. Scaling the
    // master or soloing the edited track would yield 0.70795 instead.
    for i in [1200, 12000, 22000] {
        let a = pair.a[i][0];
        let b = pair.b[i][0];
        assert!(a > 0. && (b / a - 0.853_972_9).abs() < 1e-5);
    }
    assert_eq!(s.audio.cache.stats().decodes, decodes);
    assert!(Arc::ptr_eq(s.document(), &doc));
    assert_eq!(s.undo_len(), history);
    assert_eq!(s.edit_generation(), Some(payload.generation));
}

#[test]
fn preview_requires_local_intent_and_rechecks_on_every_poll() {
    for case in [
        "busy",
        "undo",
        "selection",
        "expired",
        "evict",
        "other preview",
        "reject",
        "disconnect",
    ] {
        let (_dir, mut app, payload) = fixture();
        let s = &mut app.session;
        let mut review = Review::new();
        let mut slot = Weak::new();
        let id = Uuid::new_v4();
        let epoch = review.epoch;
        let before = s.document().clone();
        let undo = s.undo_len();
        assert_eq!(
            review.execute(s, Request::Submit(epoch, id, payload))["state"],
            "pending"
        );
        review.reviewing = Some(id);
        review.poll_preview(s, true, &mut slot);
        assert!(review.preview.is_none());
        review.prepare = Some(id);
        review.poll_preview(s, true, &mut slot);
        let stop = slot.upgrade().unwrap();
        assert!(!stop.load(Ordering::Acquire));
        match case {
            "undo" => {
                let edit = plan(s, payload).unwrap().command().unwrap();
                s.apply(ModelAction::Edit(edit)).unwrap();
                s.apply(ModelAction::Undo).unwrap();
                s.tick().unwrap();
            }
            "selection" => {
                s.apply(ModelAction::Select(Default::default())).unwrap();
            }
            "expired" => {
                if let State::Pending { until, .. } = &mut review.receipts[0].state {
                    *until = Instant::now();
                }
            }
            "evict" => s.audio.cache.evict(before.tracks()[0].clips()[0].media()),
            "other preview" => {
                review.cancel_preview();
                assert_eq!(
                    review.execute(s, Request::Poll(epoch, id))["state"],
                    "pending"
                );
            }
            "reject" => {
                review.queue_test_decision(id, rizz_ui::vm::proposal::Decision::Reject);
                review.decide(s, true);
            }
            "disconnect" => {
                drop(review);
                assert!(stop.load(Ordering::Acquire));
                continue;
            }
            _ => (),
        }
        review.refresh(s);
        review.poll_preview(s, case != "busy", &mut slot);
        assert!(review.preview.is_none(), "{case}");
        assert!(stop.load(Ordering::Acquire), "{case}");
        assert!(Arc::ptr_eq(&before, s.document()));
        assert_eq!(s.undo_len(), undo);
    }
}
