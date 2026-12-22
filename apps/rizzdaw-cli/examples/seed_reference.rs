//! Native half of tools/renderer_lab/seed_reference.py. Synthetic lab inputs only.
//! One unmodified, unsoloed graph. Return actual spans and compensation from
//! the renderer rather than copying expected audio geometry from the fixture.
use rizz_core::{BuiltinKind, TrackId};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer, compile,
};
use rizz_media::{ImportOptions, MediaCache, import::VerifiedSnapshot};
use rizz_persist::ParamCodec;
use rizzdaw_cli::forge::ProjectForge;
use serde_json::{Value, json};
use std::{collections::BTreeMap, error::Error, fs, io::Write, path::Path, sync::Arc};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const FRAMES: usize = 32771;
const BLOCK: usize = 512;

struct Builtins;
impl ParamCodec for Builtins {
    fn models_number(&self, ty: &str, key: &str) -> bool {
        BuiltinKind::from_type_str(ty)
            .is_some_and(|kind| rizz_dsp::builtin_params(kind).iter().any(|p| p.key == key))
    }
    fn choices(&self, ty: &str, key: &str) -> Option<&'static [&'static str]> {
        let p = rizz_dsp::builtin_params(BuiltinKind::from_type_str(ty)?)
            .iter()
            .find(|p| p.key == key)?;
        p.is_discrete().then_some(p.choices)
    }
}

fn write(name: &str, data: &[[f32; 2]], delay: usize) -> Result<()> {
    let mut out = std::io::BufWriter::new(fs::File::create_new(format!("{name}.f32le"))?);
    for i in 0..FRAMES {
        let frame = if i < delay { [0.; 2] } else { data[i - delay] };
        for sample in frame {
            out.write_all(&sample.to_le_bytes())?;
        }
    }
    out.flush()?;
    Ok(())
}

fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() != Some("static") {
        eprintln!("unsupported: static only");
        std::process::exit(77);
    }
    let fixture: Value = serde_json::from_slice(&fs::read("plan.json")?)?;
    let blocks: Vec<usize> = serde_json::from_value(fixture["blocks"].clone())?;
    if blocks.is_empty()
        || blocks.iter().any(|n| !(1..=BLOCK).contains(n))
        || fixture["frames"] != FRAMES
        || fixture["rate"] != 48000
    {
        return Err("bad fixture geometry".into());
    }
    let path = std::path::absolute("session.rizz.json")?;
    let dsp = DspProcessorFactory::new();
    let forge = ProjectForge::new(&path, &Builtins, &dsp);
    let session = rizz_persist::project::decode_json(&fs::read(&path)?, &forge)?;
    if session.read_only || !session.warnings.is_empty() {
        return Err(format!("load refused: {:?}", session.warnings).into());
    }
    let doc = session.document.as_ref().clone().with_loop(None, false)?;
    if doc.media().len() != 1 {
        return Err("expected one PCM source".into());
    }
    let cache = Arc::new(MediaCache::new());
    for media in doc.media().values() {
        VerifiedSnapshot::capture(Path::new("pulses.wav"), media, 256 * 1024)?.import(
            ImportOptions {
                media_id: Some(media.id()),
                engine_rate: Some(48000),
                cache: Some(cache.clone()),
                ..Default::default()
            },
        )?;
    }
    let plan = Arc::new(compile(
        &doc,
        &MediaCacheProvider::new(cache),
        &dsp,
        &NoPlugins,
        EngineConfig::new(48000, BLOCK),
    )?);
    if let Some(issue) = plan.report().warnings.first() {
        return Err(issue.message.clone().into());
    }
    let mut delays = BTreeMap::new();
    let mut devices = BTreeMap::new();
    let mut buffers: Vec<(TrackId, Vec<[f32; 2]>)> = Vec::new();
    for track in doc.tracks() {
        let name = track.name();
        if name.is_empty()
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_- ".contains(&c))
        {
            return Err("invalid tap name".into());
        }
        let delay = plan
            .post_fader_delay(track.id())
            .ok_or("missing track compensation")?;
        if delays.insert(name, delay).is_some() {
            return Err("duplicate tap".into());
        }
        for device in track.devices() {
            let latency = plan
                .device_latency(device.id())
                .ok_or("missing processor")?;
            if latency > 0 {
                devices.insert(device.id().to_string(), latency);
            }
        }
        buffers.push((track.id(), vec![[0.; 2]; FRAMES]));
    }
    let mut renderer = OfflineRenderer::new(plan, BLOCK)?;
    let mut master = Vec::with_capacity(FRAMES);
    let mut spans = Vec::new();
    let (mut l, mut r) = ([0f32; BLOCK], [0f32; BLOCK]);
    while master.len() < FRAMES {
        let start = master.len();
        let n = blocks[spans.len() % blocks.len()].min(FRAMES - start);
        let mut taps: Vec<_> = buffers
            .iter_mut()
            .map(|(id, buf)| (*id, &mut buf[start..start + n]))
            .collect();
        renderer.render_taps_block(&mut l[..n], &mut r[..n], &mut taps)?;
        master.extend((0..n).map(|i| [l[i], r[i]]));
        spans.push([start, n]);
    }
    write("master", &master, 0)?;
    for (id, buf) in &buffers {
        let track = doc.track(*id).ok_or("missing track")?;
        let name = track.name();
        if !track.clips().is_empty()
            || fixture["master_inputs"]
                .as_array()
                .ok_or("missing inputs")?
                .iter()
                .any(|v| v == name)
        {
            write(&format!("post-{name}"), buf, 0)?;
        }
        if !track.clips().is_empty() {
            write(&format!("stem-{name}"), buf, delays[name])?;
        }
    }
    serde_json::to_writer(
        fs::File::create_new("native.json")?,
        &json!({"spans":spans,"remaining_frames":delays,"latency_frames":devices}),
    )?;
    Ok(())
}
