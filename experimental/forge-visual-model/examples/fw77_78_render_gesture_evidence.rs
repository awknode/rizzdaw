use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_engine::forge_node::{CompiledNote, ForgeNode};
use rizz_engine::forge_patch::RecipeBanks;
use rizz_forge_visual_model::{HOSTED_SCALAR_IDENTITIES, hosted_scalar_value_identity};
use rizz_vm::forge::{Draft, Target};
use serde_json::json;

const RATE: u32 = 48_000;
const SECONDS: f64 = 3.0;
const FRAMES: usize = (RATE as f64 * SECONDS) as usize;

fn render(
    banks: &mut RecipeBanks,
    raw: &str,
    key: u8,
    velocity: u8,
    off: usize,
) -> Result<(Vec<f32>, Vec<f32>), String> {
    let patch = banks.bind(raw)?;
    let note = CompiledNote {
        start: 0,
        off: off as i64,
        note_tick: 960,
        lane: 0,
        key,
        velocity,
    };
    let tempo = TempoBpm::new(120.0).map_err(|e| e.to_string())?;
    let map = ConstantTempoMap::new(tempo, RATE).map_err(|e| e.to_string())?;
    let mut node =
        ForgeNode::prepare(map, patch, &[note]).map_err(|e| format!("prepare: {e:?}"))?;
    let positions: Vec<i64> = (0..FRAMES as i64).collect();
    let mut left = vec![0.0f32; FRAMES];
    let mut right = vec![0.0f32; FRAMES];
    node.render(&positions, &mut left, &mut right);
    Ok((left, right))
}

fn window(samples: &[f32], start: f64, end: f64) -> Vec<f32> {
    let a = (start * RATE as f64) as usize;
    let b = ((end * RATE as f64) as usize).min(samples.len());
    samples[a..b].to_vec()
}

fn rms(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|x| f64::from(x * x)).sum::<f64>() / samples.len() as f64).sqrt()
}

fn high_ratio(samples: &[f32]) -> f64 {
    let mut direct = 0.0;
    let mut difference = 0.0;
    let mut previous = 0.0f32;
    for &sample in samples {
        direct += f64::from(sample * sample);
        let delta = sample - previous;
        difference += f64::from(delta * delta);
        previous = sample;
    }
    (difference / direct.max(1e-12)).sqrt()
}

fn stereo_stats(left: &[f32], right: &[f32], start: f64, end: f64) -> serde_json::Value {
    let samples: Vec<f32> = window(left, start, end)
        .into_iter()
        .chain(window(right, start, end))
        .collect();
    json!({
        "rms":rms(&samples),
        "highRatio":high_ratio(&samples),
        "allFinite":samples.iter().all(|x|x.is_finite()),
    })
}

fn peak(left: &[f32], right: &[f32]) -> f64 {
    left.iter()
        .chain(right)
        .fold(0.0f64, |a, b| a.max(f64::from(b.abs())))
}

fn fnv1a64(samples: &[f32]) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for sample in samples {
        for byte in sample.to_bits().to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    format!("{hash:016x}")
}

fn mean_abs_difference(a: &[f32], b: &[f32], start: f64, end: f64) -> f64 {
    let a = window(a, start, end);
    let b = window(b, start, end);
    a.iter()
        .zip(&b)
        .map(|(x, y)| f64::from((x - y).abs()))
        .sum::<f64>()
        / a.len().max(1) as f64
}

