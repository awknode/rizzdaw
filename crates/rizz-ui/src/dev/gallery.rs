//! Style gallery (SPEC §6.6): every widget in every state. It is the snapshot
//! source for rubric items 3 (consistency) and 6 (states).
//!
//! Each section has a live, interactive row (so Tab navigation and AccessKit
//! can be tested), plus a frozen "states" row painted with fixed rest, hover,
//! pressed, focused and disabled states.

use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::model::{Banner, MeterReading};
use crate::theme::{self, Icon, RADIUS_PANEL, STROKE, TEXT, TEXT_DIM, UiSettings};
use crate::toasts::{self, Kind};
use crate::widgets::button::{button_fg, paint_button_surface};
use crate::widgets::knob::paint_knob;
use crate::widgets::meter::{MeterBallistics, Orientation, paint_meter};
use crate::widgets::tabs::segmented;
use crate::widgets::toggle::paint_switch;
use crate::widgets::value_field::paint_value_field;
use crate::widgets::{
    Button, ButtonKind, Card, DoubleClick, Fader, InteractState, Knob, StereoMeter, Toggle,
    ValueField, panel_header,
};

/// Values edited by the gallery's live widgets.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct GalleryState {
    pub toggle_a: bool,
    pub toggle_b: bool,
    pub knob: f32,
    pub pan: f32,
    pub fader: f32,
    pub value: f64,
    pub tab: u8,
    pub reduce_motion: bool,
    pub latched: bool,
}

impl Default for GalleryState {
    fn default() -> Self {
        Self {
            toggle_a: true,
            toggle_b: false,
            knob: 0.65,
            pan: -0.25,
            fader: -6.0,
            value: 120.0,
            tab: 0,
            reduce_motion: false,
            latched: true,
        }
    }
}

/// Accessible names of every interactive control in the gallery, in visual
/// (Tab) order. The keyboard-navigation test checks that Tab reaches them all.
pub const INTERACTIVE_NAMES: &[&str] = &[
    "Reduce motion",
    "Primary",
    "Secondary",
    "Ghost",
    "Delete",
    "Play",
    "Loop",
    "Monitoring",
    "Snap to grid",
    "Cutoff",
    "Pan",
    "Volume",
    "Gallery meter",
    "Tempo",
    "Arrange",
    "Mix",
    "Edit",
    "Saved “Neon Nights”",
    "Null audio device selected",
    "2 files are missing",
    "Could not open device",
    "Reconnect",
    "Save a copy",
    "Locate…",
];

/// Accessible names of the disabled controls (not reachable with Tab).
pub const DISABLED_NAMES: &[&str] = &[
    "Disabled button",
    "Locked",
    "Disabled knob",
    "Disabled fader",
    "Disabled field",
];

fn states() -> [(&'static str, InteractState); 5] {
    [
        ("Rest", InteractState::fixed(false, false, false, true)),
        ("Hover", InteractState::fixed(true, false, false, true)),
        ("Active", InteractState::fixed(true, true, false, true)),
        ("Focus", InteractState::fixed(false, false, true, true)),
        ("Disabled", InteractState::fixed(false, false, false, false)),
    ]
}

/// Draws the gallery into `ui` (wrap in a scroll area when space is limited).
pub fn gallery_ui(ui: &mut Ui, s: &mut GalleryState) {
    ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Style gallery")
                .font(theme::semibold(20.0))
                .color(TEXT),
        );
        ui.add_space(16.0);
        if ui
            .add(Toggle::new(&mut s.reduce_motion, "Reduce motion"))
            .changed()
        {
            theme::Theme::set_settings(
                ui.ctx(),
                UiSettings {
                    reduce_motion: s.reduce_motion,
                },
            );
        }
    });

    type Section = fn(&mut Ui, &mut GalleryState);
    let left: [Section; 5] = [
        sec_tokens,
        sec_typography,
        sec_buttons,
        sec_toggles,
        sec_knobs,
    ];
    let right: [Section; 5] = [sec_faders, sec_fields, sec_cards, sec_feedback, sec_icons];
    if ui.available_width() >= 1500.0 {
        // Two columns on wide windows; Tab order is left column, then right.
        ui.columns(2, |cols| {
            cols[0].spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
            cols[1].spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
            for f in left {
                f(&mut cols[0], s);
            }
            for f in right {
                f(&mut cols[1], s);
            }
        });
    } else {
        for f in left.into_iter().chain(right) {
            f(ui, s);
        }
    }
}

