//! Only names from the compiled catalog may reach the factory constructors.
use super::{Audio, SoundKind};
use crate::session::rack::factory;
use rizz_core::{
    Clip, ClipId, Document, MediaId, MediaRef, Passthrough, ProjectId, ProjectMeta, Rgb, TempoBpm,
    Ticks, Track, TrackId, document::Blake3Hex,
};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaBuffer, MediaProvider, NoPlugins, OfflineRenderer,
    mix::MusicRack, rack::Rack,
};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) const KITS: &[(&str, &str)] = &[
    ("pulse", "Pulse beat"),
    ("house", "House beat"),
    ("breaks", "Breaks beat"),
];

pub(super) fn kit(name: &str) -> Result<Rack, String> {
    if !KITS.iter().any(|k| k.0 == name) {
        return Err("Unknown drum kit".into());
    }
    let rack = Rack::preset(name)?;
    rack.validate()?;
    Ok(rack)
}

pub(super) fn music(name: &str) -> Result<MusicRack, String> {
    let index = factory::NAMES
        .iter()
        .position(|&n| n == name)
        .ok_or("Unknown rack preset")?;
    let rack = factory::example(index);
    rack.validate()?;
    Ok(rack)
}

struct NoMedia;
impl MediaProvider for NoMedia {
    fn decoded(&self, _: &MediaRef, _: u32) -> Option<Arc<dyn MediaBuffer>> {
        None
    }
}

// A private live synth clip exercises the actual rack graph, including key
// splits, macro values and parallel FX. No backing file or session mutation.
pub(super) fn preview(
    kind: SoundKind,
    key: u8,
    bpm: f64,
    title: String,
    cancel: &AtomicBool,
) -> Result<Audio, String> {
    const RATE: u32 = 48000;
    const BLOCK: usize = 512;
    if cancel.load(Ordering::Relaxed) {
        return Err("Preview cancelled".into());
    }
    let tempo = TempoBpm::new(bpm).map_err(|e| e.to_string())?;
    if let SoundKind::DrumKit(name) = kind {
        return Ok(Audio::new(
            kit(name)?.render(bpm, RATE, None)?,
            RATE,
            false,
            title,
        ));
    }
    let SoundKind::MusicRack(name) = kind else {
        return Err("Expected a rack".into());
    };
    let rack = music(name)?;
    let frames = (240. * f64::from(RATE) / bpm).round() as usize;
    let id = MediaId::new();
    let media = MediaRef::new(
        id,
        "audition.wav",
        Blake3Hex::new("0".repeat(64)).map_err(|e| e.to_string())?,
        2,
        RATE,
        frames as u64,
    )
    .map_err(|e| e.to_string())?;
    let notes=[(key.saturating_sub(12),100),(key,72),(key,108),(key,85)].into_iter().enumerate().map(|(i,(note,velocity))|json!({"key":note,"velocity":velocity,"start":960*i,"duration":480})).collect::<Vec<_>>();
    let pattern = json!({"org.rizzdaw.pattern":{"instrument":"synth","version":1,"midi":{"version":1,"root":0,"bars":1,"step":240,"scale":"Major","tone":"Silk","notes":notes}}});
    let clip = Clip::new(ClipId::new(), id, Ticks::ZERO, Ticks(3840))
        .map_err(|e| e.to_string())?
        .with_passthrough(Passthrough::from_json(pattern.to_string()));
    let track = Track::new(TrackId::new(), "Audition", Rgb::new(50, 90, 80))
        .with_clip(Arc::new(clip))
        .with_passthrough(Passthrough::from_json(
            json!({(MusicRack::KEY):rack}).to_string(),
        ));
    let doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Audition",
        "2026-01-01T00:00:00Z",
        "0.9.0",
    ))
    .with_tempo(tempo)
    .with_media(Arc::new(media))
    .with_track(Arc::new(track));
    let plan = rizz_engine::compile(
        &doc,
        &NoMedia,
        &DspProcessorFactory::new(),
        &NoPlugins,
        EngineConfig::new(RATE, BLOCK),
    )
    .map_err(|_| "Cannot compile rack")?;
    if plan.track_ids().count() != rack.chains.len() + 1 {
        return Err("Rack unavailable".into());
    }
    let mut renderer = OfflineRenderer::new(Arc::new(plan), BLOCK).map_err(|e| e.to_string())?;
    let mut output = Vec::with_capacity(frames);
    let (mut l, mut r) = ([0.; BLOCK], [0.; BLOCK]);
    while output.len() < frames {
        if cancel.load(Ordering::Relaxed) {
            return Err("Preview cancelled".into());
        }
        let n = BLOCK.min(frames - output.len());
        renderer.render_into(&mut l[..n], &mut r[..n]);
        for i in 0..n {
            if !l[i].is_finite() || !r[i].is_finite() {
                return Err("Invalid rack preview".into());
            }
            let fade = ((frames - output.len() - 1) as f32 / 480.).min(1.);
            output.push([l[i].clamp(-1., 1.) * fade, r[i].clamp(-1., 1.) * fade]);
        }
    }
    Ok(Audio::new(output, RATE, false, title))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_rack_previews_are_audible_at_project_tempo_and_bounded() {
        let render = |kind, bpm| {
            preview(kind, 60, bpm, String::new(), &AtomicBool::default())
                .unwrap()
                .frames
        };
        for &name in &factory::NAMES {
            let frames = render(SoundKind::MusicRack(name), 120.);
            assert_eq!(frames.len(), 96000);
            assert!(frames.iter().flatten().any(|v| v.abs() > 0.001), "{name}");
            assert_eq!(frames.last(), Some(&[0., 0.]));
        }
        for &(name, _) in KITS {
            let frames = render(SoundKind::DrumKit(name), 100.);
            assert_eq!(frames.len(), 115200);
            assert!(frames.iter().flatten().any(|v| v.abs() > 0.001));
        }
        assert!(music("missing").is_err());
        assert!(kit("empty").is_err());
        assert!(
            preview(
                SoundKind::MusicRack(factory::NAMES[0]),
                60,
                120.,
                String::new(),
                &AtomicBool::new(true)
            )
            .is_err()
        );
    }
}
