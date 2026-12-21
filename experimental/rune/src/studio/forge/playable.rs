//! The playable Forge instrument surface: the musician-facing performance
//! panel for one bound instrument. It shares exactly one draft session with
//! the deep patch editor — opening either view binds the same document
//! target, and Audition, Cancel and Apply name the same operations in both.
//!
//! The seven continuous controls are the canonical control-id prefix shared
//! with the independent VST3 host bank: same keys, same normalized wire
//! positions, same gesture conversions through `ScalarControl`, so a
//! performance move means the identical patch change in either host.

use super::{
    Studio,
    dock::{self, Dock, Gesture},
    editor, fx,
};
use rizz_vm::forge::control::{
    Gesture as ScalarGesture, ScalarControl, ScalarTransaction, knob_position_delta, parse,
    position, readout,
};
use rizz_vm::forge::{Draft, Preset, Target};
use rizzdaw_rune::design::{CAPTION, LABEL, NUMBER, Tokens};
use rune::{El, Phase, TextEdit, col, row, spacer, text};
use serde_json::Value;

/// The canonical continuous scalar prefix, in `forge_node::control_id` order.
/// These are the seven host-backed parameters of the independent VST3
/// edition; the playable surface exposes exactly the same set.
pub(crate) const SCALARS: [&str; 7] = [
    "filter1.cutoff",
    "filter2.cutoff",
    "osc1.pos",
    "osc2.pos",
    "osc1.level",
    "osc2.level",
    "glide.time",
];

fn descriptor(key: &str) -> &'static rizz_dsp::forge::params::Descriptor {
    rizz_dsp::forge::params::DESCRIPTORS
        .iter()
        .find(|d| d.key == key)
        .unwrap_or(&rizz_dsp::forge::params::DESCRIPTORS[0])
}

/// Open the shared session on this target and present it as the playable
/// surface. Binding, validation and the writability gate all belong to the
/// deep editor's session machinery; this is only a view choice.
pub(super) fn open(s: &mut Studio, target: Target) {
    editor::open(s, target, None);
    if s.forge.editor.is_some() {
        s.forge.playable = true;
    }
}

/// The factory expansion oracle for modified-state feedback: the same
/// canonical construction the controller uses when a preset is applied, so
/// an untouched preset matches its document representation exactly.
fn factory_patch(name: &str) -> Option<Value> {
    let json = rizzdaw_cli::forge_edit::patch(None, &serde_json::json!({"preset": name})).ok()?;
    serde_json::from_str(&json).ok()
}

/// True when the current patch diverges from the factory preset it names.
/// Custom or unknown patches have no factory reference and report false.
pub(crate) fn modified(draft: &Draft) -> bool {
    match factory_patch(draft.name()) {
        Some(factory) => draft.patch() != &factory,
        None => false,
    }
}

fn step_scalar(draft: &mut Draft, key: &'static str, delta: f64, fine: bool) -> Result<(), String> {
    let control = ScalarControl::bind(draft, key).ok_or("Missing Forge control")?;
    let gesture = control.step_gesture(delta, fine);
    control.apply(draft, gesture)?;
    Ok(())
}

fn apply_scalar(
    draft: &mut Draft,
    key: &'static str,
    gesture: ScalarGesture,
) -> Result<(), String> {
    ScalarControl::bind(draft, key)
        .ok_or("Missing Forge control")?
        .apply(draft, gesture)?;
    Ok(())
}

/// Step the factory library in performance order. Stepping is an ordinary
/// draft edit: it can be auditioned before Apply, and Cancel still restores
/// the document state exactly.
fn step_preset(s: &mut Studio, target: Target, delta: isize) {
    let all = rizz_dsp::forge::presets::ALL;
    if all.is_empty() {
        return;
    }
    let Some(e) = &s.forge.editor else { return };
    if e.draft.target() != target {
        return;
    }
    let current = all.iter().position(|p| p.name == e.draft.name());
    let next = match current {
        Some(i) => (i as isize + delta).rem_euclid(all.len() as isize) as usize,
        // From a custom patch the first step lands on the nearest end of the
        // library rather than jumping into the middle.
        None if delta < 0 => all.len() - 1,
        None => 0,
    };
    let Some(factory) = all.get(next) else { return };
    editor::edit(s, target, move |d| {
        d.select(&Preset::from_factory(factory)?)
    });
    if s.notice.is_empty() {
        s.notice = format!("Forge preset {}", factory.name);
        s.pending = 6;
    }
}

