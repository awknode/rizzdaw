//! Afterglow through the public, non-realtime instrument APIs.
use std::path::Path;
use std::time::{Duration, Instant};

use egui_kittest::{Harness, kittest::Queryable};
use midly::{MidiMessage, Smf, Timing, TrackEventKind};
use rizzdaw::{midi::MidiStudio, sampler::Sampler};
use serde_json::{Value, json};

const BREAK: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/afterglow/break.wav"
);
const RATE: u32 = 48_000;

// The native import dialog isn't a public parser. Bridge this monophonic
// fixture's alternating on/off events into the public pattern snapshot.
fn glass() -> MidiStudio {
    let smf = Smf::parse(include_bytes!("../../../examples/afterglow/glass.mid")).unwrap();
    assert_eq!(smf.header.timing, Timing::Metrical(960.into()));
    let mut notes = Vec::new();
    let mut held = None;
    let mut tick = 0;
    for e in &smf.tracks[0] {
        tick += e.delta.as_int();
        if let TrackEventKind::Midi { message, .. } = e.kind {
            match message {
                MidiMessage::NoteOn { key, vel } => {
                    assert!(held.replace((tick, key, vel.as_int())).is_none());
                }
                MidiMessage::NoteOff { key, .. } => {
                    let (start, pitch, velocity) = held.take().unwrap();
                    assert_eq!(key, pitch);
                    notes.push(json!({
                        "start": start, "duration": tick - start,
                        "key": key.as_int(), "velocity": velocity,
                    }));
                }
                _ => {}
            }
        }
    }
    assert!(held.is_none());
    let mut midi = MidiStudio::default();
    let mut pattern = midi.save();
    pattern["bars"] = json!(4);
    pattern["notes"] = Value::Array(notes);
    midi.restore(&pattern).unwrap();
    assert_eq!(midi.length_ticks(), 15_360);
    let notes = midi.notes();
    assert_eq!(notes.len(), 19);
    assert_eq!(notes[0], (480, 480, 76, 94));
    assert_eq!(notes[18], (14_880, 240, 67, 72));
    midi
}

fn poll_until(s: &mut Sampler, done: impl Fn(&Sampler) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        s.poll();
        if done(s) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "decoder timeout: {:?}",
            s.source_path()
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn sliced_break(path: &Path) -> Sampler {
    let mut s = Sampler::default();
    s.load(path.to_owned());
    poll_until(&mut s, |s| s.source_path() == Some(path));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1200., 620.))
        .with_context_setup(rizz_ui::theme::install)
        .build_ui_state(|ui, s: &mut Sampler| s.ui(ui, 120., None), s);
    for control in ["Even cuts", "02\nC#4", "Pitch map", "Loop gate"] {
        h.get_by_label(control).click();
        h.run();
    }
    h.into_state()
}

fn check_phrase(pcm: &[[f32; 2]], frames: usize, start: usize, last: usize) {
    assert_eq!(pcm.len(), frames);
    assert!(pcm.iter().flatten().all(|v| v.is_finite()));
    assert!(pcm[..start].iter().all(|f| *f == [0.; 2]));
    for ch in 0..2 {
        for onset in [start, last] {
            assert!(pcm[onset..onset + 1024].iter().any(|f| f[ch].abs() > 0.01));
        }
    }
}

#[test]
fn glass_plays_the_break_and_synth_at_project_tempo() {
    let midi = glass();
    let sampler = sliced_break(Path::new(BREAK));
    for (bpm, frames, start, off, next, last) in [
        (120., 384_000, 12_000, 24_000, 30_000, 372_000),
        (60., 768_000, 24_000, 48_000, 60_000, 744_000),
    ] {
        let synth = midi.render(bpm, RATE).unwrap();
        check_phrase(&synth, frames, start, last);
        // E5 (659 Hz) over 200 ms, independent of tempo.
        let cycles = synth[start..start + 9600]
            .windows(2)
            .filter(|w| w[0][0] <= 0. && w[1][0] > 0.)
            .count();
        assert!((131..=133).contains(&cycles));

        let beat = sampler
            .render_notes(&midi.notes(), midi.length_ticks(), bpm, RATE)
            .unwrap();
        check_phrase(&beat, frames, start, last);
        assert!(beat[off - 1024..off].iter().any(|f| f[0].abs() > 0.01));
        assert!(beat[off..next].iter().all(|f| *f == [0.; 2]));
        // Slice 2 starts at WAV frame 24,000 (-5454 in mono PCM16).
        // The second note (C5) plays one octave up: +1 reads frame 24,002.
        for ch in 0..2 {
            assert!((beat[start][ch] - (-5454. / 32768.) * (94. / 127.)).abs() < 1e-6);
            assert!((beat[next + 1][ch] - (-9307. / 32768.) * (87. / 127.)).abs() < 1e-6);
        }
    }
}

#[test]
fn saved_pair_stays_offline_until_the_original_break_returns() {
    let path = std::env::temp_dir().join(format!("{}.wav", uuid::Uuid::new_v4()));
    std::fs::copy(BREAK, &path).unwrap();
    let midi = glass();
    let sampler = sliced_break(&path);
    let original = sampler
        .render_notes(&midi.notes(), midi.length_ticks(), 120., RATE)
        .unwrap();
    let bytes = serde_json::to_vec(&(midi.save(), sampler.save())).unwrap();
    std::fs::remove_file(&path).unwrap();

    let (pattern, patch): (Value, Value) = serde_json::from_slice(&bytes).unwrap();
    let mut roll = MidiStudio::default();
    roll.restore(&pattern).unwrap();
    assert_eq!(roll.notes(), midi.notes());
    let mut s = Sampler::default();
    s.restore(&patch).unwrap();
    let render = |s: &Sampler| s.render_notes(&roll.notes(), roll.length_ticks(), 120., RATE);
    assert!(render(&s).is_err());
    poll_until(&mut s, |s| {
        s.render(120., RATE).is_err_and(|e| e.contains(".wav"))
    });
    assert!(render(&s).is_err());
    assert!(s.audition(76, 94, RATE).is_empty());
    assert_eq!(s.save(), patch);

    std::fs::copy(BREAK, &path).unwrap();
    let before = s.revision();
    s.load(path.clone());
    poll_until(&mut s, |s| s.revision() != before);
    std::fs::remove_file(path).unwrap();
    assert_eq!(s.save(), patch);
    assert!(
        render(&s).unwrap() == original,
        "restored performance changed"
    );
}
