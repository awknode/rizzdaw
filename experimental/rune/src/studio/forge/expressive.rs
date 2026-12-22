//! Original FW73–80 sounds (59dadf86) and the FW217–222 Ensemble. Names
//! belong to these examples, not the factory catalog or the user's bank.
use super::{Dock, Draft, Editor, Page, Preset, Studio, Target, Tokens, dock, fx};
use rizz_vm::forge::{Request, browser::custom_preset_from_draft};
use rune::{El, col, row, text};
use std::sync::OnceLock;

#[path = "ensemble.rs"]
mod ensemble;

struct Example {
    key: &'static str,
    description: &'static str,
    patch: &'static str,
    dark: [(&'static str, f64); 3],
    bright: [(&'static str, f64); 3],
}

// Exact self-contained v1 data. Matrix depth overrides in `set` are
// normalized; the three optional variation edits use physical units.
const EXAMPLES: [Example; 3] = [
    Example {
        key: "forge-example-bass",
        description: "Legato bass · overlap notes for glide. Velocity raises oscillator 1 and opens the filter.",
        patch: r#"{
            "preset":"Velvet Anchor Bass","version":1,
            "route":[
                {"depth":0.0,"dest":"filter1.cutoff","slot":1,"source":"velocity"},
                {"depth":0.0,"dest":"osc1.level","slot":2,"source":"velocity"},
                {"depth":0.0,"dest":"filter1.cutoff","slot":3,"source":"lfo1"}
            ],
            "set":{
                "env1.attack":0.00030000000000000003,"env1.decay":0.5124632878220162,
                "env1.release":0.45436616348972114,"env1.sustain":0.72,
                "filter1.cutoff":0.32204724424634423,"filter1.drive":0.1527777777777778,
                "filter1.mode":"low","filter1.resonance":0.16,
                "glide.time":0.0225,"glide.trigger":"legato","glide.type":"time",
                "lfo1.bipolar":true,"lfo1.origin":"note","lfo1.shape":"triangle","lfo1.sync":"1/8",
                "matrix.1.depth":0.65,"matrix.2.depth":0.58,"matrix.3.depth":0.535,
                "mode":"legato","osc1.detune":0.09,"osc1.level":0.58,"osc1.pos":0.24,
                "osc1.random":0.12,"osc1.spread":0.28,"osc1.table":"Low Voltage","osc1.unison":2,
                "osc2.level":0.16,"osc2.pos":0.05,"osc2.table":"Basic","polyphony":8
            }
        }"#,
        dark: [
            ("filter1.cutoff", 140.),
            ("env1.release", 0.07),
            ("matrix.3.depth", 0.03),
        ],
        bright: [
            ("filter1.cutoff", 260.),
            ("env1.release", 0.12),
            ("glide.time", 0.025),
        ],
    },
    Example {
        key: "forge-example-keys",
        description: "Velocity keys · harder strikes raise the Wire Chime layer and open the filter.",
        patch: r#"{
            "preset":"Glass Velocity Keys","version":1,
            "route":[
                {"depth":0.0,"dest":"filter1.cutoff","slot":1,"source":"velocity"},
                {"depth":0.0,"dest":"osc2.level","slot":2,"source":"velocity"},
                {"depth":0.0,"dest":"filter1.cutoff","slot":3,"source":"env2"},
                {"depth":0.0,"dest":"filter1.cutoff","slot":4,"source":"key"}
            ],
            "set":{
                "env1.attack":0.0002,"env1.decay":0.6585652526298846,
                "env1.release":0.5885750415848071,"env1.sustain":0.26,
                "env2.attack":0.0001,"env2.decay":0.60991187808404,
                "env2.release":0.4834147256558686,"env2.sustain":0.0,
                "filter1.cutoff":0.7204560007449916,"filter1.mode":"low","filter1.resonance":0.13,
                "matrix.1.depth":0.72,"matrix.2.depth":0.76,"matrix.3.depth":0.61,"matrix.4.depth":0.58,
                "mode":"poly","osc1.detune":0.06,"osc1.level":0.46,"osc1.pos":0.42,
                "osc1.spread":0.34,"osc1.table":"Gold Keys","osc1.unison":2,
                "osc2.level":0.12,"osc2.pos":0.36,"osc2.table":"Wire Chime","polyphony":12
            }
        }"#,
        dark: [
            ("filter1.cutoff", 2200.),
            ("osc2.level", 0.06),
            ("env1.release", 0.22),
        ],
        bright: [
            ("filter1.cutoff", 3800.),
            ("osc2.level", 0.20),
            ("matrix.2.depth", 0.65),
        ],
    },
    Example {
        key: "forge-example-pad",
        description: "Wide pad · hold a chord to follow the transport-synced filter and wavetable movement.",
        patch: r#"{
            "preset":"Slow Horizon Pad","version":1,
            "route":[
                {"depth":0.0,"dest":"filter1.cutoff","slot":1,"source":"lfo1"},
                {"depth":0.0,"dest":"osc1.pos","slot":2,"source":"lfo2"},
                {"depth":0.0,"dest":"filter1.cutoff","slot":3,"source":"env2"},
                {"depth":0.0,"dest":"filter1.cutoff","slot":4,"source":"velocity"}
            ],
            "set":{
                "env1.attack":0.18,"env1.decay":0.8424143265217789,
                "env1.release":0.8149559473048325,"env1.sustain":0.76,
                "env2.attack":0.26,"env2.decay":0.860019577909845,
                "env2.release":0.8084392004411912,"env2.sustain":1.0,
                "filter1.cutoff":0.5542526105605248,"filter1.mode":"low","filter1.resonance":0.18,
                "lfo1.bipolar":true,"lfo1.global":true,"lfo1.origin":"transport","lfo1.shape":"triangle","lfo1.sync":"1/1",
                "lfo2.bipolar":true,"lfo2.global":true,"lfo2.origin":"transport","lfo2.shape":"sine","lfo2.sync":"1/2",
                "matrix.1.depth":0.64,"matrix.2.depth":0.59,"matrix.3.depth":0.62,"matrix.4.depth":0.56,
                "mode":"poly","osc1.detune":0.17,"osc1.level":0.38,"osc1.pos":0.18,
                "osc1.random":0.32,"osc1.spread":0.76,"osc1.table":"Underpass Choir","osc1.unison":5,
                "osc2.detune":0.13,"osc2.level":0.28,"osc2.pos":0.62,"osc2.spread":0.68,
                "osc2.table":"Slow Braid","osc2.unison":3,"polyphony":8
            }
        }"#,
        dark: [
            ("filter1.cutoff", 650.),
            ("matrix.1.depth", 0.15),
            ("matrix.3.depth", 0.16),
        ],
        bright: [
            ("filter1.cutoff", 1400.),
            ("env1.attack", 1.1),
            ("matrix.1.depth", 0.36),
        ],
    },
];

fn sounds(target: Target) -> Result<&'static [Preset], &'static str> {
    // Only the immutable sounds are cached, never the temporary validation
    // draft or its target. Validate the entire set for identity collisions.
    static BANK: OnceLock<Result<Vec<Preset>, String>> = OnceLock::new();
    BANK.get_or_init(|| {
        let mut bank = Vec::new();
        for sound in &EXAMPLES {
            let patch = serde_json::from_str(sound.patch).map_err(|e| e.to_string())?;
            let probe = Draft::new(target, patch)?;
            bank.push(custom_preset_from_draft(probe.name(), &probe, &[], &bank)?);
        }
        Ok(bank)
    })
    .as_deref()
    .map_err(String::as_str)
}

const VOICINGS: [&str; 3] = ["Original", "Darker Close", "Brighter Open"];

#[derive(Default)]
pub(super) struct State {
    voicing: usize,
    selected: Option<&'static str>,
    ensemble: Option<usize>,
    staged_revision: Option<u64>,
}

impl State {
    pub(super) fn is_selected(&self, draft: &Draft) -> bool {
        self.selected == Some(draft.name())
    }