#[allow(clippy::too_many_lines)]
fn knob(
    s: &Studio,
    e: &editor::Editor,
    t: Tokens,
    key: &'static str,
    size: f32,
    dock: &Dock,
) -> El {
    let target = e.draft.target();
    let d = descriptor(key);
    let value = e.draft.value(key).unwrap_or_default();
    let x = position(d, &value).unwrap_or_default();
    let label = readout(d, &value);
    let ready = e.writable(s, target);
    let colors = fx::PedalColors {
        enclosure: t.raised,
        edge: t.stroke,
        accent: t.accent,
        ink: t.text,
        metal: t.secondary,
    };
    let modulated = e
        .draft
        .routes()
        .iter()
        .any(|r| r["dest"].as_str() == Some(key));
    let face = fx::knob_face(size, x as f32, colors, ready, None)
        .key(format!("forge-play-{key}"))
        .role("slider")
        .label(key)
        .range_value(x, 0., 1.)
        .a11y_value(label.clone())
        .help(format!(
            "{} Drag, arrows or wheel adjust; Delete or double-click resets; type a value for exact entry.{}",
            d.help,
            if modulated { " Modulated." } else { "" }
        ));
    if !ready {
        return face.disabled(true);
    }
    let apply_one = move |s: &mut Studio, gesture: ScalarGesture| {
        super::edit(s, target, move |draft| apply_scalar(draft, key, gesture));
    };
    let step_one = move |s: &mut Studio, delta: f64, fine: bool| {
        super::edit(s, target, move |draft| step_scalar(draft, key, delta, fine));
    };
    let face = face
        .focus_ring(2., 1., t.text)
        .on_key_preview(move |s: &mut Studio, ev, tx| {
            if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
                return false;
            }
            match ev.key {
                rune::Key::Delete => apply_one(s, ScalarGesture::Reset),
                rune::Key::Up if ev.mods.shift => step_one(s, 1., true),
                rune::Key::Down if ev.mods.shift => step_one(s, -1., true),
                rune::Key::Enter => {
                    if s.forge.controls.entry.is_some() {
                        return false;
                    }
                    s.forge.controls.entry = Some((key, TextEdit::default()));
                    tx.instant();
                }
                rune::Key::Text(ref typed) if typed.chars().count() == 1 => {
                    if s.forge.controls.entry.is_some() {
                        return false;
                    }
                    let mut edit = TextEdit::default();
                    edit.replace_text(typed.as_str());
                    s.forge.controls.entry = Some((key, edit));
                    tx.instant();
                }
                _ => return false,
            }
            true
        })
        .on_step(move |s: &mut Studio, delta, _| step_one(s, delta as f64, false))
        .on_step_limit(move |s: &mut Studio, end, _| {
            apply_one(s, ScalarGesture::SetPosition(if end { 1. } else { 0. }))
        })
        .on_set_value(move |s: &mut Studio, v, _| {
            if v.is_finite() {
                apply_one(s, ScalarGesture::SetPosition(v));
            }
        })
        .on_double_press(move |s: &mut Studio, _tx: &mut rune::Tx| {
            apply_one(s, ScalarGesture::Reset);
        })
        .on_wheel(move |s: &mut Studio, wheel, tx| {
            if wheel.cancelled || wheel.momentum || wheel.mods.cmd || wheel.mods.alt {
                return true;
            }
            let ticks = -wheel
                .ticks
                .unwrap_or_else(|| wheel.unrouted_dy.unwrap_or(wheel.dy) / 40.);
            if !ticks.is_finite() || ticks == 0. {
                return false;
            }
            step_one(s, f64::from(ticks), wheel.mods.shift);
            tx.instant();
            true
        })
        .on_drag(move |s: &mut Studio, drag, tx| {
            match drag.phase {
                Phase::Down => {
                    // One canonical transaction per drag: the baseline stays
                    // the stable origin for every cumulative travel write
                    // until commit or cancellation.
                    s.forge.controls.transaction = s
                        .forge
                        .editor
                        .as_ref()
                        .filter(|e| e.writable(s, target))
                        .and_then(|e| ScalarTransaction::begin(&e.draft, key));
                }
                Phase::Move => {
                    let Some(delta) =
                        knob_position_delta(drag.dx, drag.dy, drag.press_mods().shift)
                    else {
                        return;
                    };
                    if delta == 0. {
                        return;
                    }
                    let Some(mut transaction) = s.forge.controls.transaction.take() else {
                        return;
                    };
                    let pos = transaction.baseline_normalized() + delta;
                    let mut stale = false;
                    super::edit(s, target, |draft| {
                        match transaction.change(draft, ScalarGesture::SetPosition(pos)) {
                            Ok(_) => Ok(()),
                            Err(e) => {
                                stale = true;
                                Err(e)
                            }
                        }
                    });
                    // A stale transaction must not keep overwriting a newer
                    // draft: drop it and let the validation notice surface.
                    if !stale {
                        s.forge.controls.transaction = Some(transaction);
                    }
                }
                Phase::Up => {
                    if let Some(transaction) = s.forge.controls.transaction.take() {
                        let cancelled = drag.cancelled();
                        super::edit(s, target, move |draft| {
                            if cancelled {
                                transaction.cancel(draft).map(|_| ())
                            } else {
                                transaction.commit(draft).map(|_| ())
                            }
                        });
                        tx.instant();
                    }
                }
            }
        })
        .focusable(true);
    dock.bind(
        face,
        format!("forge-play-{key}"),
        move |s, gesture, _tx| match gesture {
            Gesture::Step(delta) => step_one(s, f64::from(delta), false),
            Gesture::Reset => apply_one(s, ScalarGesture::Reset),
            _ => {}
        },
    )
}

