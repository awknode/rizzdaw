//! Test the physical source boundary used for keys and prints. Normalized
//! spawn limits alone would not keep interpolation inside a selected crop.
use super::GrainVoice;
use crate::controller::{DocumentController, manifold::granular::GrainSource};
use anyhow::Result;
use rizz_engine::alloc_guard;
use std::ops::Range;

const REGION: Range<u64> = 1031..1288;
const NATIVE: u32 = 44_100;
const OUTPUT: u32 = 48_000;
const BUDGET: u64 = 1024 * 1024;

fn import(
    ctl: &mut DocumentController,
    name: &str,
    guard: f32,
    silent: bool,
) -> Result<GrainSource> {
    let path = ctl.source().with_file_name(name);
    let mut wav = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 2,
            sample_rate: NATIVE,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )?;
    for i in 0..4096 {
        let pair = if REGION.contains(&i) {
            let x = if silent {
                0.
            } else {
                (1 + i % 31) as f32 / 512.
            };
            [x, -0.5 * x]
        } else if i < REGION.start {
            [guard, -guard]
        } else {
            [-guard, guard]
        };
        for sample in pair {
            wav.write_sample(sample)?;
        }
    }
    wav.finalize()?;
    let track = ctl.project().tracks()[0].id();
    let tick = ctl.project().tracks()[0].clips().len() as i64 * 3840;
    let clip = ctl.import_audio(&path, track, tick)?;
    let doc = ctl.project();
    let media = doc.track(track).unwrap().clip(clip).unwrap().media();
    GrainSource::new(&doc.media()[&media], REGION)
}

fn prepare(ctl: &DocumentController, source: &GrainSource) -> Result<GrainVoice> {
    let pcm = source.read_stereo(ctl.project(), ctl.source(), BUDGET)?;
    assert_eq!(pcm.len(), 257 * 2);
    let mut voice = GrainVoice::prepare(pcm, source.rate(), OUTPUT)?;
    // Long, scattered reads must wrap even at quarter speed. Exercise both
    // the beginning and the exclusive end of a non-block-aligned crop.
    for (id, value) in [(0, 500.), (1, 100.), (2, 0.98), (4, 1.)] {
        assert!(voice.set_parameter(id, value));
    }
    Ok(voice)
}

fn strike(voice: &mut GrainVoice, midi: u8, block: usize) -> Vec<u32> {
    let mut l = vec![f32::NAN; 8192];
    let mut r = l.clone();
    alloc_guard::assert_no_alloc(|| {
        voice.note_on(midi, 0.65);
        for (left, right) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
            voice.render(left, right);
        }
    });
    assert!(l.iter().chain(&r).all(|x| x.is_finite()));
    l.into_iter().chain(r).map(f32::to_bits).collect()
}

#[test]
fn verified_crop_replays_after_reopen_without_neighbor_bleed() -> Result<()> {
    assert!(alloc_guard::is_installed());
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let path = DocumentController::create(&folder.path().join("Original.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    let source = import(&mut ctl, "Source.wav", 0.875, false)?;
    let other = import(&mut ctl, "Opposite.wav", -0.875, false)?;
    let silent = import(&mut ctl, "Silent.wav", 0.875, true)?;
    let wire = serde_json::to_vec(&source)?;
    let mut first = prepare(&ctl, &source)?;
    let original = strike(&mut first, 60, 512);
    let saved = folder.path().join("Reopened.rizz");
    ctl.save_as(&saved)?;
    drop(ctl);
    let ctl = DocumentController::open(saved, true)?;
    let restored: GrainSource = serde_json::from_slice(&wire)?;
    assert_eq!(restored, source);
    for midi in [36, 60, 84] {
        let mut v = prepare(&ctl, &restored)?;
        let rendered = strike(&mut v, midi, 127);
        assert!(rendered[..8192].iter().any(|&x| f32::from_bits(x) > 0.001));
        assert!(rendered[8192..].iter().any(|&x| f32::from_bits(x) < -0.001));
        if midi == 60 {
            assert!(rendered == original, "fresh replay changed after reopen");
        }
        let opposite = strike(&mut prepare(&ctl, &other)?, midi, 8192);
        assert!(rendered == opposite, "outside audio affected MIDI {midi}");
        let zeros = strike(&mut prepare(&ctl, &silent)?, midi, 511);
        assert!(
            zeros.iter().all(|&x| f32::from_bits(x) == 0.),
            "bleed at MIDI {midi}"
        );
    }
    Ok(())
}

#[test]
fn panic_clears_grains_but_only_fresh_preparation_rewinds_spray() {
    assert!(alloc_guard::is_installed());
    let run = |block| {
        let mut v = super::voice();
        assert!(v.set_parameter(4, 1.));
        assert!(v.set_parameter(1, 100.));
        let first = strike(&mut v, 60, block);
        let (mut l, mut r) = ([1.; 512], [1.; 512]);
        alloc_guard::assert_no_alloc(|| {
            v.panic();
            v.render(&mut l, &mut r);
        });
        assert!(v.idle() && l.iter().chain(&r).all(|&x| x == 0.));
        let next = strike(&mut v, 60, block);
        assert!(next[..479].iter().all(|&x| f32::from_bits(x) == 0.));
        assert!(
            next[480..960]
                .iter()
                .any(|&x| f32::from_bits(x).abs() > 1e-5)
        );
        assert!(first != next, "panic unexpectedly reseeded spray");
        (first, next)
    };
    assert!(
        run(511) == run(128),
        "fresh preparations must replay both strikes"
    );
}
