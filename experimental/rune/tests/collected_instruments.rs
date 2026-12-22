//! R-FILE-05 / R-MEDIA-02: move a live, unsaved instrument arrangement and
//! take both the source tree and the collection's absolute paths offline.
#![cfg(feature = "manifold-experimental")]

use anyhow::{Context, Result, bail};
use rizz_core::{ConstantTempoMap, Ticks, TimeMap, TrackId};
use rizz_persist::paths::{MediaLocation, canonical_path, hash_file, resolve_verified_media};
use rizzdaw_rune::controller::{
    Controller, MidiNote,
    export::{WavDepth, WavRange},
    forge::live_midi,
    manifold::{
        self, Instrument, Source,
        grain_voice::{GrainVoice, print},
        granular::GrainSource,
        score::Note,
    },
};
use std::{fs, path::Path, sync::Arc};

const END: i64 = 3840;
const BUDGET: u64 = 16 << 20;

fn strings(ctl: &Controller, id: TrackId) -> Result<Instrument> {
    let Source::Native(part) = manifold::inspect(ctl.project(), id, true)? else {
        bail!("missing native Strings source")
    };
    Ok(part)
}

fn print_strings(ctl: &mut Controller, id: TrackId) -> Result<()> {
    let request = ctl.prepare_manifold_print(id, strings(ctl, id)?.instance(), END)?;
    ctl.commit_manifold_print(request.render_native()?)?;
    Ok(())
}

// Import from outside the project directory so the original recording starts
// with no relative link. Only the imported grain print should sound in the mix.
fn cloud(ctl: &mut Controller, path: &Path) -> Result<(GrainSource, Vec<f32>)> {
    let rate = ctl.render_rate();
    let mut writer = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: 2,
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )?;
    for i in 0..rate {
        let phase = std::f32::consts::TAU * 220. * i as f32 / rate as f32;
        writer.write_sample(0.12 * phase.sin())?;
        writer.write_sample(0.09 * phase.cos())?;
    }
    writer.finalize()?;
    let input = ctl.project().tracks()[0].id();
    let clip = ctl.import_audio(path, input, 0)?;
    ctl.set_mute(input, true)?;
    let doc = ctl.project();
    let media = &doc.media()[&doc.track(input).unwrap().clip(clip).unwrap().media()];
    assert!(media.path_relative().is_none());
    let crop = GrainSource::new(media, 137..u64::from(rate) - 311)?;
    let stereo = crop.read_stereo(doc, ctl.source(), BUDGET)?;
    let mut voice = GrainVoice::prepare(stereo.clone(), crop.rate(), rate)?;
    for (id, value) in [(0, 10.), (1, 100.), (2, 0.), (4, 0.), (7, 4.)] {
        assert!(voice.set_parameter(id, value));
    }
    let gate = print::Note {
        start: u64::from(rate) / 4,
        end: u64::from(rate) / 2,
        pitch: 60,
        velocity: 0.7,
    };
    let printed = print::write(voice, rate, &[gate], ctl.source(), doc.meta().id)?;
    let owner = ctl.add_track("Granular")?;
    ctl.import_audio(printed.import_path()?, owner, 0)?;
    Ok((crop, stereo))
}

// Independent taps prevent a working instrument from masking a silent one.
fn delivery(ctl: &Controller, parent: &Path) -> Result<Vec<String>> {
    let output = ctl
        .export_delivery_async_to(parent, WavRange::Ticks(0, END), WavDepth::Float32)?
        .join()
        .expect("delivery worker panicked")?;
    let map = ConstantTempoMap::new(ctl.project().tempo(), ctl.render_rate())?;
    let frames = u32::try_from(map.ticks_to_samples(Ticks(END)).get())?;
    let mut hashes = Vec::new();
    for (name, audible) in [
        ("Master.wav", true),
        ("01 - Audio 1.wav", false),
        ("02 - Gold Finch.wav", true),
        ("03 - Plucked String.wav", true),
        ("04 - Granular.wav", true),
    ] {
        let path = output.join(name);
        let mut reader = hound::WavReader::open(&path)?;
        assert_eq!(reader.spec().channels, 2);
        assert_eq!(reader.spec().sample_rate, ctl.render_rate());
        assert_eq!(reader.duration(), frames);
        let mut peak = 0_f32;
        for sample in reader.samples::<f32>() {
            let v = sample?;
            assert!(v.is_finite(), "nonfinite {name}");
            peak = peak.max(v.abs());
        }
        if audible {
            assert!(peak > 1e-5, "silent {name}");
        } else {
            assert_eq!(peak, 0., "muted recording leaked");
        }
        hashes.push(hash_file(&path)?);
    }
    Ok(hashes)
}

