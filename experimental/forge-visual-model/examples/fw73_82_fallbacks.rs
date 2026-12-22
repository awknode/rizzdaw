use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::matrix::TrackInput;
use rizz_dsp::forge::voice::Gate;
use rizz_engine::forge_node::{CompiledNote, ForgeNode, Hooks};
use rizz_engine::forge_patch::RecipeBanks;
use serde_json::json;

const RATE: u32 = 48_000;
const FRAMES: usize = RATE as usize * 2;

#[derive(Default)]
struct GateCounts {
    starts: usize,
    releases: usize,
    retargets: usize,
    steals: usize,
}

impl Hooks for GateCounts {
    fn controls(&mut self, _inputs: &mut [TrackInput; 7]) {}
    fn gate(&mut self, gate: Gate) {
        match gate {
            Gate::Start { stolen, .. } => {
                self.starts += 1;
                self.steals += usize::from(stolen.is_some());
            }
            Gate::Release(_) => self.releases += 1,
            Gate::Retarget { .. } => self.retargets += 1,
            Gate::None => {}
        }
    }
}

fn note(start: usize, off: usize, lane: u8, key: u8, velocity: u8) -> CompiledNote {
    CompiledNote {
        start: start as i64,
        off: off as i64,
        note_tick: start as i64 / 50,
        lane,
        key,
        velocity,
    }
}

fn render(raw: &str, notes: &[CompiledNote]) -> Result<(Vec<f32>, Vec<f32>, GateCounts), String> {
    let mut banks = RecipeBanks::default();
    let patch = banks.bind(raw)?;
    let tempo = TempoBpm::new(120.0).map_err(|e| e.to_string())?;
    let map = ConstantTempoMap::new(tempo, RATE).map_err(|e| e.to_string())?;
    let mut node = ForgeNode::prepare(map, patch, notes).map_err(|e| format!("prepare: {e:?}"))?;
    let positions: Vec<i64> = (0..FRAMES as i64).collect();
    let mut left = vec![0.0f32; FRAMES];
    let mut right = vec![0.0f32; FRAMES];
    let mut hooks = GateCounts::default();
    node.render_with(&positions, &mut left, &mut right, &mut hooks);
    Ok((left, right, hooks))
}

fn rms(samples: &[f32]) -> f64 {
    (samples.iter().map(|x| f64::from(x * x)).sum::<f64>() / samples.len() as f64).sqrt()
}

fn peak(samples: &[f32]) -> f64 {
    samples
        .iter()
        .fold(0.0f64, |a, b| a.max(f64::from(b.abs())))
}

fn mono_fold_evidence(file: &str, name: &str, key: u8) -> Result<serde_json::Value, String> {
    let raw = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let notes = [note(0, RATE as usize, 0, key, 96)];
    let (left, right, _) = render(&raw, &notes)?;
    let mono: Vec<f32> = left
        .iter()
        .zip(&right)
        .map(|(l, r)| (l + r) * 0.5)
        .collect();
    let stereo_reference: Vec<f32> = left
        .iter()
        .zip(&right)
        .map(|(l, r)| (l.abs() + r.abs()) * 0.5)
        .collect();
    let mono_rms = rms(&mono);
    let reference_rms = rms(&stereo_reference);
    Ok(json!({
        "patch":name,
        "monoRms":mono_rms,
        "stereoMagnitudeReferenceRms":reference_rms,
        "monoRetentionRatio":mono_rms/reference_rms.max(1e-12),
        "monoPeak":peak(&mono),
        "allFinite":mono.iter().all(|x|x.is_finite()),
        "nonSilent":mono_rms>0.001,
    }))
}

fn voice_burst_evidence(file: &str, name: &str) -> Result<serde_json::Value, String> {
    let raw = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let burst = |count: u8| {
        (0..count)
            .map(|i| note(0, RATE as usize / 2, i, (48 + i * 3).min(96), 127))
            .collect::<Vec<_>>()
    };
    let mut rows = Vec::new();
    for count in [8u8, 9] {
        let notes = burst(count);
        let (left, right, gates) = render(&raw, &notes)?;
        let mut interleaved = Vec::with_capacity(FRAMES * 2);
        for i in 0..FRAMES {
            interleaved.push(left[i]);
            interleaved.push(right[i]);
        }
        rows.push(json!({
            "simultaneousNotes":count,
            "starts":gates.starts,
            "releases":gates.releases,
            "retargets":gates.retargets,
            "stolenStarts":gates.steals,
            "allFinite":interleaved.iter().all(|x|x.is_finite()),
            "peakAbs":peak(&interleaved),
            "rms":rms(&interleaved),
        }));
    }
    Ok(json!({
        "patch":name,
        "setting":"patch maximum polyphony 8 with widest unison patch (osc1=5, osc2=3), velocity127 simultaneous burst",
        "cases":rows,
    }))
}

fn main() -> Result<(), String> {
    let mono = [
        mono_fold_evidence(
            "expressive-patches/velvet-anchor-bass.patch.json",
            "Velvet Anchor Bass",
            36,
        )?,
        mono_fold_evidence(
            "expressive-patches/glass-velocity-keys.patch.json",
            "Glass Velocity Keys",
            60,
        )?,
        mono_fold_evidence(
            "expressive-patches/slow-horizon-pad.patch.json",
            "Slow Horizon Pad",
            57,
        )?,
    ];
    let burst = voice_burst_evidence(
        "expressive-patches/slow-horizon-pad.patch.json",
        "Slow Horizon Pad",
    )?;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw73-82-fallbacks",
            "schema":1,
            "measurementSetup":{
                "renderer":"canonical rizz_engine ForgeNode with Hooks gate counts",
                "sampleRate":RATE,
                "frames":FRAMES,
                "monoFold":"(left+right)*0.5 compared with mean channel magnitude reference",
                "voiceBurst":"simultaneous note-on burst at velocity127; eight notes is the patch polyphony limit and nine notes probes bounded stealing"
            },
            "monoCompatibility":mono,
            "voiceBurstHeadroom":burst,
            "boundaries":["offline numeric evidence only; no DSP/host/listening claim"]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
