//! U15–21: mount the shared panel in the preview test binary. Use the same
//! embedded presets and order as native_part::sync_panel, including Nylon first.
use super::{PARAMS, click_scrolled, key, runtime, type_text};
use crate::manifold::{
    Action, Editor, Host, InstanceId, Intent, Preset, State, descriptor::parse_core_state, panel,
    reduce, state::PrintAvailability,
};
use rizz_manifold_instrument::FACTORY_PRESETS;
use rizzdaw_rune::design::Direction;
use rune::{Env, Key, Runtime};

const ID: InstanceId = InstanceId(17);
const GLASS: usize = 3;
const DRAFT: [f32; 7] = [3.3, 0.61, 0.5, 0.33, 0.21, 0.66, 1.1];

struct Connected {
    state: State,
    batches: Vec<Vec<Intent>>,
}

impl Host for Connected {
    fn manifold(&self) -> &State {
        &self.state
    }
    fn manifold_mut(&mut self) -> &mut State {
        &mut self.state
    }
    fn emit_batch(&mut self, intents: Vec<Intent>) {
        self.batches.push(intents);
    }
    fn development_fixture(&self) -> bool {
        false
    }
}

fn values(index: usize) -> [f32; 7] {
    parse_core_state(FACTORY_PRESETS[index].state_json).unwrap()
}

fn mounted(index: usize, size: (f32, f32), scale: f32) -> Runtime<Connected> {
    let mut state = State::fixture();
    let presets = FACTORY_PRESETS
        .iter()
        .enumerate()
        .map(|(i, preset)| Preset {
            name: preset.name.into(),
            key: format!(
                "strings/{}",
                preset.name.to_ascii_lowercase().replace(' ', "-")
            ),
            values: values(i),
            favorite: false,
        })
        .collect();
    reduce(&mut state, Action::RefreshCatalog { presets }).unwrap();
    let instance = &mut state.instances[0];
    instance.id = ID;
    instance.name = "Strings".into();
    instance.applied = values(index);
    instance.original_bytes = None;
    reduce(&mut state, Action::OpenEditor(ID)).unwrap();
    let mut rt = Runtime::new(
        Connected {
            state,
            batches: vec![],
        },
        |s, cx| {
            let compact = cx.window_size().0 < 920.;
            rune::col().child(panel::view(s, cx, Direction::Instrument.tokens(), compact).grow(1.))
        },
        size,
        Env::new(true, scale),
    );
    rt.frame(0.);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<Connected>) {
    rt.settle_all();
    rt.frame(0.016);
}

fn editor(rt: &Runtime<Connected>) -> &Editor {
    rt.state.state.editor.as_ref().unwrap()
}

fn send(rt: &mut Runtime<Connected>, action: Action) {
    rt.update(|s, _| crate::manifold::dispatch(s, action));
    settle(rt);
}

fn enter(rt: &mut Runtime<Connected>, slot: usize, value: &str) {
    rt.update(|_, tx| tx.focus(format!("manifold-param-{}", PARAMS[slot].key), true));
    settle(rt);
    key(rt, Key::Enter);
    settle(rt);
    assert_eq!(editor(rt).cursor, slot);
    assert!(editor(rt).entry.is_some());
    type_text(rt, value);
    key(rt, Key::Enter);
    settle(rt);
}

fn dirty_all(rt: &mut Runtime<Connected>) {
    for (param, value) in DRAFT.into_iter().enumerate() {
        send(rt, Action::SetExact { param, value });
    }
    assert_eq!(editor(rt).draft, DRAFT);
}

#[test]
fn u15_five_factory_patches_bind_all_seven_sliders_and_names() {
    let expected = [
        [2.5, 0.72, 0.22, 0.12, 0., 0.35, 0.85],
        [1.1, 0.94, 0.12, 0.28, 0., 0.55, 0.76],
        [7.5, 0.38, 0.48, 0.06, 0., 0.22, 0.92],
        [12., 0.82, 0.34, 0.42, 0.68, 0.78, 0.64],
        [9., 0.52, 0.42, 0.18, 0.52, 0.48, 0.72],
    ];
    for (index, patch) in expected.into_iter().enumerate() {
        let mut rt = mounted(index, (1366., 720.), 1.);
        assert_eq!(editor(&rt).draft, patch);
        let elements = rt.elements();
        let tree = rt.accessibility_tree();
        for (param, value) in PARAMS.iter().zip(patch) {
            assert!(param.in_range(value));
            let id = format!("manifold-param-{}", param.key);
            let slider = tree
                .nodes
                .iter()
                .find(|(_, n)| n.author_id() == Some(id.as_str()))
                .unwrap();
            assert_eq!(slider.1.numeric_value(), Some(f64::from(value)), "{id}");
        }
        for preset in FACTORY_PRESETS {
            assert!(
                elements
                    .iter()
                    .any(|e| e.text.as_deref() == Some(preset.name))
            );
        }
        for e in elements {
            for text in [e.text, e.label].into_iter().flatten() {
                assert!(!text.to_lowercase().contains("fixture"), "{text}");
            }
        }
    }
}