fn patch_case(
    banks: &mut RecipeBanks,
    file: &str,
    name: &str,
    key: u8,
) -> Result<serde_json::Value, String> {
    let raw = std::fs::read_to_string(file).map_err(|e| format!("read {file}: {e}"))?;
    let off = RATE as usize;
    let low = render(banks, &raw, key, 32, off)?;
    let reference = render(banks, &raw, key, 80, off)?;
    let high = render(banks, &raw, key, 127, off)?;
    let hold = &reference;
    let low_stats = stereo_stats(&low.0, &low.1, 0.30, 0.95);
    let ref_stats = stereo_stats(&reference.0, &reference.1, 0.30, 0.95);
    let high_stats = stereo_stats(&high.0, &high.1, 0.30, 0.95);
    let velocity_low_high_mean_abs_diff = (mean_abs_difference(&low.0, &high.0, 0.30, 0.95)
        + mean_abs_difference(&low.1, &high.1, 0.30, 0.95))
        / 2.0;
    let pre = stereo_stats(&hold.0, &hold.1, 0.88, 0.98);
    let mut tail0 = stereo_stats(&hold.0, &hold.1, 1.00, 1.10);
    let mut tail1 = stereo_stats(&hold.0, &hold.1, 1.10, 1.30);
    let mut tail2 = stereo_stats(&hold.0, &hold.1, 1.30, 1.80);
    let mut tail3 = stereo_stats(&hold.0, &hold.1, 1.80, 2.80);
    let pre_rms = pre["rms"].as_f64().unwrap_or_default();
    for (label, row) in [
        ("tail0", &mut tail0),
        ("tail1", &mut tail1),
        ("tail2", &mut tail2),
        ("tail3", &mut tail3),
    ] {
        let _ = label;
        let relative = row["rms"].as_f64().unwrap_or_default() / pre_rms.max(1e-12);
        row.as_object_mut()
            .unwrap()
            .insert("rmsRelativeToPreOff".into(), json!(relative));
    }
    let interleaved: Vec<f32> = hold
        .0
        .iter()
        .zip(&hold.1)
        .flat_map(|(l, r)| [*l, *r])
        .collect();
    let peak = peak(&hold.0, &hold.1);
    let low_high_rms_ratio = high_stats["rms"].as_f64().unwrap_or_default()
        / low_stats["rms"].as_f64().unwrap_or(1e-12).max(1e-12);
    let high_low_high_ratio_delta = high_stats["highRatio"].as_f64().unwrap_or_default()
        - low_stats["highRatio"].as_f64().unwrap_or_default();
    let velocity_measurable = velocity_low_high_mean_abs_diff > 0.0005
        && (low_high_rms_ratio - 1.0).abs() > 0.01
        || high_low_high_ratio_delta.abs() > 0.01;
    let release_measurable = pre_rms > 0.001
        && tail0["rms"].as_f64().unwrap_or_default() > 0.0001
        && tail1["rmsRelativeToPreOff"].as_f64().unwrap_or_default()
            < tail0["rmsRelativeToPreOff"].as_f64().unwrap_or_default() + 0.05
        && tail3["rmsRelativeToPreOff"].as_f64().unwrap_or_default()
            < tail0["rmsRelativeToPreOff"].as_f64().unwrap_or_default();
    Ok(json!({
        "patch":name,
        "sourceFile":file,
        "key":key,
        "sampleRate":RATE,
        "renderSeconds":SECONDS,
        "noteOffSeconds":1.0,
        "velocityCases":{"low":32,"reference":80,"high":127},
        "velocityEvidence":{
            "holdWindowSeconds":[0.30,0.95],
            "low":low_stats,
            "reference":ref_stats,
            "high":high_stats,
            "lowHighMeanAbsDifference":velocity_low_high_mean_abs_diff,
            "highToLowRmsRatio":low_high_rms_ratio,
            "highMinusLowHighRatio":high_low_high_ratio_delta,
            "measurable":velocity_measurable,
        },
        "releaseEvidence":{
            "referenceVelocity":80,
            "preOffWindowSeconds":[0.88,0.98],
            "preOff":pre,
            "tail0To100ms":tail0,
            "tail100To300ms":tail1,
            "tail300To800ms":tail2,
            "tail800To1800ms":tail3,
            "measurable":release_measurable,
        },
        "boundedOutput":{
            "allFinite":interleaved.iter().all(|x|x.is_finite()),
            "peakAbs":peak,
            "peakWithinUnity":peak<=1.0,
            "referenceStereoFnv1a64":fnv1a64(&interleaved),
        }
    }))
}

