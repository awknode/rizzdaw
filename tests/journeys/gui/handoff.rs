//! A saved project, not window coordinates, is the agent-to-human handoff.
use super::*;
use crate::driver::run;
use rizz_engine::mix::Patch;
use rizz_ui::keymap::CommandId;
use rizzdaw::midi::MidiStudio;
use std::fs;

#[test]
fn agent_recipe_opens_as_an_editable_native_song() {
    let case = Case::new("Agent handoff");
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/afterglow");
    let source = case.dir.join("Afterglow-Mix.rizz.json");
    for file in [
        "Afterglow-Mix.rizz.json",
        "break.wav",
        "chords.wav",
        "glass.wav",
        "sub.wav",
    ] {
        fs::copy(demo.join(file), case.dir.join(file)).unwrap();
    }
    run(case
        .cli()
        .arg("apply")
        .arg(&source)
        .arg(demo.join("moonrise.recipe.json"))
        .arg(case.song()));
    let mut h = launch(&case.dir, Some(case.song()));
    settle(&mut h);
    let track = session(&h)
        .document()
        .tracks()
        .iter()
        .find(|t| t.name() == "Lead")
        .unwrap();
    let patch = Patch::read(track).unwrap();
    assert_eq!(patch.cutoff.len(), 4);
    assert_eq!(patch.cutoff[1].tick, 7680);
    assert_eq!(patch.cutoff[1].value, 9200.);
    let json: serde_json::Value =
        serde_json::from_str(track.clips()[0].passthrough().as_json().unwrap()).unwrap();
    let mut roll = MidiStudio::default();
    roll.restore(&json["org.rizzdaw.pattern"]["midi"]).unwrap();
    assert_eq!(roll.length_ticks(), 15360);
    assert!(!roll.notes().is_empty());
    h.state_mut().as_mut().unwrap().command(CommandId::MixMap);
    h.run_steps(4);
    h.get_by_label("Back").click();
    h.run_steps(3);
    assert!(!session(&h).is_dirty());
    assert_eq!(
        fs::read(source).unwrap(),
        fs::read(demo.join("Afterglow-Mix.rizz.json")).unwrap()
    );
}
