//! Q7 recording acceptance: punch bars 3–7 at 120 BPM / 48 kHz, four passes,
//! with count-in Off / 1 / 2 bars, clean silence sidecar, and one explicit gap.
use super::*;

const BAR_FRAMES: usize = 96_000;
const PASS_FRAMES: usize = 384_000;
const PASSES: usize = 4;
const TAKE_FRAMES: usize = PASS_FRAMES * PASSES;
const PUNCH: (i64, i64) = (7_680, 23_040);
const DESTINATION_TICK: i64 = 7_680;
const GAP_START: usize = 192_000;
const GAP_LEN: usize = 37;

fn punch_plan(count_bars: u8) -> Plan {
    let mut prefs = Preferences {
        punch: Some(PUNCH),
        extra_passes: (PASSES - 1) as u16,
        ..Default::default()
    };
    prefs.click.count_bars = count_bars;
    let plan = Plan::new(&prefs, 48_000, 120., 0).unwrap();
    assert_eq!(plan.at, DESTINATION_TICK);
    assert_eq!(plan.ticks, DESTINATION_TICK);
    assert_eq!(plan.spec.sample_rate, 48_000);
    assert_eq!(plan.skip, 0);
    assert_eq!(plan.bars, 0);
    assert_eq!(plan.lengths, vec![PASS_FRAMES as u32; PASSES]);
    assert_eq!(plan.frames as usize, TAKE_FRAMES);
    assert_eq!(
        plan.count_in.frames as usize,
        usize::from(count_bars) * BAR_FRAMES
    );
    assert_eq!(
        plan.map.ticks_to_samples(Ticks(DESTINATION_TICK)).0,
        192_000
    );
    plan
}

fn check_files(files: &[Saved], ticks: i64, map: ConstantTempoMap) {
    assert_eq!(files.len(), PASSES);
    assert_eq!(map.ticks_to_samples(Ticks(ticks)).0, 192_000);
    for (i, file) in files.iter().enumerate() {
        assert_eq!(file.pass, i + 1);
        assert_eq!(file.passes, PASSES);
        assert_eq!(file.status, TakeStatus::Saved);
        assert_eq!(file.frames as usize, PASS_FRAMES);
        assert_eq!(file.spec.sample_rate, 48_000);
        assert_eq!(file.ticks, DESTINATION_TICK);
        assert_eq!(file.part.offset, 0);
        assert_eq!(file.part.capture_ns, None);
    }
}

#[test]
fn punch_bars_three_to_seven_clean_count_ins_have_no_sidecar() {
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 48_000).unwrap();
    for count_bars in [0, 1, 2] {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let plan = punch_plan(count_bars);
        let lead = plan.count_in.frames as usize;
        assert_eq!(lead, usize::from(count_bars) * BAR_FRAMES);
        let (mut tap, mut sink) = fixture(dir.path(), plan, BAR_FRAMES + 100);
        let mut chunk = vec![0f32; BAR_FRAMES];
        let mut pos = 0;
        while pos < lead + TAKE_FRAMES {
            let n = (lead + TAKE_FRAMES - pos).min(BAR_FRAMES);
            for (j, sample) in chunk[..n].iter_mut().enumerate() {
                let at = pos + j;
                *sample = if at < lead {
                    -((at + 1) as f32)
                } else {
                    ((at - lead + 1) as f32)
                };
            }
            let ns = pos as u64 * 1_000_000_000 / 48_000;
            assert_no_alloc(|| tap.packet(&chunk[..n], 1, ns, Some(0)));
            sink.drain().unwrap();
            pos += n;
        }
        assert!(tap.live.stop.load(Relaxed));
        assert_eq!(tap.live.frames.load(Relaxed) as usize, TAKE_FRAMES);
        let batch = finish(tap, sink).unwrap();
        assert!(batch.fault.is_none());
        check_files(&batch.files, batch.delivery().unwrap().1, map);
        for file in &batch.files {
            assert!(file.part.silence.is_empty());
            let sidecar = file.path.with_extension("take.json");
            assert!(!sidecar.exists(), "{sidecar:?}");
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), PASSES);
        let wav = samples(&batch.files);
        assert_eq!(wav.len(), TAKE_FRAMES);
        for (i, &value) in wav.iter().enumerate() {
            assert_eq!(value, (i + 1) as f32, "count-in {count_bars}, frame {i}");
        }
    }
}

