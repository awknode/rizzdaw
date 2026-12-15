use super::*;
use crate::vm::forge::{Mapping, Target};
use egui_kittest::{Harness, kittest::Queryable};
use rizz_core::{DeviceId, TrackId};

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