fn knob_column(
    s: &Studio,
    e: &editor::Editor,
    t: Tokens,
    key: &'static str,
    size: f32,
    captions: bool,
    dock: &Dock,
) -> El {
    let d = descriptor(key);
    let target = e.draft.target();
    let value = e.draft.value(key).unwrap_or_default();
    let label = readout(d, &value);
    // Exact entry replaces the readout while open, mirroring the deep editor:
    // one shared entry slot, keyed by descriptor, committed through the same
    // canonical parse. Enter commits, Escape cancels, a rejected parse keeps
    // the typed text open for correction.
    let entry = s
        .forge
        .controls
        .entry
        .as_ref()
        .filter(|(k, _)| *k == key)
        .map(|(_, edit)| edit);
    let readout_slot = if let Some(edit) = entry {
        rune::text_input(edit, rune::TextStyle::new(11., 500.))
            .key(format!("forge-entry-{key}"))
            .on_mount(move |_: &mut Studio, tx| {
                tx.focus(format!("forge-entry-{key}"), false);
            })
            .label(format!("Exact value for {key}"))
            .help("Type a value with units, Enter commits, Escape cancels.")
            .single_line()
            .size(84., 20.)
            .padding(4.)
            .color(t.text)
            .fill(t.background)
            .radius(4.)
            .focus_ring(1., 1., t.accent)
            .on_edit(move |s: &mut Studio| {
                let entry = s
                    .forge
                    .controls
                    .entry
                    .as_mut()
                    .expect("entry open while editing");
                &mut entry.1
            })
            .on_key_preview(move |s: &mut Studio, ev, tx| {
                if ev.key == rune::Key::Escape {
                    s.forge.controls.entry = None;
                    tx.instant();
                    true
                } else {
                    false
                }
            })
            .on_focus_change(move |s: &mut Studio, focused, _| {
                // Retire the shared draft on blur: a stale rejected entry
                // must never outlive its field or shadow the deep editor's
                // own exact entry.
                if !focused {
                    s.forge.controls.entry = None;
                }
            })
            .on_submit(move |s: &mut Studio, tx| {
                let Some((_, edit)) = s.forge.controls.entry.take() else {
                    return;
                };
                let typed = edit.text.clone();
                let retry = typed.clone();
                super::edit(s, target, move |draft| {
                    let value = parse(d, &typed)?;
                    draft.set(d.key, value)
                });
                if s.notice.is_empty() {
                    dock::focus(s, tx, format!("forge-play-{}", d.key));
                } else {
                    // Keep the rejected text open for correction AND keep
                    // focus on it: without the explicit refocus the retry
                    // renders unfocused, and the next keystrokes leak to the
                    // surface - Space reaching transport.
                    let mut again = TextEdit::default();
                    again.replace_text(&retry);
                    s.forge.controls.entry = Some((d.key, again));
                    tx.focus(format!("forge-entry-{key}"), false);
                    tx.instant();
                }
            })
    } else {
        text(label)
            .font(NUMBER)
            .color(t.text)
            .max_lines(1)
            .key(format!("forge-play-readout-{key}"))
    };
    let column = col()
        .items_center()
        .gap(2.)
        .child(text(key).font(CAPTION).color(t.secondary).max_lines(1))
        .child(knob(s, e, t, key, size, dock))
        .child(readout_slot);
    if captions {
        column.child(
            text(d.help.split('.').next().unwrap_or(key))
                .font(CAPTION)
                .color(t.secondary)
                .max_lines(1),
        )
    } else {
        column
    }
}