    pub(super) fn prepare_apply(&self, request: &mut Request) {
        // The action's `preset` field is strictly a factory lookup. Keep the
        // replacement flag and the entire edited set and matrix, never merge
        // into the previous sound or claim this label as a factory selection.
        if request.replace
            && self.selected.is_some()
            && request.body["preset"].as_str() == self.selected
            && let Some(body) = request.body.as_object_mut()
        {
            body.remove("preset");
        }
    }
}

const DIRTY: &str = "Apply or cancel your draft before choosing another sound";

fn busy(s: &Studio, e: &Editor, target: Target) -> Option<&'static str> {
    if !e.writable(s, target)
        || e.page != Page::Perform
        || e.compare.comparing()
        || s.forge.playable
    {
        Some("Draft sounds need an editable Perform page")
    } else if s.forge.picker.is_some() || super::super::control_edit_active(s) {
        Some("Finish the current edit before choosing a sound")
    } else {
        None
    }
}

fn blocked(s: &Studio, e: &Editor, target: Target) -> Option<&'static str> {
    busy(s, e, target).or_else(|| e.dirty().then_some(DIRTY))
}

// Reuse Compare's session key: even reopening the same slot at the same
// revision creates a new editor. Browsing alone does not bump the draft.
fn guard(s: &Studio, e: &Editor) -> impl Fn(&Studio) -> bool + Clone + use<> {
    let session = s.session_id;
    let scope = super::comparison::key(e);
    let target = e.draft.target();
    let ensemble = e.examples.ensemble;
    let voicing = e.examples.voicing;
    let dirty = e.dirty();
    move |s| {
        s.session_id == session
            && s.forge.editor.as_ref().is_some_and(|e| {
                busy(s, e, target).is_none()
                    && super::comparison::key(e) == scope
                    && e.examples.ensemble == ensemble
                    && e.examples.voicing == voicing
                    && e.dirty() == dirty
            })
    }
}

