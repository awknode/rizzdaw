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
    // Live FX must work without either the roll or compatibility media.
    let solo = (*live).clone().with_tracks(vec![fx.clone()]);
    let cache = MediaCacheProvider::from(rizz_media::MediaCache::new());
    let plan = compile(
        &solo,
        &cache,
        &host,
        &NoPlugins,
        EngineConfig::new(48000, 480),
    )
    .unwrap();
    assert_eq!(
        plan.device_available(fx.native_instrument().unwrap().id),
        Some(true)
    );
    let mut player = OfflineRenderer::new(plan.into(), 480).unwrap();
    let (l, r) = player.render(5 * 76800);
    for channel in [l, r] {
        assert!(channel[..76800].iter().all(|&x| x == 0.));
        assert!(
            channel[76800..]
                .iter()
                .all(|x| x.is_finite() && x.abs() < 1.)
        );
        assert!(channel[4 * 76800..].iter().any(|x| x.abs() > 0.001));
    }
    assert_eq!(fs::read(input).unwrap(), before);
    let files = fs::read_dir(&s.0).unwrap().count();
    s.call(&["apply", "in.rizz.json", "-", "rise.rizz"], &recipe, false);
    assert_eq!(fs::read_dir(&s.0).unwrap().count(), files);
}

#[test]
fn two_roll_chunks_share_the_absolute_rounded_drop_grid() {
    let s = Session::new();
    let rise = json!({"op":"riser","style":"noise","at_bar":3,"bars":8,"snare_roll":true});
    s.apply(json!([rise,{"op":"tempo","bpm":140}]), true);
    let path = s.0.join("out.rizz");
    let dsp = DspProcessorFactory::new();
    let host = ProjectForge::new(&path, &NoCodec, &dsp);
    let doc = rizz_persist::open_project(&path, &host).unwrap().document;
    assert!(doc.tracks()[3].native_instrument().is_some());
    let clips = doc.tracks()[4].clips();
    assert_eq!(clips.len(), 2);
    let edge = |bar: u64| (bar as f64 * 240. * 48000. / 140.).round() as u64;
    for (clip, bar) in clips.iter().zip([2, 6]) {
        assert_eq!(clip.start(), Ticks(bar as i64 * 3840));
        let media = &doc.media()[&clip.media()];
        assert_eq!(media.length_frames(), edge(bar + 4) - edge(bar));
        let wav = hound::WavReader::open(s.0.join(media.path_relative().unwrap())).unwrap();
        assert_eq!(u64::from(wav.duration()), media.length_frames());
    }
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
        ("at_bar", json!(1.5)),
        ("at_bar", json!(i64::MAX)),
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
        json!([a,{"op":"wobble","track":"FX Rise 2","pattern":["1/3"]}]),
        false,
    );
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
fn wobble_reuse_respects_mode_and_existing_wet_automation() {
    let s = Session::new();
    let mut a = action();
    a["vowel"] = json!(true);
    let mut insert = json!({"op":"insert","type":"builtin.auto_filter","track":"Lead"});
    s.apply(json!([insert, a]), false);
    insert["params"] = json!({"mode":"formant","mix":0});
    s.apply(json!([insert, a]), false);
    let mut later = action();
    later["bars"] = json!([3, 4]);
    s.apply(json!([action(), later]), false);
    assert_eq!(fs::read_dir(&s.0).unwrap().count(), 1);
    let mix = json!({"op":"automate","track":"Lead","target":"device:builtin.auto_filter/mix","points":[{"tick":3840,"value":35},{"tick":7679,"value":65}]});
    s.apply(json!([insert, mix, a]), true);
    let doc = rizz_persist::open_project(&s.0.join("out.rizz"), &NoCodec)
        .unwrap()
        .document;
    let t = &doc.tracks()[0];
    assert_eq!(t.devices().len(), 2);
    let lanes = rizz_engine::automation::Lanes::read(t).unwrap();
    assert_eq!(lanes.lanes.len(), 1);
    assert_eq!(lanes.lanes[0].at(3840), Some(35.));
    assert_eq!(lanes.lanes[0].at(7679), Some(65.));
    let fields: Value = serde_json::from_str(t.passthrough().as_json().unwrap()).unwrap();
    let routes = &fields[rizz_engine::modulators::KEY]["modulators"][0]["targets"];
    for (i, key) in ["cutoff_hz", "vowel"].into_iter().enumerate() {
        assert_eq!(routes[i]["device"], json!(t.devices()[1].id()));
        assert_eq!(routes[i]["param"], key);
    }
}

