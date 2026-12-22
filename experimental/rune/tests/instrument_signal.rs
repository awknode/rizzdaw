//! PR #9, comment 7952564053. One sounding owner per session, with a
//! quarter-second leading rest at 120 BPM. Run with --nocapture for stage
//! measurements. The null driver runs the actual transport without speakers.
use anyhow::{Context, Result, ensure};
use rizz_core::{ConstantTempoMap, Ticks, TimeMap, TrackId};
use rizzdaw_rune::controller::{
    Controller,
    export::{WavDepth, WavRange},
};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

const ON: i64 = 480;
const OFF: i64 = 1440;
const END: i64 = 3840;
const RANGE: WavRange = WavRange::Ticks(0, END);
const FLOAT: WavDepth = WavDepth::Float32;

fn session() -> Result<(rizzdaw_cli::Staging, Controller)> {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let path = Controller::create(&dir.path().join("Source.rizz"))?;
    let ctl = Controller::open(path, true)?;
    Ok((dir, ctl))
}

fn clock(ctl: &Controller) -> Result<ConstantTempoMap> {
    Ok(ConstantTempoMap::new(
        ctl.project().tempo(),
        ctl.render_rate(),
    )?)
}

#[derive(Debug)]
struct Signal {
    peak: f32,
    rms: f64,
    first: Option<usize>,
}

impl Signal {
    fn measure(label: &str, stereo: &[f32]) -> Self {
        assert!(!stereo.is_empty() && stereo.len().is_multiple_of(2));
        assert!(
            stereo.iter().all(|x| x.is_finite()),
            "{label}: nonfinite PCM"
        );
        let result = Self {
            peak: stereo.iter().map(|x| x.abs()).fold(0., f32::max),
            rms: (stereo.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / stereo.len() as f64)
                .sqrt(),
            first: stereo.iter().position(|v| v.abs() > 1e-6).map(|i| i / 2),
        };
        eprintln!("{label}: {} frames {result:?}", stereo.len() / 2);
        result
    }

    fn audible(&self, map: &ConstantTempoMap) {
        let attack = map.ticks_to_samples(Ticks(ON)).get() as usize;
        let release = map.ticks_to_samples(Ticks(OFF)).get() as usize;
        assert!(self.peak > 1e-5 && self.rms > 1e-6, "silent: {self:?}");
        assert!(
            self.first.is_some_and(|i| (attack..release).contains(&i)),
            "expected first signal within gate {attack}..{release}: {self:?}"
        );
    }
}

fn wav(path: &Path, rate: u32, frames: Option<usize>) -> Result<Signal> {
    let mut reader = hound::WavReader::open(path).with_context(|| path.display().to_string())?;
    let spec = reader.spec();
    assert_eq!(
        (spec.channels, spec.sample_rate, spec.sample_format),
        (2, rate, hound::SampleFormat::Float)
    );
    let samples = reader.samples::<f32>().collect::<hound::Result<Vec<_>>>()?;
    if let Some(n) = frames {
        assert_eq!(samples.len(), n * 2, "{}", path.display());
    }
    Ok(Signal::measure(&path.display().to_string(), &samples))
}

// Record fresh track and master peaks separately. A moving playhead or a
// nonempty output file alone is not evidence of signal.
fn playback(ctl: &mut Controller, owner: TrackId) -> Result<(f32, f32)> {
    ctl.seek(0)?;
    let mut serial = ctl.telemetry().meter_serial;
    ctl.play()?;
    let start = Instant::now();
    let (mut source, mut master) = (0_f32, 0_f32);
    loop {
        let t = ctl.telemetry();
        ensure!(
            t.null_audio && !t.device_lost && !t.status.fault_reset,
            "transport fault: {:?}",
            t.status
        );
        if t.status.playing && t.meter_serial != serial {
            serial = t.meter_serial;
            if let Some(m) = t.tracks.get(&owner) {
                source = source.max(m.peak_l).max(m.peak_r);
            }
            if let Some(m) = t.master {
                master = master.max(m.peak_l).max(m.peak_r);
            }
            if t.position_ticks >= OFF + 240 {
                eprintln!(
                    "transport owner={owner} tick={} track_peak={source} master_peak={master}",
                    t.position_ticks
                );
                break;
            }
        }
        ensure!(
            start.elapsed() < Duration::from_secs(6),
            "transport timeout at {}: {:?}",
            t.position_ticks,
            t.status
        );
        thread::sleep(Duration::from_millis(4));
    }
    ctl.stop()?;
    Ok((source, master))
}