fn stage(draft: &mut Draft, index: usize, voicing: usize) -> Result<&'static str, String> {
    if draft.dirty() {
        return Err(DIRTY.into());
    }
    let sound = &sounds(draft.target())?[index];
    if voicing == 0 {
        draft.select(sound)?;
        return Ok(&sound.name);
    }
    // Validate every variation edit off to the side. Only the final select
    // touches the musician's draft, once, retaining its applied reference.
    let mut prepared = Draft::new(draft.target(), sound.patch.clone())?;
    let edits = match voicing {
        1 => &EXAMPLES[index].dark,
        2 => &EXAMPLES[index].bright,
        _ => return Err("Unknown sound variation".into()),
    };
    for &(key, plain) in edits {
        prepared.set_plain(key, plain)?;
    }
    draft.select(&custom_preset_from_draft(&sound.name, &prepared, &[], &[])?)?;
    Ok(&sound.name)
}

pub(super) fn view(s: &Studio, e: &Editor, t: Tokens, dock: &Dock) -> El {
    let target = e.draft.target();
    if let Some(index) = e.examples.ensemble {
        return ensemble::view(s, e, t, dock, index);
    }
    let bank = match sounds(target) {
        Ok(bank) => bank,
        Err(reason) => {
            return text("Draft sounds unavailable")
                .font(super::CAPTION)
                .color(t.warning)
                .help(reason);
        }
    };
    let reason = blocked(s, e, target);
    let enabled = reason.is_none();
    let voicing = e.examples.voicing;
    let current = guard(s, e);
    let key = "forge-example-voicing";
    let face = fx::button(t, key, VOICINGS[voicing], 126., false, enabled, |_| {})
        .label(format!("Draft sound variation: {} · next variation", VOICINGS[voicing]))
        .help("Choose a variation before loading a draft sound. This control alone changes no patch values.");
    let cycle = if enabled {
        let current = current.clone();
        dock.button(face, key, move |s, _| {
            if current(s)
                && let Some(e) = &mut s.forge.editor
            {
                e.examples.voicing = (voicing + 1) % VOICINGS.len();
            }
        })
    } else {
        face
    };
    let key = "forge-ensemble";
    let unavailable = reason.or_else(|| ensemble::sounds(target).err());
    let face = fx::button(
        t,
        key,
        "Ensemble ›",
        106.,
        false,
        unavailable.is_none(),
        |_| {},
    )
    .label("Browse six Ensemble draft sounds and playing suggestions")
    .help(unavailable.unwrap_or(
        "Explore keys, pad, bass, mallet, lead and percussion. Browsing keeps your current patch.",
    ));
    let ensemble = if unavailable.is_none() {
        let current = current.clone();
        dock.button(face, key, move |s, tx| {
            if !tx.key_repeat()
                && current(s)
                && let Some(e) = &mut s.forge.editor
            {
                e.examples.ensemble = Some(0);
                dock::focus(s, tx, "forge-ensemble-next");
            }
        })
    } else {
        face
    };
    let mut choices = row().gap(6.);
    for (index, sound) in bank.iter().enumerate() {
        let spec = &EXAMPLES[index];
        let face = fx::button(
            t,
            spec.key,
            &sound.name,
            158.,
            e.examples.selected == Some(sound.name.as_str()) && e.examples.is_selected(&e.draft),
            enabled,
            |_| {},
        )
        .label(format!(
            "Load {} · {} into draft",
            sound.name, VOICINGS[voicing]
        ))
        .help(spec.description);
        let button = if enabled {
            let current = current.clone();
            dock.button(face, spec.key, move |s, tx| {
                if !current(s) {
                    s.notice =
                        "Forge edit changed · check your draft before choosing a sound".into();
                    return;
                }
                let mut selected = None;
                super::edit(s, target, |d| {
                    selected = Some(stage(d, index, voicing)?);
                    Ok(())
                });
                if let Some(name) = selected
                    && let Some(e) = &mut s.forge.editor
                {
                    e.examples.selected = Some(name);
                    e.changes = Default::default();
                    s.forge.controls = Default::default();
                    s.notice = format!(
                        "{name} · {} draft · Apply keeps settings only",
                        VOICINGS[voicing]
                    );
                    dock::focus(s, tx, Page::Perform.key());
                }
            })
        } else {
            face
        };
        choices = choices.child(button);
    }
    let hint =
        reason.unwrap_or("Choose a draft sound · Apply keeps settings only, not the example name");
    col()
        .key("forge-examples")
        .items_center()
        .gap(4.)
        .child(
            row()
                .center_y()
                .gap(10.)
                .child(
                    text("Draft sounds · variation")
                        .font(super::LABEL)
                        .color(t.text),
                )
                .child(cycle)
                .child(ensemble),
        )
        .child(choices)
        .child(text(hint).font(super::CAPTION).color(t.secondary))
}

