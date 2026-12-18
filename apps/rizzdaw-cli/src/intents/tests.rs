use super::*;
use rizz_core::{
    BuiltinKind, Clip, ClipId, DeviceId, DeviceKind, DeviceSlot, MediaId, MediaRef, ParamValues,
    Passthrough, ProjectId, ProjectMeta, Rgb, Ticks, TrackId, document::Blake3Hex,
};

fn fixture() -> (Document, Track) {
    let media = MediaId::new();
    let source = MediaRef::new(
        media,
        "stereo.wav",
        Blake3Hex::new("01".repeat(32)).unwrap(),
        2,
        48000,
        192000,
    )
    .unwrap();
    let doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Test",
        "2026-12-12T00:00:00Z",
        "0.9.0",
    ))
    .with_media(source.into());
    let track = Track::new(TrackId::new(), "Bass", Rgb::new(1, 2, 3)).with_clip(
        Clip::new(ClipId::new(), media, Ticks(0), Ticks(3840))
            .unwrap()
            .into(),
    );
    (doc, track)
}

fn view(doc: &Document) -> Value {
    json!({"project_id":doc.meta().id,"ppq":960,"revision":"ab".repeat(32)})
}

fn propose(doc: &Document, id: &str, args: &[&str]) -> Result<Option<Value>, String> {
    let params: Vec<_> = args.iter().map(|s| s.to_string()).collect();
    bind(id, &params, &"ab".repeat(32), doc, &view(doc))
}

#[test]
fn stale_inspection_ambiguous_selector_and_partial_drop_fail_closed() {
    let (doc, track) = fixture();
    let selector = format!("track={}", track.id());
    let doc = doc
        .with_track(track.into())
        .with_track(Track::new(TrackId::new(), "Bass", Rgb::new(0, 0, 0)).into());
    assert!(
        bind(
            "clear-mud",
            std::slice::from_ref(&selector),
            &"cd".repeat(32),
            &doc,
            &view(&doc)
        )
        .is_err()
    );
    assert!(propose(&doc, "clear-mud", &[]).is_err());
    let plan = propose(&doc, "clear-mud", &[&selector]).unwrap().unwrap();
    assert_eq!(
        plan["actions"][0]["track"],
        doc.tracks()[0].id().to_string()
    );
    let (doc, track) = fixture();
    let clip = Clip::new(
        ClipId::new(),
        track.clips()[0].media(),
        Ticks(90000),
        Ticks(3840),
    )
    .unwrap();
    let doc = doc.with_track(track.with_clip(clip.into()).into());
    assert!(
        propose(&doc, "harder-drop", &["track=Bass"])
            .unwrap_err()
            .contains("boundary")
    );
}

#[test]
fn matching_inserts_do_not_stack_and_conflicts_do_not_overwrite() {
    for (id, kind, params, conflict) in [
        (
            "clear-mud",
            BuiltinKind::Equalizer,
            ParamValues::new()
                .with("band3_mode", 0.)
                .with("band3_freq_hz", 280.)
                .with("band3_gain_db", -3.)
                .with("band3_q", 1.),
            "hz=290",
        ),
        (
            "widen-chorus",
            BuiltinKind::Imager,
            ParamValues::new()
                .with("width", 120.)
                .with("mono_bass_hz", 120.),
            "width=125",
        ),
    ] {
        let (doc, track) = fixture();
        let slot = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(kind)).with_params(params);
        let other = DeviceSlot::new(
            DeviceId::new(),
            DeviceKind::Builtin(BuiltinKind::AutoFilter),
        );
        let target = slot.id();
        let unrelated = other.id();
        let track = track.with_devices(vec![slot.into(), other.into()]);
        let plain = doc.clone().with_track(track.clone().into());
        assert!(propose(&plain, id, &["track=Bass"]).unwrap().is_none());
        assert!(propose(&plain, id, &["track=Bass", conflict]).is_err());
        let modulate = |device: DeviceId, param: &str| {
            let data = json!({"org.rizzdaw.modulators":{"version":1,"modulators":[{"slot":0,
                "source":{"type":"lfo","shape":"sine","sync":"1/4","retrigger":"transport"},
                "targets":[{"device":device,"param":param,"depth":0.4,"polarity":"bipolar"}]}]}});
            doc.clone().with_track(
                track
                    .clone()
                    .with_passthrough(Passthrough::from_json(data.to_string()))
                    .into(),
            )
        };
        assert!(
            propose(&modulate(unrelated, "cutoff_hz"), id, &["track=Bass"])
                .unwrap()
                .is_none()
        );
        let param = if id == "clear-mud" {
            "band3_gain_db"
        } else {
            "width"
        };
        assert!(
            propose(&modulate(target, param), id, &["track=Bass"])
                .unwrap_err()
                .contains("modulation")
        );
    }
}