fn sec_tokens(ui: &mut Ui, _s: &mut GalleryState) {
    section(ui, "Colour tokens", |ui| {
        ui.horizontal_wrapped(|ui| {
            for (name, c) in [
                ("bg", theme::BG),
                ("panel", theme::PANEL),
                ("raised", theme::RAISED),
                ("stroke", theme::STROKE),
                ("text", theme::TEXT),
                ("text-dim", theme::TEXT_DIM),
                ("accent A", theme::ACCENT_A),
                ("accent B", theme::ACCENT_B),
                ("success", theme::SUCCESS),
                ("warning", theme::WARNING),
                ("danger", theme::DANGER),
            ] {
                swatch(ui, name, c);
            }
        });
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(240.0, 28.0), Sense::hover());
            theme::paint_gradient(ui.painter(), r, theme::RADIUS_CONTROL, 1.0);
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                "rizz gradient",
                theme::semibold(12.0),
                Color32::WHITE,
            );
            for c in theme::TRACK_COLORS {
                let (r, _) = ui.allocate_exact_size(Vec2::new(20.0, 28.0), Sense::hover());
                ui.painter().rect_filled(r, 4, c);
            }
        });
    });
}

fn sec_typography(ui: &mut Ui, _s: &mut GalleryState) {
    section(ui, "Typography", |ui| {
        ui.label(
            egui::RichText::new("Inter SemiBold 15 — Panel heading")
                .font(theme::semibold(15.0))
                .color(TEXT),
        );
        ui.label(
            egui::RichText::new("Inter Medium 13 — Buttons and labels")
                .font(theme::medium(13.0))
                .color(TEXT),
        );
        ui.label(
            egui::RichText::new("Inter Regular 13 — Body text, secondary copy")
                .font(theme::body(13.0))
                .color(TEXT_DIM),
        );
        ui.label(
            egui::RichText::new("JetBrains Mono 20 — 12.3.480  128.0 BPM  −6.0 dB")
                .font(theme::mono(20.0))
                .color(TEXT),
        );
    });
}

fn sec_buttons(ui: &mut Ui, s: &mut GalleryState) {
    section(ui, "Buttons", |ui| {
        ui.horizontal(|ui| {
            ui.add(Button::new("Primary").kind(ButtonKind::Primary));
            ui.add(Button::new("Secondary"));
            ui.add(Button::new("Ghost").kind(ButtonKind::Ghost));
            ui.add(
                Button::new("Delete")
                    .kind(ButtonKind::Danger)
                    .with_icon(Icon::X),
            );
            ui.add(Button::icon(Icon::Play, "Play").kind(ButtonKind::Primary));
            ui.add(Button::icon(Icon::Repeat, "Loop").selected(s.latched));
            ui.add(Button::new("Disabled button").enabled(false));
        });
        states_row(ui, |ui, st| {
            for kind in [
                ButtonKind::Primary,
                ButtonKind::Secondary,
                ButtonKind::Ghost,
            ] {
                let (r, _) = ui.allocate_exact_size(Vec2::new(64.0, 28.0), Sense::hover());
                paint_button_surface(ui, r, kind, st, false, theme::ACCENT_A);
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "Button",
                    theme::medium(12.0),
                    button_fg(kind, st, false),
                );
            }
        });
    });
}

fn sec_toggles(ui: &mut Ui, s: &mut GalleryState) {
    section(ui, "Toggles", |ui| {
        ui.horizontal(|ui| {
            ui.add(Toggle::new(&mut s.toggle_a, "Monitoring"));
            ui.add(Toggle::new(&mut s.toggle_b, "Snap to grid"));
            let mut locked = true;
            ui.add(Toggle::new(&mut locked, "Locked").enabled(false));
        });
        states_row(ui, |ui, st| {
            for on in [0.0, 1.0] {
                let (r, _) = ui.allocate_exact_size(Vec2::new(34.0, 20.0), Sense::hover());
                paint_switch(ui, r, on, st);
            }
        });
    });
}

