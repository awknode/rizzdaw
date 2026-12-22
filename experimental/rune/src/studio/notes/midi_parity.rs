use super::*;
use rune::{Cx, Env, Runtime};
use serde_json::{Value, json};
use std::{fs, path::Path};

// CLI new-song's Lead is a 512-attack arpeggio at 64 bars. Use the CLI
// notes replacement operation's exact row format; keep the final swung hit.
fn lead() -> Value {
    let mut midi = rizz_engine::compose::generate(&json!({
        "bars":64, "style":"arp", "tone":"Prism", "scale":"minor", "swing":31
    }))
    .unwrap();
    let notes = midi["notes"].as_array_mut().unwrap();
    notes.drain(8..124);
    assert_eq!(notes.len(), 396);
    midi
}

fn fixture(dir: &Path, future: bool) -> anyhow::Result<Studio> {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/afterglow");
    let mut file: Value = serde_json::from_slice(&fs::read(examples.join("Afterglow.rizz.json"))?)?;
    let project = &mut file["project"];
    project["media"] = json!([project["media"][0]]);
    project["media"][0]["abs_path"] = json!(examples.join("break.wav").canonicalize()?);
    project["tracks"] = json!([project["tracks"][0]]);
    let track = &mut project["tracks"][0];
    track["clips"] = json!([track["clips"][0]]);
    let clip = &mut track["clips"][0];
    clip["length_ticks"] = json!(64 * BAR);
    clip["org.rizzdaw.pattern"] = json!({"version":1,"instrument":"synth","midi":lead()});
    if future {
        clip["org.rizzdaw.pattern"]["midi"]["notes"][395]["future"] = json!([1, 2]);
    }
    let path = dir.join("Lead.rizz.json");
    fs::write(&path, serde_json::to_vec(&file)?)?;
    let mut s = Studio::new(crate::Score::load(&path, true)?);
    s.select_clip(0, 0);
    Ok(s)
}

fn spaced(rt: &Runtime<Studio>, prefix: &str) {
    let mut rects: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with(prefix)))
        .map(|e| e.rect)
        .collect();
    rects.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert!(rects.len() >= 2, "{prefix}");
    for pair in rects.windows(2) {
        assert!(pair[0][0] + pair[0][2] + 2. <= pair[1][0], "{pair:?}");
    }
}

fn hosts(mut s: Studio, writable: bool) -> anyhow::Result<Runtime<Studio>> {
    s.layout = Default::default();
    s.layout.bottom_tab = crate::layout::BottomTab::Editor;
    s.layout.bottom_open = true;
    s.layout.float_editor = false;
    s.layout.bottom_height_editor = 420.;
    s.switch(Page::Arrange);
    let mut rt = Runtime::new(s, crate::view, (1920., 1080.), Env::new(true, 1.));
    let check = |rt: &mut Runtime<Studio>| {
        rt.frame(0.016);
        rt.settle_all();
        assert_eq!(rt.find("notes-grid").is_some(), writable);
        assert_eq!(rt.find("notes-overview").is_some(), !writable);
        assert!(
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains("396 notes")))
        );
        spaced(rt, "notes-ruler-");
    };
    check(&mut rt);
    #[cfg(feature = "workspace-experimental")]
    {
        rt.update(|s, _| {
            crate::workspace::open(s);
            s.switch(Page::Notes);
        });
        assert!(crate::workspace::mounted(
            &rt.state,
            crate::workspace::Panel::Notes
        ));
        check(&mut rt);
    }
    rt.update(|s, _| {
        s.layout.bottom_open = false;
        s.switch(Page::Notes);
    });
    assert!(rt.state.page == Page::Notes);
    check(&mut rt);
    Ok(rt)
}