#[test]
fn u15_compact_bodies_reveal_every_row_and_apply_exactly_once() {
    for scale in [1., 1.25, 1.5] {
        for index in [GLASS, 4] {
            let mut rt = mounted(index, (1024., 640. - 252. * scale), scale);
            for param in &PARAMS {
                click_scrolled(&mut rt, &format!("manifold-param-{}", param.key));
            }
            enter(&mut rt, 0, "8.25");
            click_scrolled(&mut rt, "manifold-btn-Apply");
            assert_eq!(
                rt.state.batches,
                vec![vec![Intent::SetParam {
                    instance: ID,
                    key: "decay",
                    value: 8.25
                }]]
            );
            assert_eq!(rt.state.state.instances[0].applied[0], 8.25);
            enter(&mut rt, 6, "1.5");
            assert_eq!(editor(&rt).draft[6], 1.5);
            assert_eq!(rt.state.batches.len(), 1);
        }
    }
}

#[test]
fn u16_walk_wrap_choose_then_keep_or_discard_the_exact_draft() {
    let mut rt = mounted(0, (1024., 388.), 1.);
    rt.click("manifold-preset-search");
    key(&mut rt, Key::Up);
    assert_eq!(rt.state.state.list_cursor, 4);
    for expected in 0..5 {
        key(&mut rt, Key::Down);
        assert_eq!(rt.state.state.list_cursor, expected);
    }
    key(&mut rt, Key::Enter);
    assert_eq!(editor(&rt).draft, values(4));
    assert!(editor(&rt).pending_switch.is_none());
    key(&mut rt, Key::Up);
    key(&mut rt, Key::Enter);
    settle(&mut rt);
    assert_eq!(editor(&rt).pending_switch, Some(GLASS));
    assert_eq!(editor(&rt).draft, values(4));
    click_scrolled(&mut rt, "manifold-btn-Keep editing");
    assert_eq!(editor(&rt).draft, values(4));
    assert_eq!(rt.presented_focus_key(), Some("manifold-preset-search"));
    click_scrolled(&mut rt, "manifold-preset-3");
    click_scrolled(&mut rt, "manifold-btn-Discard edits");
    assert_eq!(editor(&rt).draft, values(GLASS));
    assert!(rt.state.batches.is_empty());
}

#[test]
fn u16_filtered_navigation_and_three_real_search_clear_paths() {
    let mut rt = mounted(0, (1024., 388.), 1.);
    rt.click("manifold-preset-search");
    for path in 0..3 {
        type_text(&mut rt, "bow");
        assert_eq!(rt.state.state.visible_presets().len(), 2);
        key(&mut rt, Key::Up);
        assert_eq!(rt.state.state.list_cursor, 1);
        match path {
            0 => {
                key(&mut rt, Key::Command('a'));
                key(&mut rt, Key::Delete);
            }
            1 => {
                for _ in 0..3 {
                    key(&mut rt, Key::Backspace);
                }
            }
            _ => click_scrolled(&mut rt, "manifold-btn-Clear"),
        }
        assert_eq!(rt.state.state.preset_search.text, "");
        assert_eq!(rt.state.state.visible_presets().len(), 5);
        assert_eq!(rt.state.state.list_cursor, 0);
        assert_eq!(rt.presented_focus_key(), Some("manifold-preset-search"));
    }
    type_text(&mut rt, "bow");
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    assert_eq!(editor(&rt).draft, values(GLASS));
}

#[test]
fn u17_invalid_numeric_submission_never_changes_any_of_seven_values() {
    let mut rt = mounted(0, (1024., 388.), 1.);
    dirty_all(&mut rt);
    for (slot, bad) in [(0, "abc"), (1, "99"), (0, "87")] {
        enter(&mut rt, slot, bad);
        assert!(editor(&rt).entry.as_ref().unwrap().error.is_some());
        assert_eq!(editor(&rt).draft, DRAFT);
        key(&mut rt, Key::Escape);
        assert!(editor(&rt).entry.is_none());
    }
    assert_eq!(rt.state.state.instances[0].applied, values(0));
    assert!(rt.state.batches.is_empty());
}

