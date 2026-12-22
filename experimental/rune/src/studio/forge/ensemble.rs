//! FW217–222 from experimental/forge-visual-model/expressive-patches at
//! f974e8364d5072cb5db54262ff89c72e98ffc512. The six v1 files are verbatim.
//! Practice prompts are instructions for the musician; no MIDI is inserted.
use super::super::{CAPTION, LABEL, edit};
use super::{
    Dock, Draft, Editor, El, OnceLock, Preset, Studio, Target, Tokens, busy, col,
    custom_preset_from_draft, dock, fx, row, text,
};
use rizz_engine::forge_node::lanes::Lanes;

struct Study {
    raw: &'static str,
    range: &'static str,
    prompt: &'static str,
}

const STUDIES: [Study; 6] = [
    Study {
        raw: include_str!("ensemble/fw217-hush-felt-keys.patch.json"),
        range: "53–79",
        prompt: "Break C4–G4–C5–E5 into eighths. Play harder for more chime.",
    },
    Study {
        raw: include_str!("ensemble/fw218-lantern-field-pad.patch.json"),
        range: "48–76",
        prompt: "Hold C3–G3–C4–E♭4–G4 for two bars. Follow the synced filter sweep.",
    },
    Study {
        raw: include_str!("ensemble/fw219-twine-octave-bass.patch.json"),
        range: "28–48",
        prompt: "Play C2–C3–C2–G2 in quarters. Overlap the octaves for glide.",
    },
    Study {
        raw: include_str!("ensemble/fw220-copper-rain-mallet.patch.json"),
        range: "64–88",
        prompt: "Repeat C5–E5–G5–A5 in eighths. Accent every other strike.",
    },
    Study {
        raw: include_str!("ensemble/fw221-glass-meridian-lead.patch.json"),
        range: "67–91",
        prompt: "Overlap C5–D5–E5–G5–E5–D5. Lean into G5 to open the filter.",
    },
    Study {
        raw: include_str!("ensemble/fw222-static-bloom-percussion.patch.json"),
        range: "35–72",
        prompt: "Tap C2 on beats and F♯2 between. Vary touch over the stepped filter.",
    },
];

pub(super) fn sounds(target: Target) -> Result<&'static [Preset], &'static str> {
    static BANK: OnceLock<Result<Vec<Preset>, String>> = OnceLock::new();
    BANK.get_or_init(|| {
        // Include the other examples in the canonical duplicate-name check.
        let mut bank = super::sounds(target)?.to_vec();
        let start = bank.len();
        for study in &STUDIES {
            let patch = serde_json::from_str(study.raw).map_err(|e| e.to_string())?;
            let probe = Draft::new(target, patch)?;
            bank.push(custom_preset_from_draft(probe.name(), &probe, &[], &bank)?);
        }
        Ok(bank.split_off(start))
    })
    .as_deref()
    .map_err(String::as_str)
}

fn check_lanes(
    lanes: &Lanes,
    instrument: &rizz_core::NativeInstrumentSlot,
    sound: &Preset,
) -> Result<(), String> {
    let mut slot = instrument.clone();
    slot.patch_json = sound.patch.to_string();
    lanes.check_instrument(&slot)
}

fn load(s: &mut Studio, target: Target, sound: &'static Preset) -> Result<(), String> {
    // Avoid even staging a replacement that would retarget a signed lane.
    let track = s
        .song
        .doc()
        .track(target.track)
        .ok_or("Missing Forge track")?;
    let slot = track
        .native_instrument()
        .filter(|slot| slot.id == target.slot && slot.enabled)
        .ok_or("Forge instrument changed")?;
    check_lanes(&Lanes::read(track)?, slot, sound)?;
    edit(s, target, |d| {
        if d.dirty() {
            return Err(super::DIRTY.into());
        }
        d.select(sound)
    });
    if !s.notice.is_empty() {
        return Err(s.notice.clone());
    }
    if let Some(e) = &mut s.forge.editor {
        e.examples.selected = Some(&sound.name);
        e.examples.staged_revision = Some(e.draft.edit_revision());
        e.changes = Default::default();
        s.forge.controls = Default::default();
    }
    Ok(())
}