fn outputs(ctl: &Controller, owner: TrackId, dir: &Path, tag: &str) -> Result<(Signal, Signal)> {
    let doc = ctl.project();
    let index = doc
        .tracks()
        .iter()
        .position(|t| t.id() == owner)
        .context("owner missing")?;
    let track = &doc.tracks()[index];
    let route = rizz_engine::mix::v2::Patch::read(track).map_err(anyhow::Error::msg)?;
    assert_eq!(route.role, rizz_engine::mix::v2::Role::Track);
    eprintln!(
        "{tag} owner={owner} name={} mute={} solo={} pan={} volume={:?} route={}",
        track.name(),
        track.mute(),
        track.solo(),
        track.pan(),
        track.volume_db(),
        serde_json::to_string(&route)?
    );
    let frames = clock(ctl)?.ticks_to_samples(Ticks(END)).get() as usize;
    let master = ctl.export_wav_to(&dir.join(format!("{tag}.wav")), RANGE, FLOAT)?;
    let mix = wav(&master, ctl.render_rate(), Some(frames))?;
    // Exercise the standalone taps path separately from the master renderer.
    let stems = ctl
        .export_stems_async_to(dir, RANGE, FLOAT)?
        .join()
        .expect("stem worker panicked")?;
    let path = stems.join(format!("{:02} - {}.wav", index + 1, track.name()));
    for (i, other) in doc.tracks().iter().enumerate() {
        if other.id() != owner && !other.clips().is_empty() {
            assert!(other.mute(), "unexpected second sounding source");
            let muted = stems.join(format!("{:02} - {}.wav", i + 1, other.name()));
            assert_eq!(wav(&muted, ctl.render_rate(), Some(frames))?.peak, 0.);
        }
    }
    Ok((mix, wav(&path, ctl.render_rate(), Some(frames))?))
}

fn round_trip(
    mut ctl: Controller,
    owner: TrackId,
    dir: &Path,
    verify: impl Fn(&Controller) -> Result<()>,
) -> Result<()> {
    ctl.set_volume(owner, 0.)?;
    verify(&ctl)?;
    let live = playback(&mut ctl, owner)?;
    let before = outputs(&ctl, owner, dir, "before")?;
    let path = dir.join("Saved.rizz");
    ctl.save_as(&path)?;
    drop(ctl);
    let mut ctl = Controller::open(path, true)?;
    verify(&ctl)?;
    let reopened = playback(&mut ctl, owner)?;
    let after = outputs(&ctl, owner, dir, "reopened")?;
    ctl.set_volume(owner, -6.)?;
    let quieter = outputs(&ctl, owner, dir, "minus-six")?;
    ctl.set_mute(owner, true)?;
    let muted = outputs(&ctl, owner, dir, "muted")?;
    // Gather all stages before failing so a silent tap cannot mask evidence
    // from the reopened transport, upstream instrument or master.
    for (track, master) in [live, reopened] {
        assert!(
            track > 1e-5 && master > 1e-5,
            "transport peaks {track} / {master}"
        );
    }
    for (label, a, b, low, off) in [
        ("master", before.0, after.0, quieter.0, muted.0),
        ("stem", before.1, after.1, quieter.1, muted.1),
    ] {
        for signal in [&a, &b, &low] {
            signal.audible(&clock(&ctl)?);
        }
        let gain = 20. * (low.rms / b.rms).log10();
        eprintln!(
            "{label} reopened/original RMS={} fader delta={gain} dB",
            b.rms / a.rms
        );
        assert!(
            (gain + 6.).abs() < 0.15,
            "{label}: wrong owner or fader tap {gain} dB"
        );
        assert_eq!(off.peak, 0., "{label}: another source leaked through mute");
    }
    Ok(())
}