#[cfg(test)]
#[test]
fn expressive_replacements_keep_edited_controls_and_routes_without_factory_lookup()
-> Result<(), String> {
    let target = Target {
        track: rizz_core::TrackId::new(),
        slot: rizz_core::DeviceId::new(),
        revision: 32,
    };
    let factory = super::preset("Wobble 1/8T")?;
    assert!(!factory.mappings.is_empty());
    for (index, sound) in sounds(target)?.iter().enumerate() {
        for voicing in 0..VOICINGS.len() {
            let mut draft = Draft::new(target, factory.patch.clone())?;
            let selected = stage(&mut draft, index, voicing)?;
            let state = State {
                voicing,
                selected: Some(selected),
                ..Default::default()
            };
            assert_eq!(draft.original(), &factory.patch);
            assert_eq!(draft.edit_revision(), 1);
            assert!(draft.mappings(&factory.mappings).is_empty());
            assert_eq!(draft.patch()["route"], sound.patch["route"]);
            if voicing == 0 {
                assert_eq!(draft.patch(), &sound.patch);
            }
            draft.set_plain("osc1.pos", 0.75)?;
            let mut request = draft.request().unwrap();
            assert_eq!(stage(&mut draft, 0, 0), Err(DIRTY.to_owned()));
            assert_eq!(draft.request().as_ref(), Some(&request));
            state.prepare_apply(&mut request);
            assert!(request.replace && request.grit.is_none());
            assert_eq!(request.target, target);
            assert!(request.body.get("preset").is_none());
            assert_eq!(request.body["set"], draft.patch()["set"]);
            let raw = rizzdaw_cli::forge_edit::patch(None, &request.body)?;
            let reopened = Draft::new(
                target,
                serde_json::from_str(&raw).map_err(|e| e.to_string())?,
            )?;
            assert!(!reopened.dirty());
            assert_eq!(reopened.name(), "Custom patch");
            assert_eq!(reopened.routes(), draft.routes());
            assert_eq!(reopened.plain("osc1.pos"), Some(0.75));
            // Switching back through another surface must still expand a real factory selection.
            draft.select(&factory)?;
            let mut next = draft.request().unwrap();
            state.prepare_apply(&mut next);
            assert_eq!(next.body["preset"], factory.name);
        }
    }
    Ok(())
}
