//! Q7: inspect the actual imported lanes, their WAVs and the writer sidecar.
use super::*;
use rizz_core::{Ticks, edit::EditCommand};
use rizz_ui::model::take::TakeTarget;
use rizzdaw::capture::{JourneyCapture, JourneyInput};
use serde_json::json;

pub(super) fn record(h: &mut App, target: Option<TakeTarget>, count: u8, loss: bool) {
    assert_eq!(session(h).doc().tempo_bpm, 120.0);
    assert_eq!(session(h).engine().sample_rate, 48_000);
    let marker_frames = u32::from(count) * 96_000;
    let input = JourneyInput {
        marker_frames,
        gap: loss.then_some((marker_frames + 192_000, 37)),
    };
    let mut capture = JourneyCapture::start(
        &mut h.state_mut().as_mut().unwrap().session,
        target,
        input,
        count,
        if target.is_some() { 1 } else { 4 },
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    while !capture.poll_finished(&mut h.state_mut().as_mut().unwrap().session) {
        assert!(Instant::now() < deadline, "waiting for take delivery");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    settle(h);
}

#[test]
fn q7_punch_three_to_seven_count_off_one_two_clean_and_lost() {
    for count in [0, 1, 2] {
        for loss in [false, true] {
            let case = Case::new("GUI-Q7-punch");
            let mut take = Take::arrange(&case.dir);
            take.edit(EditCommand::SetLoop {
                range: Some((Ticks(7680), Ticks(23040))),
                enabled: true,
            });
            save(&case.song(), &take.doc, &take.ext);
            let mut h = launch(&case.dir, Some(case.song()));
            let tracks = session(&h).document().tracks().len();
            record(&mut h, None, count, loss);
            let doc = session(&h).document();
            assert_eq!(doc.tracks().len(), tracks + 1);
            let lanes = doc.tracks()[tracks].clips();
            assert_eq!(lanes.len(), 4);
            let mut entries = Vec::new();
            let mut reports = Vec::new();
            for (pass, clip) in lanes.iter().enumerate() {
                // 48 kHz * 60 / (120 BPM * 960 PPQ) = 25 frames/tick.
                assert_eq!(clip.start().get() * 25, 192_000);
                assert_eq!(clip.length().get() * 25, 384_000);
                assert_eq!(clip.source_offset().get(), 0);
                let path = Path::new(doc.media()[&clip.media()].path_absolute());
                let mut wav = hound::WavReader::open(path).unwrap();
                assert_eq!(wav.spec().sample_rate, 48_000);
                assert_eq!(wav.spec().channels, 1);
                assert_eq!(wav.duration(), 384_000);
                for (i, sample) in wav.samples::<f32>().enumerate() {
                    let frame = pass * 384_000 + i;
                    let expected = if loss && (192_000..192_037).contains(&frame) {
                        0.0
                    } else {
                        (frame + 1) as f32 / 2_097_152.0
                    };
                    assert_eq!(sample.unwrap(), expected, "count {count}, frame {frame}");
                }
                let report = path.with_extension("take.json");
                if report.try_exists().unwrap() {
                    assert_eq!(pass, 0);
                    reports.push(report);
                }
                let silence = if pass == 0 {
                    json!([[192000, 37]])
                } else {
                    json!([])
                };
                entries.push(json!({
                    "wav": path.file_name().unwrap().to_str().unwrap(), "pass": pass + 1,
                    "tick": 7680, "frames": 384000, "rate": 48000,
                    "part": {"offset": 0, "capture_ns": null, "silence": silence}
                }));
            }
            assert_eq!(reports.len(), usize::from(loss));
            if loss {
                let bytes = std::fs::read(&reports[0]).unwrap();
                assert_eq!(
                    serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
                    json!(entries)
                );
            }
        }
    }
}