#[test]
fn relocate_live_forge_printed_strings_and_imported_granular() -> Result<()> {
    let scratch = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let root = canonical_path(scratch.path())?;
    let original = root.join("Original");
    let session = original.join("Session");
    fs::create_dir_all(&session)?;
    let path = Controller::create(&session.join("Voices.rizz"))?;
    let blank = fs::read(&path)?;
    let mut ctl = Controller::open(&path, true)?;
    let forge = ctl.add_forge_track("Gold Finch")?;
    let starter = ctl.project().track(forge).unwrap().clips()[0].clone();
    let midi = MidiNote {
        start: 480,
        duration: 960,
        key: 60,
        velocity: 110,
    };
    ctl.insert_note(&starter, midi.start, midi.key, midi.duration, midi.velocity)?;
    let id = ctl.add_manifold_track(&ctl.project().clone())?;
    let instance = strings(&ctl, id)?.instance();
    let note = Note {
        occurrence: -71,
        channel: 0,
        key: 67,
        velocity: 104,
        start: 0,
        duration: 720,
    };
    ctl.replace_manifold_notes(&ctl.project().clone(), id, instance, vec![note])?;
    print_strings(&mut ctl, id)?;
    let (crop, stereo) = cloud(&mut ctl, &original.join("Field.wav"))?;
    let before = ctl.project().clone();
    let revision = ctl.document_revision();
    let rendered = delivery(&ctl, &root)?;
    let collected = ctl.collect_copy(&root)?;
    assert!(Arc::ptr_eq(ctl.project(), &before));
    assert_eq!(ctl.document_revision(), revision);
    assert!(ctl.undo_stack().is_dirty());
    assert_eq!(ctl.source(), path);
    assert_eq!(fs::read(&path)?, blank);
    drop(ctl);

    let moved = root.join("Relocated 曲");
    fs::rename(&original, root.join("Retired"))?;
    fs::rename(collected.parent().unwrap(), &moved)?;
    let portable = moved.join("Voices.rizz");
    assert!(!path.exists() && !collected.exists());
    let mut ctl = Controller::open(&portable, true)?;
    let doc = ctl.project().clone();
    assert_eq!(doc.meta().id, before.meta().id);
    assert_eq!(doc.tracks(), before.tracks());
    assert_eq!(doc.media().len(), before.media().len());
    for (key, old) in before.media() {
        let media = &doc.media()[key];
        assert!(!Path::new(old.path_absolute()).exists());
        assert!(!Path::new(media.path_absolute()).exists());
        let relative = media
            .path_relative()
            .context("missing collected relative path")?;
        assert!(Path::new(relative).is_relative());
        let MediaLocation::Relative(member) = resolve_verified_media(media, Some(&portable))?
        else {
            bail!("{key} did not resolve relatively")
        };
        assert_eq!(member.parent(), Some(moved.join("Voices Media").as_path()));
        assert_eq!(hash_file(&member)?, old.content_hash().as_str());
        assert!(ctl.native_audio(*key).is_some());
    }
    // The recording is muted and decoded, and a finished grain print exists.
    // Neither the print nor resident PCM may stand in for the missing member.
    let recording = moved.join(doc.media()[&crop.media_id()].path_relative().unwrap());
    let offline = root.join("Offline.wav");
    fs::rename(&recording, &offline)?;
    assert!(crop.read_stereo(&doc, &portable, BUDGET).is_err());
    assert!(ctl.collect_copy(&root).is_err());
    assert!(!root.join("Voices Collected").exists());
    assert!(Controller::open(&portable, true).is_err());
    fs::rename(offline, recording)?;
    assert_eq!(crop.read_stereo(&doc, &portable, BUDGET)?, stereo);
    assert_eq!(delivery(&ctl, &root)?, rendered);
    let track = doc.track(forge).unwrap();
    assert!(live_midi(track) && track.native_instrument().unwrap().enabled);
    let phrase = track.clip(starter.id()).context("lost direct MIDI clip")?;
    assert_eq!(Controller::editable_midi_grid(track, phrase)?.notes, [midi]);
    let moved_note = MidiNote { start: 960, ..midi };
    ctl.move_note(phrase, 0, moved_note.start, moved_note.key)?;
    let printed = ctl.project().clone();
    let part = strings(&ctl, id)?;
    assert!(part.backing_current(&printed, ctl.render_rate()));
    assert_eq!(part.notes(), &[note]);
    ctl.restore_manifold_part(&printed, id, instance)?;
    let restored = ctl.project().clone();
    assert!(restored.track(id).unwrap().clips().is_empty());
    assert_eq!(strings(&ctl, id)?.notes(), &[note]);
    let changed = Note { key: 69, ..note };
    ctl.replace_manifold_notes(&restored, id, instance, vec![changed])?;
    print_strings(&mut ctl, id)?;
    let edited = moved.join("Edited.rizz");
    ctl.save_as(&edited)?;
    drop(ctl);
    let ctl = Controller::open(&edited, true)?;
    let track = ctl.project().track(forge).unwrap();
    let phrase = track.clip(starter.id()).context("lost edited phrase")?;
    assert_eq!(
        Controller::editable_midi_grid(track, phrase)?.notes,
        [moved_note]
    );
    let part = strings(&ctl, id)?;
    assert_eq!(part.instance(), instance);
    assert_eq!(part.notes(), &[changed]);
    assert!(part.backing_current(ctl.project(), ctl.render_rate()));
    let after = delivery(&ctl, &root)?;
    assert_ne!(after[2], rendered[2], "Forge edit did not reach its tap");
    assert_ne!(after[3], rendered[3], "Strings edit did not reach its tap");
    assert_eq!(after[4], rendered[4], "unrelated Grain print changed");
    Ok(())
}
