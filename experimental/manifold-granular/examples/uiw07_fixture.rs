use manifold_pack_spectral::granulator::GrainSnapshot;
use rizz_manifold_granular::{
    GranularEvent, PrepareConfig, PreparedGranular, SourcePeakBin, TimedEvent,
};

fn prepare() -> PreparedGranular {
    PreparedGranular::prepare(PrepareConfig::new(48_000.0, 8192)).expect("valid prepare")
}

fn note_on(occurrence_id: u64, pitch: f32) -> GranularEvent {
    GranularEvent::NoteOn {
        occurrence_id,
        pitch_midi: pitch,
        velocity: 0.8,
    }
}

fn control(control_id: u32, value: f32) -> GranularEvent {
    GranularEvent::ControlChange { control_id, value }
}

fn render(
    instrument: &mut PreparedGranular,
    events: &[TimedEvent],
    frames: usize,
) -> (Vec<f32>, Vec<f32>) {
    let mut left = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    instrument
        .process_planar(events, [&mut left, &mut right])
        .expect("valid fixture render");
    (left, right)
}

fn peak(channels: &(Vec<f32>, Vec<f32>)) -> f32 {
    channels
        .0
        .iter()
        .chain(&channels.1)
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()))
}

fn fnum(value: f32) -> String {
    format!("{value:?}")
}