#[test]
fn clear_mud_requires_the_normal_eq_signal_path() {
    let check = |enabled, solo, bell_solo| {
        let (doc, track) = fixture();
        let params = ParamValues::new()
            .with("band1_enabled", enabled)
            .with("band1_solo", solo)
            .with("band3_enabled", 1.)
            .with("band3_mode", 0.)
            .with("band3_freq_hz", 280.)
            .with("band3_gain_db", -3.)
            .with("band3_q", 1.)
            .with("band3_solo", bell_solo);
        let eq = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Equalizer))
            .with_params(params);
        let doc = doc.with_track(track.with_devices(vec![eq.into()]).into());
        propose(&doc, "clear-mud", &["track=Bass"])
    };
    assert!(check(1., 1., 0.).unwrap_err().contains("EQ solo"));
    assert!(check(0., 0., 1.).unwrap_err().contains("EQ solo"));
    assert!(check(0., 1., 0.).unwrap().is_none());
}

#[test]
fn talking_bass_recognizes_a7_formant_motion_by_destination_and_rate() {
    let (doc, track) = fixture();
    let id = DeviceId::new();
    let slot = DeviceSlot::new(id, DeviceKind::Builtin(BuiltinKind::AutoFilter))
        .with_params(ParamValues::new().with("mode", 4.));
    let motion = json!({"org.rizzdaw.modulators":{"version":1,"modulators":[{"slot":0,
        "source":{"type":"lfo","shape":"sine","sync":"1/4","phase_deg":90.,"retrigger":"transport",
            "pattern":{"mode":"reset","steps":[{"length":"1/4","rate":"1/8"},{"length":"1/4","rate":"1/8T"},
                {"length":"1/4","rate":"1/16"},{"length":"1/4","rate":"1/8T"}]}},
        "targets":[{"device":id,"param":"cutoff_hz","depth":0.6,"polarity":"bipolar"},
                   {"device":id,"param":"vowel","depth":0.6,"polarity":"unipolar"}]}]}});
    let track = track
        .with_devices(vec![slot.into()])
        .with_passthrough(Passthrough::from_json(motion.to_string()));
    let plain = doc.clone().with_track(track.clone().into());
    assert!(propose(&plain, "talking-bass", &[]).unwrap().is_none());
    assert!(propose(&plain, "talking-bass", &["depth=61"]).is_err());
    use rizz_engine::automation::{Lane, Lanes, Parameter, Point, Shape};
    let mut bank = Lanes::default();
    bank.lanes.push(Lane {
        device: id,
        parameter: Parameter::Builtin {
            kind: BuiltinKind::AutoFilter,
            key: "mix".into(),
        },
        points: vec![Point {
            tick: 0,
            value: 0.,
            shape: Shape::Step,
        }],
    });
    let data = bank.apply(&track).unwrap();
    let dry = doc.with_track(track.with_passthrough(data).into());
    assert!(
        propose(&dry, "talking-bass", &[])
            .unwrap_err()
            .contains("mix")
    );
}

