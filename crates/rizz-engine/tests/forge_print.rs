//! CR-014 compatibility print: worker only, without a previous wrapper.
mod common;
use common::{Proj, clip};
use rizz_core::{Clip, ConstantTempoMap, DeviceId, Passthrough, Samples, TempoBpm, TimeMap};
use rizz_engine::forge_node::{ForgeNode, Patch};
use rizz_engine::forge_print::{Inputs, PrintPlan, Span};
use serde_json::json;
use std::{fs, path::PathBuf};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("forge-print-{}", DeviceId::new()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn print_matches_shared_voice_render_and_reopens() {
    let (p, id, clips, inputs) = fixture();
    let plan = PrintPlan::prepare(&p.doc, id, &clips, 48000, &inputs, &Default::default()).unwrap();
    let tmp = Temp::new();
    let path = tmp.0.join("first.wav");
    let hash = plan.publish(&path, Patch::wobble(), &mut ()).unwrap();
    plan.verify(&path, plan.render_key(), &hash).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert_eq!(hash.as_str(), blake3::hash(&bytes).to_hex().as_str());
    let mut reader = hound::WavReader::open(&path).unwrap();
    assert_eq!(i64::from(reader.duration()), plan.span().frames);
    assert_eq!(reader.spec().sample_format, hound::SampleFormat::Float);
    let mut live = ForgeNode::prepare(
        ConstantTempoMap::new(p.doc.tempo(), 48000).unwrap(),
        Patch::wobble(),
        plan.notes(),
    )
    .unwrap();
    let mut left = vec![0.; 24000];
    let mut right = left.clone();
    live.render(&(0..24000).collect::<Vec<_>>(), &mut left, &mut right);
    assert!(left[..6000].iter().all(|&x| x == 0.));
    assert!(left[12000..].iter().any(|x| x.abs() > 0.001));
    let mut samples = reader.samples::<f32>();
    for (l, r) in left.into_iter().zip(right) {
        assert_eq!(samples.next().unwrap().unwrap().to_bits(), l.to_bits());
        assert_eq!(samples.next().unwrap().unwrap().to_bits(), r.to_bits());
    }
    assert!(samples.all(|v| v.unwrap() == 0.));
}

fn fixture() -> (Proj, DeviceId, [Clip; 2], Inputs) {
    let mut p = Proj::new();
    let media = p.add_media_native(vec![vec![]], 48000, 96000);
    let clips = [80, 110].map(|velocity| {
        let fields = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
            "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic",
            "notes":[{"start":0,"duration":480,"key":48,"velocity":velocity}]
        }}});
        clip(media, 240, 960)
            .with_source_offset(Samples(6000))
            .unwrap()
            .with_passthrough(Passthrough::from_json(fields.to_string()))
    });
    let inputs = Inputs {
        patch: json!({"version":1,"preset":"Probe"}),
        automation: json!([800]),
        macros: json!({}),
        modulators: json!([]),
        upstream: json!([1, 2]),
    };
    (p, DeviceId::new(), clips, inputs)
}

#[test]
fn ordered_key_and_source_validation() {
    let (p, id, clips, mut inputs) = fixture();
    let plan = |clips: &[Clip], inputs: &Inputs| {
        PrintPlan::prepare(&p.doc, id, clips, 48000, inputs, &Default::default())
    };
    let first = plan(&clips, &inputs).unwrap();
    assert_eq!(first.span().frames, 12000 + 30 * 48000);
    assert_eq!(
        first
            .notes()
            .iter()
            .map(|n| (n.lane, n.start, n.off, n.velocity))
            .collect::<Vec<_>>(),
        [(0, 6000, 12000, 80), (1, 6000, 12000, 110)]
    );
    assert!(plan(&[clips[0].clone(), clips[0].clone()], &inputs).is_err());
    assert!(
        PrintPlan::prepare(&p.doc, id, &clips, 48000, &inputs, &[clips[0].id()].into()).is_err()
    );
    let mut reversed = clips.clone();
    reversed.reverse();
    assert_ne!(
        first.render_key(),
        plan(&reversed, &inputs).unwrap().render_key()
    );
    inputs.patch = json!({"preset":"Probe","version":1});
    assert_eq!(
        first.render_key(),
        plan(&clips, &inputs).unwrap().render_key()
    );
    for change in [
        |x: &mut Inputs| x.patch["preset"] = json!("Other"),
        |x: &mut Inputs| x.automation = json!([200]),
        |x: &mut Inputs| x.macros = json!({"m1":1}),
        |x: &mut Inputs| x.modulators = json!([1]),
        |x: &mut Inputs| x.upstream = json!([2, 1]),
    ] {
        let mut other = inputs.clone();
        change(&mut other);
        assert_ne!(
            first.render_key(),
            plan(&clips, &other).unwrap().render_key()
        );
    }
    assert_ne!(
        first.render_key(),
        PrintPlan::prepare(&p.doc, id, &clips, 44100, &inputs, &Default::default())
            .unwrap()
            .render_key()
    );
    let changed = p.doc.clone().with_tempo(TempoBpm::new(140.).unwrap());
    assert_ne!(
        first.render_key(),
        PrintPlan::prepare(&changed, id, &clips, 48000, &inputs, &Default::default())
            .unwrap()
            .render_key()
    );
}

#[test]
fn tick_ceiling_and_preflight_limits() {
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let span = Span::preflight(&map, 1).unwrap();
    assert_eq!(span.frames, 1440025);
    assert_eq!(map.ticks_to_samples(span.ticks).get(), 1440025);
    assert!(Span::preflight(&map, 3570 * 48000).is_ok());
    assert!(Span::preflight(&map, 3570 * 48000 + 1).is_err());
    assert!(Span::preflight(&map, i64::MAX).is_err());
    let fast = ConstantTempoMap::new(TempoBpm::DEFAULT, 192000).unwrap();
    assert!(Span::preflight(&fast, 1400 * 192000).is_err());
}