#[test]
fn swung_lead_is_editable_through_bar_64_in_all_hosts() -> anyhow::Result<()> {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let mut rt = hosts(fixture(dir.path(), false)?, true)?;
    let original = current(&rt.state).unwrap().clone();
    let grid = Controller::midi_grid(&original)?;
    let last = grid.notes[395];
    assert!(last.start > 63 * BAR);
    rt.update(|s, _| reveal_note(s, &original, last.start, last.key));
    rt.frame(0.016);
    let base = rt.state.notes.window.unwrap().start();
    rt.click(&note_cell_key(
        original.id(),
        last.key,
        last.start,
        base,
        grid.step,
    ));
    rt.frame(0.016);
    assert_eq!(selected_note_index(&rt.state, &original), Some(395));
    round_trip(&mut rt.state)
}

fn round_trip(s: &mut Studio) -> anyhow::Result<()> {
    let source = current(s).unwrap().clone();
    let mut fields: Value = serde_json::from_str(source.passthrough().as_json().unwrap())?;
    assert_eq!(fields["org.rizzdaw.pattern"]["midi"], lead());
    let ctl = &mut s.song.ctl;
    assert_eq!(ctl.midi_window(&source), 0..64 * BAR);
    ctl.set_note_velocity(&source, 395, 101)?;
    assert!(ctl.undo()? && ctl.redo()?);
    let saved = Controller::open(ctl.save_copy()?, true)?;
    let edited = &saved.project().tracks()[s.track].clips()[0];
    fields["org.rizzdaw.pattern"]["midi"]["notes"][395]["velocity"] = json!(101);
    assert_eq!(
        serde_json::from_str::<Value>(edited.passthrough().as_json().unwrap())?,
        fields
    );
    assert_eq!(edited.media(), source.media());
    Ok(())
}

#[test]
fn future_rows_have_no_edit_surface_and_reject_stale_writes() -> anyhow::Result<()> {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let s = fixture(dir.path(), true)?;
    let before = s.song.doc().clone();
    let mut rt = hosts(s, false)?;
    assert!(rt.find("notes-toolbar").is_none());
    let clip = current(&rt.state).unwrap().clone();
    assert!(
        rt.state
            .song
            .ctl
            .set_note_velocity(&clip, 395, 100)
            .is_err()
    );
    assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
    Ok(())
}

#[test]
fn editor_detail_labels_continue_past_bar_32_at_1080p() -> anyhow::Result<()> {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let mut rt = Runtime::new(
        fixture(dir.path(), false)?,
        |s, _: &mut Cx<Studio>| Palette::new(s.style, 1920., 1080., 1.).detail(s, 1460., 320.),
        (1460., 320.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    spaced(&rt, "detail-ruler-");
    assert!(rt.find("detail-ruler-192").is_some());
    Ok(())
}

#[test]
#[ignore = "Set RIZZDAW_CLI to the local CLI executable for a full new-song/apply round trip"]
fn actual_cli_apply_396_notes_round_trip() -> anyhow::Result<()> {
    let cli = std::env::var_os("RIZZDAW_CLI").expect("RIZZDAW_CLI");
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let song = dir.path().join("Song");
    let run = |args: &[&str]| -> anyhow::Result<()> {
        let out = std::process::Command::new(&cli)
            .current_dir(dir.path())
            .args(args)
            .output()?;
        anyhow::ensure!(out.status.success(), "{out:?}");
        Ok(())
    };
    run(&[
        "new-song", "Song", "--bars", "64", "--scale", "minor", "--swing", "31",
    ])?;
    let action = json!({"op":"notes","track":"Lead","notes":lead()["notes"]});
    fs::write(
        dir.path().join("recipe.json"),
        serde_json::to_vec(&json!({"version":1,"actions":[action]}))?,
    )?;
    run(&["apply", "Song/Song.rizz", "recipe.json", "Song/Edited.rizz"])?;
    let mut s = Studio::new(crate::Score::load(&song.join("Edited.rizz"), true)?);
    let lane = s
        .song
        .doc()
        .tracks()
        .iter()
        .position(|t| t.name() == "Lead")
        .unwrap();
    s.select_clip(lane, 0);
    let mut rt = hosts(s, true)?;
    round_trip(&mut rt.state)
}