fn default_control_comparison() -> Result<Vec<serde_json::Value>, String> {
    let target = Target {
        track: rizz_core::TrackId::from_u128(7770),
        slot: rizz_core::DeviceId::from_u128(7780),
        revision: 1,
    };
    let draft = Draft::new(target, json!({"version":1,"set":{},"route":[]}))?;
    HOSTED_SCALAR_IDENTITIES
        .iter()
        .map(|identity| {
            let hosted = hosted_scalar_value_identity(&draft, identity.key)?;
            let descriptor = rizz_dsp::forge::params::V1::get(identity.key)
                .ok_or_else(|| format!("missing descriptor {}", identity.key))?;
            let canonical_default = descriptor.default;
            let canonical_normalized = descriptor
                .normalize(f64::from(canonical_default))
                .ok_or_else(|| format!("default outside range {}", identity.key))?;
            let canonical_physical = descriptor
                .denormalize(hosted.normalized)
                .ok_or_else(|| format!("hosted normalized outside range {}", identity.key))?;
            Ok(json!({
                "key":identity.key,
                "standaloneStudioPath":"Draft canonical descriptor/plain fallback",
                "vst3Path":"hosted scalar adapter identity uses same canonical normalized/physical conversion",
                "vst3ParamId":format!("0x{:08X}",identity.vst3_param_id),
                "descriptorDocumentedDefault":canonical_default,
                "descriptorNormalizedDefault":canonical_normalized,
                "hostedNormalized":hosted.normalized,
                "normalizedMatchesCanonicalDefault":hosted.normalized==canonical_normalized,
                "canonicalPhysicalFromHostedNormalized":canonical_physical,
                "hostedPhysical":hosted.physical,
                "physicalMatchesCanonicalConversion":hosted.physical==canonical_physical,
                "hostedReadout":hosted.readout,
                "conversionShared":true,
            }))
        })
        .collect()
}

fn main() -> Result<(), String> {
    let mut banks = RecipeBanks::default();
    let cases = [
        (
            "expressive-patches/velvet-anchor-bass.patch.json",
            "Velvet Anchor Bass",
            36u8,
        ),
        (
            "expressive-patches/glass-velocity-keys.patch.json",
            "Glass Velocity Keys",
            60,
        ),
        (
            "expressive-patches/slow-horizon-pad.patch.json",
            "Slow Horizon Pad",
            57,
        ),
    ]
    .into_iter()
    .map(|(file, name, key)| patch_case(&mut banks, file, name, key))
    .collect::<Result<Vec<_>, _>>()?;
    let defaults = default_control_comparison()?;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw77-78-render-gesture-evidence",
            "schema":1,
            "measurementSetup":{
                "renderer":"canonical rizz_engine ForgeNode with RecipeBanks::bind and CompiledNote; no DSP changes",
                "tempoBpm":120.0,
                "sampleRate":RATE,
                "frames":FRAMES,
                "noteStart":0,
                "noteTick":960,
                "velocityComparison":"same key and 1-second held note at velocities 32/80/127; metrics use held window 0.30–0.95 s",
                "releaseComparison":"velocity 80 note held for 1 second; release windows are measured after note-off",
                "bounded":"output must be finite and peak at or below unity in these bounded reference gestures"
            },
            "patchCases":cases,
            "documentedControlDefaultComparison":defaults,
            "boundaries":[
                "offline non-listening measurements only; no acoustic or commercial-plugin claim",
                "VST3 comparison is the documented hosted scalar adapter path/identity mirror, not a real commercial host load",
                "standalone Studio and hosted adapter share canonical descriptor conversion rather than conversion code duplication"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