fn peak_bins_json(instrument: &PreparedGranular) -> String {
    let mut bins = [SourcePeakBin::default(); 96];
    assert_eq!(instrument.source_peak_bins(&mut bins), 96);
    let rows = bins
        .iter()
        .enumerate()
        .map(|(bin_index, bin)| {
            format!(
                "{{\"bin\":{},\"frameStart\":{},\"frameEnd\":{},\"leftMin\":{},\"leftMax\":{},\"rightMin\":{},\"rightMax\":{}}}",
                bin_index,
                bin.frame_start,
                bin.frame_end,
                fnum(bin.left_min),
                fnum(bin.left_max),
                fnum(bin.right_min),
                fnum(bin.right_max),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"count\":96,\"coordinate\":\"full supplied source frame index\",\"rangeRule\":\"floor(i*N/binCount)..floor((i+1)*N/binCount), half-open\",\"bins\":[{rows}]}}"
    )
}

fn snapshots_json(instrument: &mut PreparedGranular) -> (usize, String) {
    let mut snapshots = [GrainSnapshot::default(); 64];
    let count = instrument.snapshot_active_grains(&mut snapshots);
    let rows = snapshots[..count]
        .iter()
        .enumerate()
        .map(|(index, snapshot)| {
            format!(
                "{{\"index\":{index},\"normalizedPosition\":{},\"normalizedAge\":{},\"envelope\":{}}}",
                fnum(snapshot.normalized_position),
                fnum(snapshot.normalized_age),
                fnum(snapshot.envelope),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    (count, rows)
}

struct ScenarioRow<'a> {
    name: &'a str,
    occurrence_id: u64,
    pitch_midi: f32,
    region_start: f32,
    region_end: f32,
    frame_index: usize,
    rendered_peak: f32,
}

fn scenario_json(instrument: &mut PreparedGranular, row: ScenarioRow<'_>) -> String {
    let (count, grains) = snapshots_json(instrument);
    let voice = instrument.voice_snapshot();
    let gain = voice.map_or(0.0, |snapshot| snapshot.gain);
    let phase = voice.map_or("none", |snapshot| match snapshot.phase {
        rizz_manifold_granular::GatePhase::Attack => "attack",
        rizz_manifold_granular::GatePhase::Sustain => "sustain",
        rizz_manifold_granular::GatePhase::Release => "release",
    });
    let name = row.name;
    let occurrence_id = row.occurrence_id;
    let frame_index = row.frame_index;
    format!(
        "{{\"name\":\"{name}\",\"voiceOccurrence\":{occurrence_id},\"pitchMidi\":{},\"regionStart\":{},\"regionEnd\":{},\"frameIndex\":{frame_index},\"frameIndexMeaning\":\"zero-based last rendered process frame before snapshot\",\"voiceActive\":{},\"gatePhase\":\"{phase}\",\"gateGain\":{},\"renderedBlockPeak\":{},\"snapshotCount\":{count},\"grains\":[{grains}]}}",
        fnum(row.pitch_midi),
        fnum(row.region_start),
        fnum(row.region_end),
        voice.is_some(),
        fnum(gain),
        fnum(row.rendered_peak),
    )
}

fn main() {
    let peaks_instance = prepare();
    let memory = peaks_instance.memory_report();
    let source = peaks_instance
        .source_interleaved()
        .expect("generated source installed");
    let mut source_bytes = Vec::with_capacity(source.len() * 4);
    for sample in source {
        source_bytes.extend_from_slice(&sample.to_le_bytes());
    }
    let source_hash = blake3::hash(&source_bytes);
    let peak_bins = peak_bins_json(&peaks_instance);

    let mut cloud = prepare();
    assert!(cloud.set_control(0, 500.0));
    assert!(cloud.set_control(1, 100.0));
    assert!(cloud.set_control(9, 0.25));
    assert!(cloud.set_control(10, 0.5));
    let cloud_audio = render(&mut cloud, &[TimedEvent::new(0, note_on(7, 64.0))], 4096);
    let cloud_row = scenario_json(
        &mut cloud,
        ScenarioRow {
            name: "nonzero_cloud_strict_crop",
            occurrence_id: 7,
            pitch_midi: 64.0,
            region_start: 0.25,
            region_end: 0.5,
            frame_index: 4095,
            rendered_peak: peak(&cloud_audio),
        },
    );

    let mut release = prepare();
    render(&mut release, &[TimedEvent::new(0, note_on(11, 60.0))], 1024);
    let release_audio = render(
        &mut release,
        &[TimedEvent::new(
            0,
            GranularEvent::NoteOff { occurrence_id: 11 },
        )],
        1920,
    );
    let release_row = scenario_json(
        &mut release,
        ScenarioRow {
            name: "release_in_progress",
            occurrence_id: 11,
            pitch_midi: 60.0,
            region_start: 0.0,
            region_end: 1.0,
            frame_index: 2943,
            rendered_peak: peak(&release_audio),
        },
    );
    render(&mut release, &[], 1920);
    let silence_audio = render(&mut release, &[], 512);
    let silence_row = scenario_json(
        &mut release,
        ScenarioRow {
            name: "post_release_exact_silence",
            occurrence_id: 11,
            pitch_midi: 60.0,
            region_start: 0.0,
            region_end: 1.0,
            frame_index: 5375,
            rendered_peak: peak(&silence_audio),
        },
    );

    let mut stale = prepare();
    assert!(stale.set_control(0, 500.0));
    assert!(stale.set_control(1, 100.0));
    render(&mut stale, &[TimedEvent::new(0, note_on(13, 84.0))], 4096);
    let stale_audio = render(
        &mut stale,
        &[
            TimedEvent::new(0, control(9, 0.25)),
            TimedEvent::new(0, control(10, 0.5)),
        ],
        512,
    );
    let stale_row = scenario_json(
        &mut stale,
        ScenarioRow {
            name: "stale_crop_after_shrink",
            occurrence_id: 13,
            pitch_midi: 84.0,
            region_start: 0.25,
            region_end: 0.5,
            frame_index: 4607,
            rendered_peak: peak(&stale_audio),
        },
    );

    let mut reversed = prepare();
    assert!(reversed.set_control(9, 0.5));
    assert!(reversed.set_control(10, 0.25));
    let reversed_audio = render(
        &mut reversed,
        &[TimedEvent::new(0, note_on(17, 60.0))],
        1024,
    );
    let reversed_row = scenario_json(
        &mut reversed,
        ScenarioRow {
            name: "reversed_crop_empty_silence",
            occurrence_id: 17,
            pitch_midi: 60.0,
            region_start: 0.5,
            region_end: 0.25,
            frame_index: 1023,
            rendered_peak: peak(&reversed_audio),
        },
    );

    println!(
        "{{\"fixture\":\"uiw07-granular-cloud\",\"schema\":1,\"upstreamPin\":\"8c14b6a11244e1106467c0eccd4d72ed6c41aa02\",\"sampleRate\":48000,\"source\":{{\"frames\":{},\"bytes\":{},\"channels\":2,\"format\":\"interleaved f32le generated stereo, no WAV/private asset\",\"interleavedF32LeBlake3\":\"{source_hash}\",\"peakBins\":{peak_bins}}},\"snapshotContract\":{{\"coordinates\":\"normalizedPosition is frame/N over the full supplied buffer, never renormalized to crop\",\"fields\":[\"normalizedPosition\",\"normalizedAge\",\"envelope\"],\"maxSnapshots\":64}},\"scenarios\":[{cloud_row},{release_row},{silence_row},{stale_row},{reversed_row}]}}",
        memory.source_frames, memory.source_bytes,
    );
}