// A structurally valid score with one bar of wrapper padding on either side.
fn printed(name: &str, shape: &str, duration: i64, mode: &str) -> (Document, Track, MediaId) {
    let (doc, track) = fixture();
    let media = track.clips()[0].media();
    let device = DeviceId::new();
    let lane = |target: &str, low: f64, high: f64| {
        json!({"target":target,"points":[
        {"tick":3840,"value":low,"shape":shape},{"tick":19199,"value":high,"shape":"linear"}]})
    };
    let fields = json!({"org.rizzdaw.forge":{"id":device,"version":1,"enabled":true,"patch":{"version":1,"set":{"osc1.table":"White Rapids","osc2.level":0.,"filter1.mode":mode}}},
        "org.rizzdaw.forge-lanes":{"version":1,"lanes":[lane("forge.filter1.cutoff",160.,14000.),lane("forge.osc1.level",0.01,0.42),lane("forge.osc1.pos",0.1,0.95)]}});
    let pattern = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
        "version":1,"bars":4,"step":240,"root":0,"scale":"Chromatic","tone":"Silk",
        "notes":[{"start":0,"duration":duration,"key":48,"velocity":100}]}}});
    let source = Clip::new(ClipId::new(), media, Ticks(3840), Ticks(15360))
        .unwrap()
        .with_passthrough(Passthrough::from_json(pattern.to_string()));
    let score = rizz_engine::forge_score::extension(
        &doc,
        device,
        &[source],
        Blake3Hex::new("02".repeat(32)).unwrap(),
    )
    .unwrap();
    let print = MediaId::new();
    let doc = doc.with_media(
        MediaRef::new(
            print,
            "print.wav",
            Blake3Hex::new("03".repeat(32)).unwrap(),
            2,
            48000,
            576000,
        )
        .unwrap()
        .into(),
    );
    let wrapper = Clip::new(ClipId::new(), print, Ticks(0), Ticks(23040))
        .unwrap()
        .with_passthrough(Passthrough::from_json(
            json!({"org.rizzdaw.forge-score":score}).to_string(),
        ));
    let track = Track::new(TrackId::new(), name, Rgb::new(0, 0, 0))
        .with_clip(wrapper.into())
        .with_passthrough(Passthrough::from_json(fields.to_string()));
    (doc, track, media)
}

#[test]
fn sidechain_ignores_both_ends_of_forge_wrapper_padding() {
    for (printed_name, other) in [("Bass", "Kick"), ("Kick", "Bass")] {
        let (doc, track, media) = printed(printed_name, "linear", 15360, "low");
        let doc = doc.with_track(track.into());
        for start in [0, 3840, 19200] {
            let clip = Clip::new(ClipId::new(), media, Ticks(start), Ticks(3840)).unwrap();
            let key = Track::new(TrackId::new(), other, Rgb::new(0, 0, 0)).with_clip(clip.into());
            let result = propose(&doc.clone().with_track(key.into()), "sidechain-bass", &[]);
            if start == 3840 {
                assert!(result.unwrap().is_some());
            } else {
                assert!(result.unwrap_err().contains("no overlapping"));
            }
        }
    }
}

#[test]
fn sidechain_refuses_ownerless_scores_on_either_track() {
    for (name, other) in [("Bass", "Kick"), ("Kick", "Bass")] {
        let (doc, track, media) = printed(name, "linear", 15360, "low");
        let mut data: Value = serde_json::from_str(track.passthrough().as_json().unwrap()).unwrap();
        data.as_object_mut().unwrap().remove("org.rizzdaw.forge");
        let orphan = track.with_passthrough(Passthrough::from_json(data.to_string()));
        let intro = Clip::new(ClipId::new(), media, Ticks(0), Ticks(3840)).unwrap();
        let plain = Track::new(TrackId::new(), other, Rgb::new(0, 0, 0)).with_clip(intro.into());
        let doc = doc.with_track(orphan.into()).with_track(plain.into());
        assert!(
            propose(&doc, "sidechain-bass", &[])
                .unwrap_err()
                .contains("without an instrument owner")
        );
    }
}

#[test]
fn build_signature_requires_linear_ramps_full_note_and_drum_snapshot() {
    use rizz_engine::rack::Rack;
    let args = ["first=2", "bars=4"];
    let mut rack = Rack::preset("empty").unwrap();
    crate::rack::apply_build(&mut rack, 4).unwrap();
    let build = |shape: &str, duration: i64, mode: &str| {
        let (doc, rise, media) = printed("FX Rise 2", shape, duration, mode);
        let doc = doc.with_track(rise.into());
        assert!(propose(&doc, "add-build", &args).is_err());
        let clip = Clip::new(ClipId::new(), media, Ticks(3840), Ticks(15360))
            .unwrap()
            .with_passthrough(Passthrough::from_json(
                json!({"org.rizzdaw.rack":rack}).to_string(),
            ));
        let roll =
            Track::new(TrackId::new(), "Snare Build 2", Rgb::new(0, 0, 0)).with_clip(clip.into());
        doc.with_track(roll.into())
    };
    let doc = build("linear", 15360, "low");
    assert!(propose(&doc, "add-build", &args).unwrap().is_none());
    assert!(propose(&doc, "add-build", &["first=2", "bars=8"]).is_err());
    for altered in [
        build("step", 15360, "low"),
        build("curved", 15360, "low"),
        build("linear", 960, "low"),
        build("linear", 15360, "off"),
    ] {
        assert!(
            propose(&altered, "add-build", &args)
                .unwrap_err()
                .contains("build differs")
        );
    }
}