#[test]
fn u17_every_decline_and_external_replacement_preserve_all_seven() {
    let mut rt = mounted(0, (1024., 388.), 1.);
    dirty_all(&mut rt);
    for row in 0..5 {
        click_scrolled(&mut rt, &format!("manifold-preset-{row}"));
        assert_eq!(editor(&rt).pending_switch, Some(row));
        click_scrolled(&mut rt, "manifold-btn-Keep editing");
        assert_eq!(editor(&rt).draft, DRAFT);
    }
    click_scrolled(&mut rt, "manifold-preset-1");
    send(
        &mut rt,
        Action::HostReplaced {
            instance: ID,
            revision: 7,
            applied: values(4),
        },
    );
    assert!(editor(&rt).pending_switch.is_none());
    assert!(rt.find("manifold-stale").is_some());
    send(&mut rt, Action::ConfirmSwitch);
    send(&mut rt, Action::Apply);
    assert_eq!(editor(&rt).draft, DRAFT);
    assert_eq!(rt.state.state.instances[0].applied, values(4));
    assert!(rt.state.batches.is_empty());
}

fn articulation(rt: &Runtime<Connected>) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("manifold-articulation"))
        .unwrap()
        .text
        .unwrap()
}

#[test]
fn u18_pressure_capability_follows_draft_without_inventing_input() {
    for (i, expected) in ["Pluck only", "Pluck only", "Pluck only", "Hybrid", "Hybrid"]
        .iter()
        .enumerate()
    {
        let rt = mounted(i, (1024., 516.), 1.);
        assert!(articulation(&rt).starts_with(*expected));
        assert!(rt.find("manifold-mod-bowPressure").is_none());
        for text in rt.elements().into_iter().filter_map(|e| e.text) {
            let text = text.to_lowercase();
            assert!(!text.contains("aftertouch") && !text.contains("mod wheel"));
        }
    }
    let mut rt = mounted(GLASS, (1024., 516.), 1.);
    enter(&mut rt, 4, "0");
    assert!(articulation(&rt).starts_with("Pluck only"));
    enter(&mut rt, 4, "0.01");
    assert!(articulation(&rt).starts_with("Hybrid"));
    assert!(rt.state.batches.is_empty());
}

fn rect(rt: &Runtime<Connected>, id: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(id))
        .unwrap()
        .rect
}

#[test]
fn u19_body_geometry_and_wheel_hit_test_the_actual_level_slider() {
    for (w, h) in [(1024., 388.), (1366., 516.)] {
        let mut rt = mounted(GLASS, (w, h), 1.);
        for param in &PARAMS {
            let [x, y, width, height] = rect(&rt, &format!("manifold-param-{}", param.key));
            assert!(x >= 0. && x + width <= w && width >= 100. && height >= 20.);
            if w == 1366. {
                assert!(y >= 0. && y + height <= h);
            }
        }
        let id = "manifold-param-level";
        let before = rect(&rt, id);
        rt.pointer_move(w * 0.5, 200.);
        for _ in 0..24 {
            rt.wheel(w * 0.5, 200., -3.);
            settle(&mut rt);
            let [_, y, _, height] = rect(&rt, id);
            if y >= 0. && y + height <= h {
                break;
            }
        }
        let [x, y, width, height] = rect(&rt, id);
        assert!(y >= 0. && y + height <= h);
        if w == 1024. {
            assert!(y < before[1]);
        }
        // Use measured coordinates, not a click helper that could scroll.
        let (x, y) = (x + width * 0.5, y + height * 0.5);
        rt.pointer_down(x, y);
        rt.pointer_move(x + 24., y);
        rt.frame(0.016);
        rt.pointer_up(x + 24., y);
        settle(&mut rt);
        let mut expected = values(GLASS);
        expected[6] += 0.2;
        assert_eq!(editor(&rt).draft, expected);
        assert!(rt.state.batches.is_empty());
    }
}

#[test]
fn u20_unconnected_preview_print_is_disabled_and_explained() {
    let mut rt = runtime();
    rt.frame(0.);
    let button = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("manifold-btn-Print"))
        .unwrap();
    assert!(button.disabled);
    assert_eq!(
        button.help.as_deref(),
        Some("Print unavailable: No print route connected to this panel")
    );
    let request = Action::RequestPrint {
        instance: InstanceId(1),
        revision: 0,
    };
    assert!(reduce(&mut rt.state.manifold, request).unwrap().is_empty());
}

