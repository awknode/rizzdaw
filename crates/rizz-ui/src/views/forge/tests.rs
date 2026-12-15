use super::*;
use crate::vm::forge::{Mapping, Target};
use egui_kittest::{Harness, kittest::Queryable};
use rizz_core::{DeviceId, TrackId};

#[test]
fn forge_editor_pages_1280x720() {
    use crate::vm::forge::{Preset, analysis::Frames};
    use egui_kittest::wgpu::{WgpuTestRenderer, create_render_state, default_wgpu_setup};
    use rizz_dsp::forge::recipes;
    let Some(path) = std::env::var_os("RIZZ_FORGE_CAPTURE") else {
        return;
    };
    let folder = std::path::PathBuf::from(path);
    assert!(folder.is_absolute());
    std::fs::create_dir(&folder).expect("choose a fresh capture directory");
    let mut editor = Editor::default();
    let mut draft = fixture();
    let maps = mappings();
    let presets = [Preset {
        name: draft.name().into(),
        patch: draft.patch().clone(),
        mappings: maps.clone(),
    }];
    let basic = recipes::find("Basic").unwrap();
    let first = Frames::build(basic);
    let waveform = first.samples(0.5);
    let second = &recipes::ALL[4];
    draft.set("osc2.table", json!(second.name)).unwrap();
    draft.set_plain("osc2.pos", 0.625).unwrap();
    draft.set("filter2.mode", json!("high")).unwrap();
    draft.set_plain("filter2.cutoff", 125.).unwrap();
    editor.sound.frames = [Some(first), Some(Frames::build(second))];
    let renderer = WgpuTestRenderer::from_render_state(create_render_state(
        default_wgpu_setup(),
        egui_wgpu::RendererOptions::PREDICTABLE,
    ));
    let mut h = Harness::builder()
        .with_size(vec2(1280., 720.))
        .with_step_dt(1. / 60.)
        .with_context_setup(theme::install)
        .renderer(renderer)
        .build_ui_state(
            move |ui, (editor, draft): &mut (Editor, Draft)| {
                editor.show(
                    ui,
                    draft,
                    Inputs {
                        presets: &presets,
                        waveform: &waveform,
                        mappings: &maps,
                    },
                );
            },
            (editor, draft),
        );
    for (page, file) in [
        (Page::Simple, "simple"),
        (Page::Oscillators, "oscillators"),
        (Page::Filter, "filter"),
        (Page::Mod, "mod"),
    ] {
        h.state_mut().0.page = page;
        h.event(egui::Event::PointerGone);
        h.run_steps(12);
        let frame = h.render().expect("Forge editor snapshot");
        assert_eq!(frame.dimensions(), (1280, 720));
        frame
            .save(folder.join(format!("{file}-1280x720.png")))
            .unwrap();
    }
}

fn fixture() -> Draft {
    Draft::new(Target{track:TrackId::new(),slot:DeviceId::new(),revision:14},json!({"version":1,"preset":"Wobble 1/8T","set":{
        "osc1.table":"Basic","osc1.pos":0.5,"osc1.level":0.45,"filter1.mode":"low","filter1.cutoff":0.534,"filter1.resonance":0.35,
        "lfo1.global":true,"lfo1.origin":"transport","lfo1.shape":"sine","lfo1.sync":"1/8T","lfo1.bipolar":true},
        "route":[{"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":0.32}]})).unwrap()
}

fn mappings() -> Vec<Mapping> {
    [
        ("Wobble Rate", "lfo1.sync"),
        ("Depth", "matrix.1.depth"),
        ("Grit", "filter1.drive"),
        ("Vowel", "filter1.vowel"),
    ]
    .into_iter()
    .map(|(label, key)| Mapping {
        label: label.into(),
        key: key.into(),
    })
    .collect()
}

#[test]
fn narrow_editor_accessible_controls_and_cancel() {
    let mut d = fixture();
    let before = d.patch().clone();
    d.set_plain("filter1.cutoff", 300.).unwrap();
    let mut h = Harness::builder()
        .with_size(vec2(440., 720.))
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, (e, d, action): &mut (Editor, Draft, Option<Action>)| {
                if let Some(a) = e.show(
                    ui,
                    d,
                    Inputs {
                        mappings: &mappings(),
                        ..Inputs::default()
                    },
                ) {
                    *action = Some(a);
                }
            },
            (Editor::default(), d, None),
        );
    h.run_steps(3);
    h.get_by_label("Depth · matrix.1.depth");
    h.get_by_label("Filter").click();
    h.run_steps(3);
    assert!(h.get_by_label("Cutoff · filter1.cutoff").rect().right() <= 440.);
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert_eq!(h.state().2, Some(Action::Cancel));
    assert_eq!(h.state().1.patch(), &before);
}