#[test]
fn wobble_rejects_malformed_clocks_ranges_and_ambiguous_owners_before_writing() {
    let s = Session::new();
    for (key, bad) in [
        ("track", json!("Kit")),
        ("track", json!("missing")),
        ("vowel", json!(1)),
        ("step", json!("1/3")),
        ("step", json!("hold")),
        ("step", Value::Null),
        ("depth", json!(1e-80)),
        ("depth", json!(1.1)),
        ("depth", json!(0)),
        ("pattern", json!([])),
        ("pattern", json!(["hold"])),
        ("pattern", json!(["1/8", null])),
        ("pattern", json!(["1/4",{"rate":"1/8"}])),
        ("pattern", json!(["1/08"])),
        ("pattern", json!(vec!["1/4"; 33])),
        ("bars", json!([2, 1])),
        ("bars", json!([0, 1])),
        ("bars", json!([1, 2, 3])),
        ("bars", json!([1, 260417])),
        ("bars", json!([1.5, 2])),
        ("bars", json!([1, 18446744073709551615u64])),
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
    for bpm in [140., 150.] {
        check_sustained_c1(bpm);
    }
}

fn check_sustained_c1(bpm: f64) {
    use rizz_engine::analysis::{spectral, wobble};
    let edge = |beat: usize| (beat as f64 * 60. * 48000. / bpm).round() as usize;
    let s = Session::new();
    let mut source = s.data("in.rizz.json");
    let track = &mut source["project"]["tracks"][0];
    track["devices"] = json!([]);
    let clip = &mut track["clips"][0];
    clip["length_ticks"] = json!(19200);
    let midi = &mut clip["org.rizzdaw.pattern"]["midi"];
    midi["bars"] = json!(5);
    midi["notes"] = json!([{"start":0,"duration":19200,"key":24,"velocity":100}]);
    fs::write(s.0.join("in.rizz.json"), source.to_string()).unwrap();
    let synth = json!({"op":"forge","track":"Lead","set":{
        "osc1.table":"Basic","osc1.pos":1.,"osc1.level":0.45,"filter1.mode":"low",
        "filter1.cutoff":0.2,"filter1.resonance":0.35}});
    let tempo = json!({"op":"tempo","bpm":bpm});
    let mut motion = action();
    motion["bars"] = json!([2, 4]);
    let draft = json!({"version":1,"actions":[tempo,synth,motion]});
    s.call(&["plan", "in.rizz.json", "-"], &draft.to_string(), true);
    assert_eq!(fs::read_dir(&s.0).unwrap().count(), 1);
    s.apply(json!([tempo, synth]), true);
    let recipe = json!({"version":1,"actions":[motion]}).to_string();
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
        player.render(edge(20))
    };
    let before = render("out.rizz");
    let after = render("edit.rizz");
    for (dry, wet) in [(&before.0, &after.0), (&before.1, &after.1)] {
        assert!(
            dry[..edge(4)]
                .iter()
                .zip(wet)
                .all(|(x, y)| x.to_bits() == y.to_bits())
        );
        assert!(
            dry[edge(4)..edge(8)]
                .iter()
                .zip(&wet[edge(4)..])
                .any(|(x, y)| (x - y).abs() > 0.001)
        );
        // The depth ends exactly at beat 16; a stateful filter and its
        // destination ramp still ring out. Compare after one settling beat.
        assert!(
            dry[edge(17)..]
                .iter()
                .zip(&wet[edge(17)..])
                .all(|(x, y)| x.to_bits() == y.to_bits())
        );
    }
    let mono: Vec<_> = after
        .0
        .iter()
        .zip(&after.1)
        .map(|(&l, &r)| (f64::from(l) + f64::from(r)) * 0.5)
        .collect();
    let report = spectral::analyze(&mono, 48000, 0..mono.len(), Some(bpm)).unwrap();
    let detect = |n| {
        let beat = edge(n)..edge(n + 1);
        let envelope: Vec<_> = report
            .frames
            .iter()
            .filter(|f| beat.contains(&(f.at_sample as usize)))
            .map(|f| f.wobble_dbfs)
            .collect();
        wobble::detect(&envelope, bpm)
    };
    // The first centered spectra include the preceding unmodulated C1.
    // Keep that diagnostic, but measure a complete interior bar as in M7.
    println!("A7 {bpm} BPM activation 1/4: {:?}", detect(4));
    for (i, label) in ["1/4", "1/8", "1/8T", "1/16"].iter().enumerate() {
        let detected = detect(8 + i);
        println!("A7 {bpm} BPM interior {label}: {detected:?}");
        assert_eq!(detected.division, *label);
        assert!((detected.rate_hz.unwrap() / ((i + 1) as f64 * bpm / 60.) - 1.).abs() <= 0.03);
    }
}