fn sec_knobs(ui: &mut Ui, s: &mut GalleryState) {
    section(ui, "Knobs", |ui| {
        ui.horizontal(|ui| {
            ui.add(
                Knob::new(&mut s.knob, 0.0..=1.0, "Cutoff")
                    .default_value(0.5)
                    .format(|v| format!("{:.0}%", v * 100.0)),
            );
            ui.add(
                Knob::new(&mut s.pan, -1.0..=1.0, "Pan")
                    .default_value(0.0)
                    .bipolar(true)
                    .double_click(DoubleClick::Reset)
                    .format(|v| format!("{:+.0}", v * 100.0)),
            );
            let mut v = 0.3;
            ui.add(Knob::new(&mut v, 0.0..=1.0, "Disabled knob").enabled(false));
        });
        states_row(ui, |ui, st| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(44.0, 44.0), Sense::hover());
            paint_knob(ui, r.center(), 40.0, 0.62, false, st);
        });
    });
}

fn sec_faders(ui: &mut Ui, s: &mut GalleryState) {
    section(ui, "Faders and meters", |ui| {
        ui.horizontal(|ui| {
            ui.add(Fader::new(&mut s.fader, "Volume").height(140.0));
            let mut v = -12.0;
            ui.add(
                Fader::new(&mut v, "Disabled fader")
                    .height(140.0)
                    .enabled(false),
            );
            ui.add_space(16.0);
            for (label, level) in [("−18 dBFS", 0.125f32), ("−3 dBFS", 0.71), ("Clip", 1.05)] {
                ui.vertical(|ui| {
                    let mut b = MeterBallistics::default();
                    b.update(
                        &MeterReading {
                            peak_l: level,
                            peak_r: level * 0.9,
                            rms_l: level * 0.6,
                            rms_r: level * 0.55,
                        },
                        0.0,
                    );
                    let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, 140.0), Sense::hover());
                    paint_meter(
                        ui,
                        r,
                        &b,
                        Orientation::Vertical,
                        &InteractState::fixed(false, false, false, true),
                    );
                    ui.label(
                        egui::RichText::new(label)
                            .font(theme::body(10.0))
                            .color(TEXT_DIM),
                    );
                });
            }
            ui.vertical(|ui| {
                ui.add(
                    StereoMeter::new(
                        "gallery-meter",
                        MeterReading {
                            peak_l: 0.5,
                            peak_r: 0.45,
                            rms_l: 0.3,
                            rms_r: 0.28,
                        },
                        "Gallery meter",
                    )
                    .size(Vec2::new(160.0, 10.0))
                    .orientation(Orientation::Horizontal),
                );
                ui.label(
                    egui::RichText::new("Horizontal (track header)")
                        .font(theme::body(10.0))
                        .color(TEXT_DIM),
                );
            });
        });
    });
}

fn sec_fields(ui: &mut Ui, s: &mut GalleryState) {
    section(ui, "Value fields and tabs", |ui| {
        ui.horizontal(|ui| {
            ui.add(
                ValueField::new(&mut s.value, 20.0..=999.0)
                    .label("Tempo")
                    .suffix(" BPM")
                    .decimals(1)
                    .speed(0.1)
                    .width(110.0),
            );
            let mut v = 4.0;
            ui.add(
                ValueField::new(&mut v, 1.0..=16.0)
                    .label("Disabled field")
                    .decimals(0)
                    .enabled(false),
            );
            ui.add_space(16.0);
            segmented(
                ui,
                "gallery-tabs",
                &mut s.tab,
                &[(0, "Arrange"), (1, "Mix"), (2, "Edit")],
            );
        });
        states_row(ui, |ui, st| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(80.0, 28.0), Sense::hover());
            paint_value_field(ui, r, "120.0", st);
        });
    });
}

