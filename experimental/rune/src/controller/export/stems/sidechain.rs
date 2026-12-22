//! The detector, the post-fader stem and the final mix can each hear a
//! different signal. Exercise the published WAVs as well as the report.
use super::super::tests::Folder;
use super::{DocumentController, ExportProgress, WavDepth, WavRange};
use crate::mixer::{Action, Duck};
use anyhow::Result;
use rizz_core::{BuiltinKind, TrackId, edit::DeviceTarget};
use rizz_media::decode_file;

const KEY: &str = "01 - Key.wav";
const BED: &str = "02 - Bed.wav";

fn session(folder: &Folder) -> Result<(DocumentController, TrackId, TrackId)> {
    let path = DocumentController::create(&folder.0.join("Duck.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    ctl.set_tempo(120.)?;
    ctl.set_master_volume(0.)?;
    assert_eq!(ctl.render_rate(), 48_000);
    let key = ctl.project().tracks()[0].id();
    ctl.rename_track(key, "Key")?;
    let bed = ctl.add_track("Bed")?;
    // Key only on L, continuous bed only on R. Opposite signs distinguish
    // the last sample of the long trigger from the short retrigger.
    for (track, name) in [(key, "Trigger.wav"), (bed, "Signal.wav")] {
        let wav = folder.0.join(name);
        let mut writer = hound::WavWriter::create(
            &wav,
            hound::WavSpec {
                channels: 2,
                sample_rate: 48_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )?;
        for frame in 0..12_000 {
            let trigger = match frame {
                1200..=5880 => 24_576i16,
                6080..=6143 => -16_384,
                _ => 0,
            };
            writer.write_sample(if track == key { trigger } else { 0 })?;
            writer.write_sample(if track == bed { 8192i16 } else { 0 })?;
        }
        writer.finalize()?;
        ctl.import_audio(&wav, track, 0)?;
    }
    Ok((ctl, key, bed))
}

fn duck(ctl: &mut DocumentController, bed: TrackId, key: TrackId, pre: bool) -> Result<()> {
    let intent = ctl
        .mixer_strips()
        .iter()
        .find(|s| s.track == bed)
        .unwrap()
        .intent(Action::Duck(Duck {
            source: Some(key),
            amount_db: 18.,
            attack_ms: 6.,
            release_ms: 140.,
            muted_trigger: pre,
        }))
        .expect("valid detector change");
    ctl.apply_mixer_intent(intent)?;
    Ok(())
}

struct Delivery {
    key: Vec<f32>,
    bed: Vec<f32>,
}

// All deliveries below either mute the key or solo the bed. The key must
// never reach the master, even when its post-fader tap is open for the bed.
fn deliver(
    ctl: &DocumentController,
    folder: &Folder,
    range: WavRange,
    silent: &[&str],
) -> Result<Delivery> {
    let progress = ExportProgress::default();
    let set = ctl
        .export_delivery_tracked_to(&folder.0, range, WavDepth::Float32, progress.clone())?
        .join()
        .expect("delivery worker")?;
    assert_eq!(progress.completed_silent_stems().unwrap(), silent);
    let key = decode_file(&set.join(KEY))?.buffer;
    let bed = decode_file(&set.join(BED))?.buffer;
    let master = decode_file(&set.join("Master.wav"))?.buffer;
    let (start, end) = range.bounds(ctl.project())?;
    let frames = (end.get() - start.get()) as usize * 25;
    for audio in [&key, &bed, &master] {
        assert_eq!(
            (audio.frames(), audio.num_channels(), audio.sample_rate()),
            (frames, 2, 48_000)
        );
    }
    assert!(key.channel(1).iter().all(|&x| x == 0.));
    assert!(bed.channel(0).iter().all(|&x| x == 0.));
    assert!(
        master.channel(0).iter().all(|&x| x == 0.),
        "key leaked to master"
    );
    assert_eq!(master.channel(1), bed.channel(1));
    assert!(bed.channel(1).iter().any(|&x| x > 1e-4));
    Ok(Delivery {
        key: key.channel(0).to_vec(),
        bed: bed.channel(1).to_vec(),
    })
}

#[test]
fn muted_pre_key_ducks_but_both_muted_taps_export_silent() -> Result<()> {
    let folder = Folder::new()?;
    let (mut ctl, key, bed) = session(&folder)?;
    ctl.set_mute(key, true)?;
    let dry = deliver(&ctl, &folder, WavRange::Song, &[KEY])?;
    duck(&mut ctl, bed, key, false)?;
    let post = deliver(&ctl, &folder, WavRange::Song, &[KEY])?;
    duck(&mut ctl, bed, key, true)?;
    let pre = deliver(&ctl, &folder, WavRange::Song, &[KEY])?;
    for take in [&dry, &post, &pre] {
        assert!(take.key.iter().all(|&x| x == 0.));
    }
    assert_eq!(post.bed, dry.bed);
    assert_eq!(&pre.bed[..1200], &dry.bed[..1200]);
    for i in 3000..5000 {
        assert!(
            pre.bed[i] > 0. && pre.bed[i] < 0.5 * dry.bed[i],
            "frame {i}"
        );
    }
    Ok(())
}

#[test]
fn solo_required_post_key_has_a_stem_but_no_dry_master_path() -> Result<()> {
    let folder = Folder::new()?;
    let (mut ctl, key, bed) = session(&folder)?;
    ctl.set_solo(bed, true)?;
    let unrelated = deliver(&ctl, &folder, WavRange::Song, &[KEY])?;
    assert!(unrelated.key.iter().all(|&x| x == 0.));
    duck(&mut ctl, bed, key, false)?;
    let required = deliver(&ctl, &folder, WavRange::Song, &[])?;
    assert!(required.key[3000..5000].iter().all(|&x| x > 0.1));
    assert!(required.bed[4000] > 0. && required.bed[4000] < unrelated.bed[4000] * 0.5);
    ctl.set_mute(key, true)?;
    let muted = deliver(&ctl, &folder, WavRange::Song, &[KEY])?;
    assert!(muted.key.iter().all(|&x| x == 0.));
    assert_eq!(muted.bed, unrelated.bed);
    Ok(())
}

#[test]
fn compensated_solo_key_is_classified_after_both_trim_edges() -> Result<()> {
    let folder = Folder::new()?;
    let (mut ctl, key, bed) = session(&folder)?;
    duck(&mut ctl, bed, key, false)?;
    ctl.set_solo(bed, true)?;
    let reference = deliver(&ctl, &folder, WavRange::Song, &[])?;

    // The dry Shaper delays the bed internally. The detector must align
    // with it, while the exporter must delay only the earlier key tap.
    let target = DeviceTarget::Track(bed);
    let shaper = ctl.insert_builtin(target, 0, BuiltinKind::Shaper)?;
    ctl.set_builtin_param(target, shaper, "mix", 0.)?;
    let plan = ctl.wav_snapshot().plan(None)?;
    assert_eq!(plan.output_latency(), 120);
    assert_eq!(plan.post_fader_delay(key), Some(120));
    assert_eq!(plan.post_fader_delay(bed), Some(0));

    // At 25 frames/tick the last positive sample moves 5880 -> 6000,
    // and the first negative sample moves 6080 -> 6200. The first cut is
    // silent before compensation but gains one sample; the second contains
    // raw key signal yet delivers none. The next cut starts on the retrigger.
    for (from, to, silent) in [(240, 243, false), (241, 248, true), (248, 249, false)] {
        let cut = deliver(
            &ctl,
            &folder,
            WavRange::Ticks(from, to),
            if silent { &[KEY] } else { &[] },
        )?;
        let start = from as usize * 25 - 120;
        let end = to as usize * 25 - 120;
        let raw = &reference.key[start + 120..end + 120];
        assert_eq!(raw.iter().any(|&x| x != 0.), silent);
        assert_eq!(cut.key, &reference.key[start..end]);
        assert_eq!(cut.bed, &reference.bed[start..end]);
        match from {
            240 => {
                assert!(cut.key[0] > 0.1);
                assert!(cut.key[1..].iter().all(|&x| x == 0.));
            }
            241 => {
                assert!(cut.key.iter().all(|&x| x == 0.));
                // The detector still remembers the pre-roll trigger.
                assert!(
                    cut.bed
                        .iter()
                        .all(|&x| x > 0. && x < reference.bed[900] * 0.5)
                );
            }
            _ => assert!(cut.key.iter().all(|&x| x < -0.1)),
        }
    }
    Ok(())
}