pub(super) fn view(s: &Studio, e: &editor::Editor, t: Tokens, w: f32, h: f32) -> El {
    let target = e.draft.target();
    let ready = e.writable(s, target);
    let current = e.current(s);
    let dock = Dock::new(s, "forge-play-filter1.cutoff", t.accent);

    let name = s
        .song
        .doc()
        .track(target.track)
        .map_or("Removed track", |t| t.name());
    let preset_name = e.draft.name().to_owned();
    let is_modified = modified(&e.draft);

    let status = if e.submitted {
        "Rendering verified print…".into()
    } else if !current {
        "Source changed · cancel and reopen".into()
    } else if e.draft.dirty() {
        "Draft · Apply to print".into()
    } else {
        "Playing".into()
    };
    let status = if e.audition.enabled() && e.audition.status().is_some() {
        format!("{status} · audition silent")
    } else {
        status
    };

    let mut header = row()
        .center_y()
        .gap(8.)
        .h(20.)
        .child({
            let face = text(status)
                .font(CAPTION)
                .color(if current { t.accent } else { t.warning });
            if current {
                face
            } else {
                face.key("forge-play-stale")
                    .label("The arrangement changed since this session opened · cancel and reopen")
            }
        })
        .child(
            text(format!("{name}  /  {preset_name}"))
                .font(LABEL)
                .color(t.text)
                .max_lines(1)
                .key("forge-play-title"),
        );
    if is_modified {
        header = header.child(
            text("Modified")
                .font(CAPTION)
                .color(t.warning)
                .key("forge-play-modified")
                .label("Modified from the factory preset"),
        );
    }

    // Preset stepping is a draft edit through the same validation path as
    // every other control; the browser's dirty-guard does not apply here
    // because Cancel always restores the document state.
    let stepper = row()
        .center_y()
        .gap(4.)
        .child({
            let face = fx::button(t, "forge-play-preset-prev", "<", 26., false, ready, |_| {})
                .press_on_return()
                .help("Previous factory preset (draft edit; Cancel restores)")
                .h(24.);
            if ready {
                dock.button(face, "forge-play-preset-prev", move |s, _tx| {
                    step_preset(s, target, -1)
                })
            } else {
                face
            }
        })
        .child({
            let face = fx::button(t, "forge-play-preset-next", ">", 26., false, ready, |_| {})
                .press_on_return()
                .help("Next factory preset (draft edit; Cancel restores)")
                .h(24.);
            if ready {
                dock.button(face, "forge-play-preset-next", move |s, _tx| {
                    step_preset(s, target, 1)
                })
            } else {
                face
            }
        });

    let audition_button = fx::button(
        t,
        "forge-audition",
        "Audition",
        66.,
        e.audition.enabled(),
        !e.submitted && current,
        |_| {},
    )
    .help(if let Some(problem) = e.audition.status() {
        format!("Audition silent: {problem}")
    } else {
        "Hear the draft looped through its own score after each edit.".to_owned()
    });
    // Ring activation bypasses the disabled face, so a stale session drops
    // the binding itself: there is no input path that can restart preview
    // playback of a draft the arrangement no longer contains.
    let audition_button = if e.submitted || !current {
        audition_button
    } else {
        dock.button(audition_button, "forge-audition", move |s, _tx| {
            if let Some(e) = &mut s.forge.editor {
                let on = !e.audition.enabled();
                e.audition.set_enabled(on);
            }
        })
    };
    let cancel_button = fx::button(
        t,
        "forge-cancel",
        "Cancel",
        62.,
        false,
        !e.submitted,
        |_| {},
    );
    let cancel_button = if e.submitted {
        cancel_button
    } else {
        dock.button(cancel_button, "forge-cancel", move |s, tx| {
            editor::cancel(s, target);
            if s.forge.editor.is_none() {
                s.forge.playable = false;
                tx.focus("forge-play", true);
            }
        })
    };
    let can_apply = ready && e.draft.dirty();
    let apply_button = fx::button(t, "forge-apply", "Apply", 62., true, can_apply, |_| {});
    let apply_button = if can_apply {
        dock.button(apply_button, "forge-apply", move |s, tx| {
            editor::apply(s, target);
            dock::focus(s, tx, editor::retry_key(s));
        })
    } else {
        apply_button
    };
    let deep_button = fx::button(t, "forge-play-deep", "Deep edit", 72., false, true, |_| {})
        .press_on_return()
        .help("Open the full patch editor on this same draft")
        .h(24.);
    let deep_button = dock.button(deep_button, "forge-play-deep", move |s, tx| {
        if s.forge.editor.is_some() {
            s.forge.playable = false;
            dock::focus(s, tx, "forge-tab-Sound");
        }
    });

    let initial = if dock.enabled() {
        dock::ROOT.into()
    } else {
        format!("forge-play-{}", SCALARS[0])
    };
    let browse_button = fx::button(t, "forge-play-browse", "Browse", 62., false, ready, |_| {})
        .press_on_return()
        .help("Search and preview factory presets; arrows preview, Enter or a row press chooses, Escape closes")
        .h(24.);
    let browse_button = if ready {
        dock.button(browse_button, "forge-play-browse", move |s, tx| {
            if s.forge.editor.is_some() && s.forge.picker.is_none() {
                s.forge.picker = Some(super::picker::Picker::open());
                tx.instant();
            }
        })
    } else {
        browse_button
    };
    let bar = row()
        .center_y()
        .gap(6.)
        .key("forge-play-bar")
        .on_mount(move |_: &mut Studio, tx| tx.focus(initial.clone(), true))
        .child(stepper)
        .child(browse_button)
        .child(spacer())
        .child(audition_button)
        .child(cancel_button)
        .child(apply_button)
        .child(deep_button);

    // Seven canonical controls in one row. Content keeps its minimum size
    // and the viewport scrolls — overflowing children would otherwise paint
    // outside the panel and lose hit correctness, exactly like the deep
    // editor's forge-viewport frame. Knobs never shrink below a playable hit
    // area, and short layouts drop the help captions before scrolling.
    let knob_size = if w >= 900. { 64. } else { 52. };
    let pad = if w < 600. { 8. } else { 14. };
    let gap = 10.;
    let captions = h >= 260.;
    let column_h = knob_size + if captions { 74. } else { 58. };
    let keybed_h = super::keybed::required_height(w);
    let content_h = 2. * pad + 20. + 28. + 3. * gap + column_h + keybed_h;
    let height = h.max(content_h);
    let content_w = 2. * pad + SCALARS.len() as f32 * (knob_size + 30.);
    let width = w.max(content_w);
    let mut knobs = row().center_y().gap(8.).key("forge-play-knobs");
    for key in SCALARS {
        knobs = knobs.child(knob_column(s, e, t, key, knob_size, captions, &dock));
    }

    let body = if s.forge.picker.is_some() {
        super::picker::view(s, target, t, width - 2. * pad, column_h + 28.)
    } else {
        row().center_y().child(knobs)
    };
    let panel = col()
        // The docked ring focuses this panel by key; without it keyboard
        // input never enters the surface.
        .key(dock::ROOT)
        .size(width, height)
        .min_w(width)
        .min_h(height)
        .padding(pad)
        .gap(gap)
        .fill(t.panel)
        .radius(t.panel_radius)
        .child(header)
        .child(bar)
        .child(body)
        .child(super::keybed::view(s, e, t, width));
    let panel = dock
        .finish(panel)
        .chain_on_key(|s: &mut Studio, event, tx| super::keybed::physical_down(s, event, tx))
        .chain_on_key_up(|s: &mut Studio, event, _tx| super::keybed::physical_up(s, event))
        // Keyboard focus leaving the surface — the arrangement, a modal, or
        // the window deactivating — is the contract's blur boundary: retire
        // every hold exactly once rather than risk a trapped release.
        .chain_on_focus_within_change(|s: &mut Studio, within, _tx| {
            if !within {
                super::keybed::host_loss(s);
            }
        });
    if width > w || height > h {
        let inner = if width > w {
            row().size(w, height).min_h(height).scroll_x().child(panel)
        } else {
            panel
        };
        col()
            .key("forge-play-viewport")
            .size(w, h)
            .scroll(rune::ScrollSpec::default())
            .child(inner)
    } else {
        panel
    }
}