fn sec_cards(ui: &mut Ui, _s: &mut GalleryState) {
    section(ui, "Cards and panel headers", |ui| {
        ui.horizontal_top(|ui| {
            ui.allocate_ui(Vec2::new(260.0, 120.0), |ui| {
                panel_header(ui, Some(Icon::Folder), "Browser");
                ui.label(
                    egui::RichText::new("Panel header with icon")
                        .font(theme::body(12.0))
                        .color(TEXT_DIM),
                );
            });
            ui.allocate_ui(Vec2::new(260.0, 140.0), |ui| {
                Card::new("Device card")
                    .accent(theme::ACCENT_B)
                    .width(260.0)
                    .show(
                        ui,
                        |_| {},
                        |ui| {
                            ui.label(
                                egui::RichText::new("Cards group device controls.")
                                    .font(theme::body(12.0))
                                    .color(TEXT_DIM),
                            );
                        },
                    );
            });
        });
    });
}

fn sec_feedback(ui: &mut Ui, _s: &mut GalleryState) {
    section(
        ui,
        "Feedback (toasts, banners, activity, empty state)",
        |ui| {
            ui.horizontal_wrapped(|ui| {
                for (kind, text) in [
                    (Kind::Success, "Saved “Neon Nights”"),
                    (Kind::Info, "Null audio device selected"),
                    (Kind::Warning, "2 files are missing"),
                    (Kind::Error, "Could not open device"),
                ] {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(340.0, 48.0), Sense::hover());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
                    toasts::paint_toast(&mut child, r, kind, text, 1.0);
                }
            });
            toasts::banner(ui, &Banner::DeviceLost);
            toasts::banner(ui, &Banner::ReadOnlyNewerVersion);
            ui.horizontal(|ui| {
                toasts::activity_indicator(ui, "Saving…");
                toasts::activity_indicator(ui, "Decoding 3 files…");
            });
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(360.0, 120.0), Sense::hover());
                toasts::empty_state(
                    ui,
                    r,
                    Icon::Plug,
                    "No plugins found",
                    "Add CLAP folders in Settings → Plugins",
                );
                toasts::missing_plugin_card(ui, "Vintage Delay");
            });
        },
    );
}

fn sec_icons(ui: &mut Ui, _s: &mut GalleryState) {
    section(ui, "Icons (Lucide)", |ui| {
        ui.horizontal_wrapped(|ui| {
            for icon in Icon::ALL {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                icon.paint(ui, r, 18.0, TEXT);
                resp.on_hover_text(icon.name());
            }
        });
    });
}

fn section(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    let where_bg = ui.painter().add(egui::Shape::Noop);
    let top = ui.cursor().min;
    let inner = ui
        .scope_builder(
            egui::UiBuilder::new().max_rect(Rect::from_min_size(
                top + Vec2::new(16.0, 12.0),
                Vec2::new(w - 32.0, f32::INFINITY),
            )),
            |ui| {
                ui.label(
                    egui::RichText::new(title.to_uppercase())
                        .font(theme::semibold(theme::FONT_SMALL))
                        .color(TEXT_DIM),
                );
                body(ui);
            },
        )
        .response
        .rect;
    let rect = Rect::from_min_max(top, Pos2::new(top.x + w, inner.bottom() + 14.0));
    ui.painter().set(
        where_bg,
        egui::epaint::RectShape::new(
            rect,
            RADIUS_PANEL,
            theme::PANEL,
            Stroke::new(1.0, STROKE),
            StrokeKind::Inside,
        ),
    );
    ui.allocate_rect(Rect::from_min_max(rect.min, rect.max), Sense::hover());
}

fn states_row(ui: &mut Ui, mut paint: impl FnMut(&mut Ui, &InteractState)) {
    ui.horizontal(|ui| {
        for (label, st) in states() {
            ui.vertical(|ui| {
                ui.horizontal(|ui| paint(ui, &st));
                ui.label(
                    egui::RichText::new(label)
                        .font(theme::body(10.0))
                        .color(TEXT_DIM),
                );
            });
            ui.add_space(8.0);
        }
    });
}

fn swatch(ui: &mut Ui, name: &str, c: Color32) {
    ui.vertical(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(72.0, 36.0), Sense::hover());
        ui.painter()
            .rect(r, 6, c, Stroke::new(1.0, STROKE), StrokeKind::Inside);
        ui.label(
            egui::RichText::new(name)
                .font(theme::medium(11.0))
                .color(TEXT),
        );
        ui.label(
            egui::RichText::new(format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b()))
                .font(theme::mono(10.0))
                .color(TEXT_DIM),
        );
    });
}