#[test]
fn punch_faulted_explicit_gap_matches_sidecar_and_samples() {
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 48_000).unwrap();
    for count_bars in [0, 1, 2] {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let plan = punch_plan(count_bars);
        let lead = plan.count_in.frames as usize;
        let (mut tap, mut sink) = fixture(dir.path(), plan, BAR_FRAMES + 100);
        let mut chunk = vec![0f32; BAR_FRAMES];
        let before = lead + GAP_START;
        let mut pos = 0;
        while pos < before {
            let n = (before - pos).min(BAR_FRAMES);
            for (j, sample) in chunk[..n].iter_mut().enumerate() {
                let at = pos + j;
                *sample = if at < lead {
                    -((at + 1) as f32)
                } else {
                    ((at - lead + 1) as f32)
                };
            }
            let ns = pos as u64 * 1_000_000_000 / 48_000;
            assert_no_alloc(|| tap.packet(&chunk[..n], 1, ns, Some(0)));
            sink.drain().unwrap();
            pos += n;
        }
        let suffix = TAKE_FRAMES - GAP_START - GAP_LEN;
        let mut done = 0;
        while done < suffix {
            let n = (suffix - done).min(BAR_FRAMES);
            for (j, sample) in chunk[..n].iter_mut().enumerate() {
                let at = GAP_START + GAP_LEN + done + j;
                *sample = (at + 1) as f32;
            }
            let lost = if done == 0 { GAP_LEN as u64 } else { 0 };
            let ns = (pos + done) as u64 * 1_000_000_000 / 48_000;
            assert_no_alloc(|| tap.packet(&chunk[..n], 1, ns, Some(lost)));
            sink.drain().unwrap();
            done += n;
        }
        let warning = tap.live.warning().unwrap();
        assert!(
            warning.contains("Input loss at take frame 192000"),
            "{warning}"
        );
        assert!(tap.live.stop.load(Relaxed));
        let batch = finish(tap, sink).unwrap();
        assert!(batch.fault.is_none());
        check_files(&batch.files, batch.delivery().unwrap().1, map);
        assert_eq!(
            batch.files[0].part.silence,
            [(GAP_START as u32, GAP_LEN as u32)]
        );
        for file in &batch.files[1..] {
            assert!(file.part.silence.is_empty());
        }
        let sidecar = batch.files[0].path.with_extension("take.json");
        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(&sidecar).unwrap()).unwrap();
        let entries = report.as_array().unwrap();
        assert_eq!(entries.len(), PASSES);
        assert_eq!(
            entries[0]["part"]["silence"],
            serde_json::json!([[GAP_START, GAP_LEN]])
        );
        assert_eq!(entries[0]["pass"], 1);
        assert_eq!(entries[0]["tick"], DESTINATION_TICK);
        assert_eq!(entries[0]["rate"], 48_000);
        assert_eq!(entries[0]["frames"], PASS_FRAMES);
        for (entry, file) in entries[1..].iter().zip(&batch.files[1..]) {
            assert_eq!(entry["part"]["silence"], serde_json::json!([]));
            assert_eq!(entry["pass"], file.pass);
            assert_eq!(entry["tick"], DESTINATION_TICK);
            assert_eq!(entry["frames"], PASS_FRAMES);
        }
        let wav = samples(&batch.files);
        assert_eq!(wav.len(), TAKE_FRAMES);
        let gap = GAP_START..GAP_START + GAP_LEN;
        for (i, &value) in wav.iter().enumerate() {
            let want = if gap.contains(&i) {
                0.0
            } else {
                (i + 1) as f32
            };
            assert_eq!(value, want, "count-in {count_bars}, frame {i}");
        }
    }
}