#[test]
fn gold_finch_c4_schedule_voice_transport_master_and_tap() -> Result<()> {
    use rizz_engine::{forge_node::ForgeNode, forge_patch::RecipeBanks, forge_print::BoundSource};
    let (dir, mut ctl) = session()?;
    let owner = ctl.add_forge_track("Gold Finch")?;
    let track = ctl.project().track(owner).unwrap();
    let slot_id = track.native_instrument().unwrap().id;
    let clip = track.clips()[0].clone();
    assert!(Controller::midi_grid(&clip)?.notes.is_empty());
    let empty = outputs(&ctl, owner, dir.path(), "empty-midi")?;
    assert_eq!((empty.0.peak, empty.1.peak), (0., 0.));
    ctl.insert_note(&clip, ON, 60, OFF - ON, 110)?;
    round_trip(ctl, owner, dir.path(), |ctl| {
        let doc = ctl.project();
        let track = doc.track(owner).unwrap();
        let source = &track.clips()[0];
        assert_eq!(source.id(), clip.id());
        let span = ctl.note_span(source, &[0])?;
        assert_eq!((span.playing, span.shortened), (1, 0));
        assert_eq!(span.ticks, ON..OFF);
        let slot = track
            .native_instrument()
            .context("Gold Finch lost its native slot")?;
        assert!(slot.enabled && slot.id == slot_id);
        let map = clock(ctl)?;
        let (patch, notes) =
            BoundSource::live_midi(doc, track, slot, &map, &mut RecipeBanks::default())?;
        assert_eq!(notes.len(), 1);
        let n = &notes[0];
        assert_eq!((n.key, n.velocity), (60, 110));
        assert_eq!(n.start..n.off, span.frames);
        eprintln!(
            "Gold Finch slot={slot_id} C4 velocity={} frames={:?}",
            n.velocity, span.frames
        );
        let mut node = ForgeNode::prepare(map, patch, &notes)
            .map_err(|e| anyhow::anyhow!("Gold Finch: {e:?}"))?;
        let mut pcm = Vec::new();
        for start in (0..n.off).step_by(256) {
            let positions: Vec<_> = (start..start + 256).collect();
            let (mut l, mut r) = ([0.; 256], [0.; 256]);
            node.render(&positions, &mut l, &mut r);
            pcm.extend(l.into_iter().zip(r).flat_map(|(a, b)| [a, b]));
        }
        Signal::measure("Gold Finch native voice", &pcm).audible(&clock(ctl)?);
        Ok(())
    })
}

#[cfg(feature = "manifold-experimental")]
#[test]
fn plucked_string_empty_unprinted_and_native_printed_c4() -> Result<()> {
    use rizzdaw_rune::controller::manifold::{
        self, Source,
        score::{Note, Schedule},
    };
    let (dir, mut ctl) = session()?;
    let owner = ctl.add_manifold_track(&ctl.project().clone())?;
    let snapshot = ctl.project().clone();
    let Source::Native(part) = manifold::inspect(&snapshot, owner, true)? else {
        anyhow::bail!("new Plucked String was not editable")
    };
    let instance = part.instance();
    assert!(part.notes().is_empty() && snapshot.track(owner).unwrap().clips().is_empty());
    assert!(ctl.check_manifold_print(owner, instance, END).is_err());
    // With zero notes and no dry clip there is no eligible source stem.
    assert!(ctl.export_stems_async_to(dir.path(), RANGE, FLOAT).is_err());
    let note = Note {
        occurrence: 41,
        channel: 0,
        key: 60,
        velocity: 110,
        start: ON,
        duration: OFF - ON,
    };
    ctl.replace_manifold_notes(&snapshot, owner, instance, vec![note])?;
    // Notes alone must never be silently exported as a playable part.
    assert!(ctl.play().is_err());
    let blocked = dir.path().join("unprinted.wav");
    assert!(ctl.export_wav_to(&blocked, RANGE, FLOAT).is_err());
    assert!(!blocked.exists());
    let request = ctl.prepare_manifold_print(owner, instance, END)?;
    let ready = thread::spawn(move || request.render_native())
        .join()
        .expect("String worker panicked")?;
    let clip_id = ctl.commit_manifold_print(ready)?;
    round_trip(ctl, owner, dir.path(), |ctl| {
        let doc = ctl.project();
        let Source::Native(state) = manifold::inspect(doc, owner, true)? else {
            anyhow::bail!("lost Plucked String instance")
        };
        assert_eq!(state.instance(), instance);
        assert_eq!(state.notes(), &[note]);
        assert!(state.backing_current(doc, ctl.render_rate()));
        let map = clock(ctl)?;
        let frames = map.ticks_to_samples(Ticks(END)).get() as u32;
        let schedule = Schedule::prepare(state.notes(), &map)?;
        let edges = schedule.window(0, frames);
        eprintln!("Plucked String instance={instance} edges={edges:?}");
        assert_eq!(edges.len(), 2);
        for (edge, tick, velocity) in [(&edges[0], ON, Some(110)), (&edges[1], OFF, None)] {
            assert_eq!(edge.frame, map.ticks_to_samples(Ticks(tick)).get());
            assert_eq!(
                (edge.occurrence, edge.key, edge.velocity),
                (note.occurrence, note.key, velocity)
            );
        }
        let clip = doc
            .track(owner)
            .unwrap()
            .clip(clip_id)
            .context("missing dry clip")?;
        let media = &doc.media()[&clip.media()];
        assert!(ctl.native_audio(clip.media()).is_some());
        wav(
            Path::new(media.path_absolute()),
            ctl.render_rate(),
            Some(frames as usize),
        )?
        .audible(&map);
        Ok(())
    })
}

