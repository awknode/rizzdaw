use super::*;
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer, compile,
};
use rizzdaw_cli::forge::ProjectForge;

fn action() -> Value {
    json!({"op":"wobble","track":"Lead","pattern":["1/4","1/8","1/8T","1/16"],
        "depth":0.07,"step":"1/4","bars":[2,2]})
}

#[test]
fn riser_sources_follow_the_final_tempo_and_reopen_with_a_k8_build() {
    let s = Session::new();
    let input = s.0.join("in.rizz.json");
    let before = fs::read(&input).unwrap();
    let rise =
        json!({"op":"riser","style":"both","at_bar":2,"bars":4,"snare_roll":true,"to":"drop"});
    let recipe = json!({"version":1,"actions":[rise,{"op":"tempo","bpm":150}]}).to_string();
    let plan = s.call(&["plan", "in.rizz.json", "-"], &recipe, true);
    assert_eq!(fs::read_dir(&s.0).unwrap().count(), 1);
    assert_eq!(plan["state"]["tracks"][3]["name"], "FX Rise 2");
    let applied = s.call(&["apply", "in.rizz.json", "-", "rise.rizz"], &recipe, true);
    assert_eq!(
        plan["state"]["tracks"][3]["forge"]["patch"],
        applied["state"]["tracks"][3]["forge"]["patch"]
    );
    let path = s.0.join("rise.rizz");
    let dsp = DspProcessorFactory::new();
    let host = ProjectForge::new(&path, &NoCodec, &dsp);
    let live = rizz_persist::open_project(&path, &host).unwrap().document;
    let fx = &live.tracks()[3];
    let roll = &live.tracks()[4];
    assert!(fx.native_instrument().is_some());
    let lanes = rizz_engine::forge_node::lanes::Lanes::read(fx).unwrap();
    for (key, start, end) in [
        ("forge.filter1.cutoff", 160., 14000.),
        ("forge.osc1.level", 0.01, 0.42),
    ] {
        let points = &lanes.lanes.iter().find(|l| l.target == key).unwrap().points;
        assert_eq!((points[0].tick, points[0].value), (3840, start));
        assert_eq!((points[1].tick, points[1].value), (19199, end));
    }
    assert_eq!(roll.clips()[0].start(), Ticks(3840));
    let media = &live.media()[&roll.clips()[0].media()];
    assert_eq!(media.length_frames(), 307200);
    let mut wav = hound::WavReader::open(s.0.join(media.path_relative().unwrap())).unwrap();
    assert!(wav.samples::<f32>().any(|v| v.unwrap().abs() > 0.01));
    let mut count = 0;
    for file in live
        .media()
        .values()
        .filter(|v| v.path_relative().is_some_and(|p| p.starts_with("Forge-")))
    {
        assert_eq!(
            rizz_persist::paths::hash_file(&s.0.join(file.path_relative().unwrap())).unwrap(),
            file.content_hash().as_str()
        );
        count += 1;
    }
    assert_eq!(count, 3);
    assert_eq!(fs::read(input).unwrap(), before);
    let files = fs::read_dir(&s.0).unwrap().count();
    s.call(&["apply", "in.rizz.json", "-", "rise.rizz"], &recipe, false);
    assert_eq!(fs::read_dir(&s.0).unwrap().count(), files);
}

#[test]
fn riser_rejects_bad_ranges_rolls_and_budget_without_any_print() {
    let s = Session::new();
    let a = json!({"op":"riser","style":"noise","at_bar":2,"bars":2});
    for style in ["noise", "pitch", "both"] {
        let mut rise = a.clone();
        rise["style"] = json!(style);
        s.call(
            &["plan", "in.rizz.json", "-"],
            &json!({"version":1,"actions":[rise]}).to_string(),
            true,
        );
    }
    for (key, value) in [
        ("at_bar", json!(0)),
        ("at_bar", json!(260416)),
        ("bars", json!(0)),
        ("bars", json!(65)),
        ("to", json!("elsewhere")),
        ("style", json!("unknown")),
        ("snare_roll", json!(true)),
        ("snare_roll", json!("yes")),
    ] {
        let mut rise = a.clone();
        rise[key] = value;
        s.apply(json!([rise]), false);
    }
    s.apply(json!([a, a]), false);
    s.apply(
        json!([{"op":"riser","style":"pitch","at_bar":100,"bars":4}]),
        false,
    );
    assert_eq!(fs::read_dir(&s.0).unwrap().count(), 1);
}