#[test]
fn u20_print_requires_live_instance_revision_and_clean_draft() {
    let mut rt = mounted(GLASS, (1024., 388.), 1.);
    let supply = |availability| Action::SupplyPrintAvailability {
        instance: ID,
        revision: 0,
        availability,
    };
    let request = Action::RequestPrint {
        instance: ID,
        revision: 0,
    };
    send(
        &mut rt,
        supply(PrintAvailability::Unavailable {
            reason: "Add notes first".into(),
        }),
    );
    let print = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("manifold-btn-Print"))
        .unwrap();
    assert!(print.disabled);
    assert_eq!(
        print.help.as_deref(),
        Some("Print unavailable: Add notes first")
    );
    send(&mut rt, request.clone());
    send(&mut rt, supply(PrintAvailability::Available));
    send(
        &mut rt,
        Action::RequestPrint {
            instance: InstanceId(18),
            revision: 0,
        },
    );
    send(
        &mut rt,
        Action::SetExact {
            param: 0,
            value: 3.,
        },
    );
    send(&mut rt, request.clone());
    assert!(rt.state.batches.is_empty());
    send(&mut rt, Action::Cancel);
    click_scrolled(&mut rt, "manifold-btn-Print");
    assert_eq!(
        rt.state.batches,
        vec![vec![Intent::PrintRequested {
            instance: ID,
            revision: 0
        }]]
    );
    send(
        &mut rt,
        Action::HostReplaced {
            instance: ID,
            revision: 7,
            applied: values(1),
        },
    );
    send(&mut rt, Action::ReloadStale);
    send(&mut rt, supply(PrintAvailability::Available));
    send(&mut rt, request);
    send(
        &mut rt,
        Action::RequestPrint {
            instance: ID,
            revision: 7,
        },
    );
    assert_eq!(rt.state.batches.len(), 1);
}

#[test]
fn u21_entry_owns_modifiers_then_blur_and_deactivation_cancel_partial_text() {
    for deactivate in [false, true] {
        let mut rt = mounted(0, (1024., 516.), 1.);
        rt.window_focus(true);
        dirty_all(&mut rt);
        rt.update(|_, tx| tx.focus("manifold-param-decay", true));
        settle(&mut rt);
        key(&mut rt, Key::Enter);
        settle(&mut rt);
        assert_eq!(rt.presented_focus_key(), Some("manifold-entry-decay"));
        key(&mut rt, Key::Command('z'));
        assert!(editor(&rt).entry_edit.text.is_empty());
        type_text(&mut rt, "9.5");
        assert_eq!(editor(&rt).entry_edit.text, "9.5");
        if deactivate {
            rt.window_focus(false);
        } else {
            rt.click("manifold-preset-search");
        }
        settle(&mut rt);
        assert!(editor(&rt).entry.is_none());
        assert_eq!(editor(&rt).draft, DRAFT);
        assert!(editor(&rt).undo.is_empty());
        assert_eq!(rt.state.state.instances[0].applied, values(0));
        assert!(rt.state.batches.is_empty());
    }
}

#[test]
fn ue_long_name_is_actually_shown_in_the_compact_switch_guard() {
    let mut rt = mounted(0, (480., 800.), 1.);
    dirty_all(&mut rt);
    let name = "Sehr langer übersetzter Instrumentenname mit Zusatztext";
    rt.update(|s, _| {
        s.state
            .instances
            .push(crate::manifold::Instance::fixture(InstanceId(18), name))
    });
    send(&mut rt, Action::OpenEditor(InstanceId(18)));
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_ref().is_some_and(|t| t.contains(name)))
    );
    for id in [
        "manifold-instance-switch-guard",
        "manifold-btn-Keep draft",
        "manifold-btn-Discard draft",
    ] {
        let [x, _, w, _] = rect(&rt, id);
        assert!(x >= 0. && x + w <= 481., "{id}");
    }
}

#[test]
fn uf_preview_discloses_generated_presets_and_waveform() {
    let mut rt = runtime();
    rt.frame(0.);
    assert!(rt.find("manifold-preview").is_some());
    assert!(rt.find("manifold-fixture-badge").is_some());
    for id in ["manifold-presets", "manifold-waveform"] {
        assert!(rt.elements().iter().any(|e| {
            e.key.as_deref() == Some(id)
                && e.label
                    .as_ref()
                    .is_some_and(|l| l.contains("development fixture"))
        }));
    }
}