#[cfg(feature = "manifold-experimental")]
#[test]
fn granular_print_with_original_recording_muted() -> Result<()> {
    use rizzdaw_rune::controller::manifold::{
        grain_voice::{GrainVoice, print},
        granular::GrainSource,
    };
    let (dir, mut ctl) = session()?;
    let rate = ctl.render_rate();
    let path = dir.path().join("tone.wav");
    let mut writer = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 2,
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )?;
    for i in 0..rate {
        let sample = 0.15 * (std::f32::consts::TAU * 220. * i as f32 / rate as f32).sin();
        writer.write_sample(sample)?;
        writer.write_sample(sample)?;
    }
    writer.finalize()?;
    let input = ctl.project().tracks()[0].id();
    let id = ctl.import_audio(&path, input, 0)?;
    ctl.set_mute(input, true)?;
    let doc = ctl.project();
    let original = doc.track(input).unwrap().clip(id).unwrap();
    let source = GrainSource::new(&doc.media()[&original.media()], 0..u64::from(rate))?;
    let stereo = source.read_stereo(doc, ctl.source(), 16 << 20)?;
    let mut voice = GrainVoice::prepare(stereo, source.rate(), rate)?;
    // Fixed position, no scatter, 10 ms rectangular grains at 100 Hz.
    for (id, value) in [(0, 10.), (1, 100.), (2, 0.), (4, 0.), (7, 4.)] {
        assert!(voice.set_parameter(id, value));
    }
    let map = clock(&ctl)?;
    let note = print::Note {
        start: map.ticks_to_samples(Ticks(ON)).get() as u64,
        end: map.ticks_to_samples(Ticks(OFF)).get() as u64,
        pitch: 60,
        velocity: 0.7,
    };
    eprintln!("Granular gate={note:?}");
    let print = print::write(voice, rate, &[note], ctl.source(), doc.meta().id)?;
    wav(print.import_path()?, rate, None)?.audible(&map);
    let owner = ctl.add_track("Granular")?;
    let clip_id = ctl.import_audio(print.import_path()?, owner, 0)?;
    round_trip(ctl, owner, dir.path(), |ctl| {
        let doc = ctl.project();
        assert!(doc.track(input).unwrap().mute());
        let clip = doc
            .track(owner)
            .unwrap()
            .clip(clip_id)
            .context("lost Grain print")?;
        assert!(ctl.native_audio(clip.media()).is_some());
        assert_ne!(
            clip.media(),
            doc.track(input).unwrap().clip(id).unwrap().media()
        );
        Ok(())
    })
}