pub(super) fn view(s: &Studio, e: &Editor, t: Tokens, dock: &Dock, index: usize) -> El {
    let target = e.draft.target();
    let bank = match sounds(target) {
        Ok(bank) => bank,
        Err(message) => {
            return text("Ensemble unavailable")
                .font(CAPTION)
                .color(t.warning)
                .help(message);
        }
    };
    let sound = &bank[index];
    let study = &STUDIES[index];
    let revision = e.draft.edit_revision();
    let current = super::guard(s, e);
    // Only an untouched audition may be discarded without leaving Perform.
    // An edit followed by a manual value reset still advances the revision.
    let staged = e.examples.staged_revision == Some(revision)
        && e.examples.selected == Some(sound.name.as_str())
        && e.examples.is_selected(&e.draft);
    let reason = busy(s, e, target).or_else(|| (e.dirty() && !staged).then_some(super::DIRTY));
    let browse = reason.is_none() && !staged;
    let mut controls = row().center_y().gap(6.);
    for (key, label, width, next) in [
        ("forge-ensemble-back", "‹ Variations", 108., None),
        (
            "forge-ensemble-prev",
            "Previous",
            86.,
            Some((index + bank.len() - 1) % bank.len()),
        ),
        (
            "forge-ensemble-next",
            "Next",
            66.,
            Some((index + 1) % bank.len()),
        ),
    ] {
        let hint = next.map_or_else(
            || "Back to the three draft sounds".to_owned(),
            |i| {
                format!(
                    "{label}: {} · Now browsing {} · {}",
                    bank[i].name, sound.name, study.prompt
                )
            },
        );
        let face = fx::button(t, key, label, width, false, browse, |_| {})
            .label(hint.clone())
            .help(hint);
        controls = controls.child(if browse {
            let current = current.clone();
            dock.button(face, key, move |s, tx| {
                if !tx.key_repeat()
                    && current(s)
                    && let Some(e) = &mut s.forge.editor
                {
                    e.examples.ensemble = next;
                    dock::focus(
                        s,
                        tx,
                        if next.is_some() {
                            key
                        } else {
                            "forge-ensemble"
                        },
                    );
                }
            })
        } else {
            face
        });
    }
    let (key, label, hint) = if staged {
        (
            "forge-ensemble-unload",
            "Unload",
            "Discard this unchanged example and return to the applied sound",
        )
    } else {
        (
            "forge-ensemble-load",
            "Load draft",
            "Load into the editor · Apply saves settings only",
        )
    };
    let face = fx::button(t, key, label, 108., false, reason.is_none(), |_| {})
        .label(format!(
            "{label} · {} · suggested MIDI {} · {}",
            sound.name, study.range, study.prompt
        ))
        .help(reason.unwrap_or(hint));
    let action = if reason.is_none() {
        dock.button(face, key, move |s, tx| {
            if tx.key_repeat() || !current(s) {
                return;
            }
            if staged {
                edit(s, target, |draft| {
                    draft.cancel();
                    Ok(())
                });
                if s.notice.is_empty()
                    && let Some(e) = &mut s.forge.editor
                {
                    e.examples.selected = None;
                    e.examples.staged_revision = None;
                    e.changes = Default::default();
                    s.forge.controls = Default::default();
                    dock::focus(s, tx, "forge-ensemble-next");
                }
            } else if let Err(message) = load(s, target, sound) {
                s.notice = message;
            } else {
                s.notice = format!("{} · draft · Apply keeps settings only", sound.name);
                dock::focus(s, tx, "forge-ensemble-unload");
            }
        })
    } else {
        face
    };
    // Retire held presses on an old row while keeping the focus key stable.
    controls = controls.child(
        row()
            .key(format!(
                "ensemble-{index}-{}",
                super::super::comparison::key(e)
            ))
            .child(action),
    );
    let status = reason.unwrap_or(if staged {
        "Compare with the applied patch · Unload to browse again"
    } else {
        "Load draft, then Audition with your track’s MIDI"
    });
    col()
        .key("forge-examples")
        .items_center()
        .gap(4.)
        .child(controls)
        .child(
            text(format!(
                "Ensemble {}/{} · {} · MIDI {}",
                index + 1,
                bank.len(),
                sound.name,
                study.range
            ))
            .key("forge-ensemble-title")
            .font(LABEL)
            .color(t.text),
        )
        .child(
            text(study.prompt)
                .key("forge-ensemble-study")
                .font(CAPTION)
                .color(t.accent),
        )
        .child(text(status).font(CAPTION).color(t.secondary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_engine::{
        automation::{Point, Shape},
        forge_patch::RecipeBanks,
    };

    fn target() -> Target {
        Target {
            track: rizz_core::TrackId::new(),
            slot: rizz_core::DeviceId::new(),
            revision: 7,
        }
    }

    #[test]
    fn all_six_bind_for_audition_and_keep_signed_depths_on_custom_apply() -> Result<(), String> {
        let target = target();
        let factory = super::super::super::preset("Wobble 1/8T")?;
        let mut recipes = RecipeBanks::default();
        let bank = sounds(target)?;
        assert_eq!(bank.len(), 6);
        for (sound, depths) in bank.iter().zip([
            &[0.34, 0.30, 0.12][..],
            &[0.24, 0.18, 0.22, 0.10],
            &[0.24, 0.14],
            &[0.48, 0.46, 0.24, 0.15],
            &[0.32, 0.10, 0.08],
            &[0.28, 0.20, 0.16],
        ]) {
            let mut draft = Draft::new(target, factory.patch.clone())?;
            draft.select(sound)?;
            assert!(draft.mappings(&factory.mappings).is_empty());
            let preview = String::from_utf8(draft.preview().to_bounded_json()?).unwrap();
            recipes.bind(&preview)?;
            let mut request = draft.request().unwrap();
            let state = super::super::State {
                selected: Some(&sound.name),
                ..Default::default()
            };
            state.prepare_apply(&mut request);
            assert!(request.replace && request.body.get("preset").is_none());
            let raw = rizzdaw_cli::forge_edit::patch(None, &request.body)?;
            recipes.bind(&raw)?;
            let reopened = Draft::new(
                target,
                serde_json::from_str(&raw).map_err(|e| e.to_string())?,
            )?;
            assert_eq!(reopened.name(), "Custom patch");
            assert_eq!(reopened.patch()["set"], sound.patch["set"]);
            assert_eq!(reopened.routes(), draft.routes());
            assert_eq!(reopened.routes().len(), depths.len());
            for (i, &expected) in depths.iter().enumerate() {
                let key = format!("matrix.{}.depth", i + 1);
                assert!(
                    (reopened.plain(&key).unwrap() - expected).abs() < 1e-6,
                    "{} {key}",
                    sound.name
                );
            }
        }
        Ok(())
    }

    #[test]
    fn automated_route_allows_new_depth_but_rejects_new_source() -> Result<(), String> {
        let target = target();
        let bank = sounds(target)?;
        let slot = rizz_core::NativeInstrumentSlot {
            id: target.slot,
            enabled: true,
            patch_json: bank[0].patch.to_string(),
        };
        let mut lanes = Lanes::default();
        lanes.set_depth(
            &slot,
            "forge.matrix.1.depth",
            vec![Point {
                tick: 0,
                value: -0.25,
                shape: Shape::Linear,
            }],
        )?;
        // Keys and bass both use velocity → cutoff; pad uses LFO 1 → cutoff.
        check_lanes(&lanes, &slot, &bank[2])?;
        assert!(
            check_lanes(&lanes, &slot, &bank[1])
                .unwrap_err()
                .contains("Matrix 1 route changed")
        );
        Ok(())
    }
}