#[test]
fn wobble_fallback_adds_a_bounded_insert_and_preserves_the_plugin() {
    use rizz_engine::automation::Lanes;
    let s = Session::new();
    let mut a = action();
    a["vowel"] = json!(true);
    s.apply(json!([a]), true);
    let result = rizz_persist::open_project(&s.0.join("out.rizz"), &NoCodec).unwrap();
    let lead = &result.document.tracks()[0];
    assert_eq!(lead.devices().len(), 2);
    assert!(matches!(lead.devices()[0].kind(), DeviceKind::Clap { .. }));
    let filter = &lead.devices()[1];
    assert!(matches!(
        filter.kind(),
        DeviceKind::Builtin(rizz_core::BuiltinKind::AutoFilter)
    ));
    let lanes = Lanes::read(lead).unwrap();
    assert_eq!(lanes.lanes.len(), 1);
    let lane = &lanes.lanes[0];
    assert_eq!(lane.device, filter.id());
    for (tick, value) in [(0, 0.), (3839, 0.), (3840, 100.), (7679, 100.), (7680, 0.)] {
        assert_eq!(lane.at(tick), Some(value));
    }
    let fields: Value = serde_json::from_str(lead.passthrough().as_json().unwrap()).unwrap();
    let motion = &fields[rizz_engine::modulators::KEY]["modulators"][0];
    assert_eq!(motion["targets"][0]["param"], "cutoff_hz");
    assert_eq!(motion["targets"][1]["param"], "vowel");
    assert_eq!(
        motion["source"]["depth_window"],
        json!({"start_tick":3840,"end_tick":7680})
    );
}

#[test]
fn wobble_reuses_a_local_filter_without_rewriting_existing_parameters() {
    let s = Session::new();
    let insert = json!({"op":"insert","track":"Lead","type":"builtin.auto_filter","params":{"resonance":69}});
    s.apply(json!([insert, action()]), true);
    let result = rizz_persist::open_project(&s.0.join("out.rizz"), &NoCodec).unwrap();
    let lead = &result.document.tracks()[0];
    assert_eq!(lead.devices().len(), 2);
    let reopened = s.call(&["inspect", "out.rizz"], "", true);
    assert_eq!(
        reopened["tracks"][0]["devices"][1]["params"]["resonance"],
        69.
    );
    assert!(
        rizz_engine::automation::Lanes::read(lead)
            .unwrap()
            .lanes
            .is_empty()
    );
}

#[test]
fn wobble_rejects_malformed_clocks_ranges_and_ambiguous_owners_before_writing() {
    let s = Session::new();
    for (key, bad) in [
        ("track", json!("Kit")),
        ("track", json!("missing")),
        ("vowel", json!(1)),
        ("step", json!("1/3")),
        ("depth", json!(1.1)),
        ("depth", json!(0)),
        ("pattern", json!([])),
        ("pattern", json!(["hold"])),
        ("pattern", json!(["1/08"])),
        ("pattern", json!(vec!["1/4"; 33])),
        ("bars", json!([2, 1])),
        ("bars", json!([0, 1])),
        ("bars", json!([1, 2, 3])),
        ("bars", json!([1, 260417])),
        ("bars", json!([1.5, 2])),
        ("typo", json!(true)),
    ] {
        let mut a = action();
        a[key] = bad;
        s.apply(json!([a]), false);
    }
    let insert = json!({"op":"insert","track":"Lead","type":"builtin.auto_filter"});
    s.apply(json!([insert, insert, action()]), false);
    assert_eq!(fs::read_dir(&s.0).unwrap().count(), 1);
}

#[test]
fn wobble_beat_detector_hears_the_requested_bar_after_saved_forge_reprint() {
    use rizz_engine::analysis::{spectral, wobble};
    let s = Session::new();
    let mut source = s.data("in.rizz.json");
    let track = &mut source["project"]["tracks"][0];
    track["devices"] = json!([]);
    let clip = &mut track["clips"][0];
    clip["length_ticks"] = json!(7680);
    let midi = &mut clip["org.rizzdaw.pattern"]["midi"];
    midi["bars"] = json!(2);
    midi["notes"] = json!([{"start":0,"duration":7680,"key":24,"velocity":100}]);
    fs::write(s.0.join("in.rizz.json"), source.to_string()).unwrap();
    let synth = json!({"op":"forge","track":"Lead","set":{
        "osc1.table":"Basic","osc1.pos":1.,"osc1.level":0.45,"filter1.mode":"low",
        "filter1.cutoff":0.2,"filter1.resonance":0.35}});
    let tempo = json!({"op":"tempo","bpm":150});
    let draft = json!({"version":1,"actions":[tempo,synth,action()]});
    s.call(&["plan", "in.rizz.json", "-"], &draft.to_string(), true);
    assert_eq!(fs::read_dir(&s.0).unwrap().count(), 1);
    s.apply(json!([tempo, synth]), true);
    let recipe = json!({"version":1,"actions":[action()]}).to_string();
    let old = fs::read(s.0.join("out.rizz")).unwrap();
    s.call(&["plan", "out.rizz", "-"], &recipe, true);
    s.call(&["apply", "out.rizz", "-", "edit.rizz"], &recipe, true);
    assert_eq!(old, fs::read(s.0.join("out.rizz")).unwrap());
    let render = |file: &str| {
        let path = s.0.join(file);
        let dsp = DspProcessorFactory::new();
        let host = ProjectForge::new(&path, &NoCodec, &dsp);
        let loaded = rizz_persist::open_project(&path, &host).unwrap();
        let lead = &loaded.document.tracks()[0];
        let id = lead.native_instrument().unwrap().id;
        let cache = MediaCacheProvider::from(rizz_media::MediaCache::new());
        let cfg = EngineConfig {
            sample_rate: 48000,
            max_block: 480,
            ..Default::default()
        };
        let plan = compile(&loaded.document, &cache, &host, &NoPlugins, cfg).unwrap();
        assert_eq!(plan.device_available(id), Some(true));
        let mut player = OfflineRenderer::new(plan.into(), 480).unwrap();
        let (l, r) = player.render(9 * 19200);
        l.into_iter()
            .zip(r)
            .map(|(a, b)| (f64::from(a) + f64::from(b)) * 0.5)
            .collect::<Vec<_>>()
    };
    let before = render("out.rizz");
    let after = render("edit.rizz");
    assert_eq!(before[..76800], after[..76800]);
    assert!(
        before[76800..]
            .iter()
            .zip(&after[76800..])
            .any(|(a, b)| (a - b).abs() > 0.001)
    );
    let report = spectral::analyze(&after, 48000, 0..after.len(), Some(150.)).unwrap();
    for (i, label) in ["1/4", "1/8", "1/8T", "1/16"].iter().enumerate() {
        let beat = (4 + i) * 19200..(5 + i) * 19200;
        let envelope: Vec<_> = report
            .frames
            .iter()
            .filter(|f| beat.contains(&(f.at_sample as usize)))
            .map(|f| f.wobble_dbfs)
            .collect();
        let detected = wobble::detect(&envelope, 150.);
        println!("A7 {label}: {detected:?}");
        assert_eq!(detected.division, *label);
        assert!((detected.rate_hz.unwrap() / ((i + 1) as f64 * 2.5) - 1.).abs() <= 0.03);
    }
}
