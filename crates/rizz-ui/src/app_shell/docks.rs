//! Docked panels: the browser (left), and the mixer and device chain (bottom).
//!
//! These are mock-data placeholders that show the design system in context.
//! The real behaviour belongs to T-20, T-21 and T-22.

use egui::{Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};

use super::Intents;
use super::layout::{BrowserTab, DockTab, LayoutState};
use crate::model::{ModelAction, UiModel};
use crate::theme::{
    self, ACCENT_A, BG, Icon, PANEL, RADIUS_CONTROL, RADIUS_PANEL, RAISED, STROKE, TEXT, TEXT_DIM,
    lerp_color,
};
use crate::toasts;
use crate::widgets::fader::format_db;
use crate::widgets::meter::Orientation;
use crate::widgets::tabs::segmented;
use crate::widgets::{Button, Card, DoubleClick, Fader, Knob, StereoMeter, Toggle};

/// Local state of the mock docks.
#[derive(Debug, Clone)]
pub struct DockState {
    /// Browser search query.
    pub search: String,
    /// Mock device-chain values.
    pub devices: MockDevices,
}

impl Default for DockState {
    fn default() -> Self {
        Self {
            search: String::new(),
            devices: MockDevices::default(),
        }
    }
}

/// Values of the three mock device cards.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct MockDevices {
    pub gain_on: bool,
    pub gain_db: f32,
    pub pan: f32,
    pub filter_on: bool,
    pub freq: f32,
    pub q: f32,
    pub filter_gain: f32,
    pub comp_on: bool,
    pub threshold: f32,
    pub ratio: f32,
    pub attack: f32,
    pub release: f32,
}

impl Default for MockDevices {
    fn default() -> Self {
        Self {
            gain_on: true,
            gain_db: 0.0,
            pan: 0.0,
            filter_on: true,
            freq: 1200.0,
            q: 0.9,
            filter_gain: 4.0,
            comp_on: true,
            threshold: -18.0,
            ratio: 4.0,
            attack: 10.0,
            release: 120.0,
        }
    }
}

const FILES: &[&str] = &[
    "Kick Punchy 01.wav",
    "Snare Crack 02.wav",
    "Hat Closed Tight.wav",
    "Bass Sub Long C.wav",
    "Pad Glass Am.flac",
    "Pluck Neon 120bpm.wav",
    "Vox Chop Hey.wav",
    "Riser Long 8 bars.wav",
    "Atmos Rain Loop.ogg",
];

/// Draws the browser panel.
pub fn browser(ui: &mut Ui, layout: &mut LayoutState, state: &mut DockState, model: &dyn UiModel) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0, PANEL);
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        segmented(
            ui,
            "browser-tabs",
            &mut layout.browser_tab,
            &[
                (BrowserTab::Files, "Files"),
                (BrowserTab::Devices, "Devices"),
                (BrowserTab::Plugins, "Plugins"),
            ],
        );
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        search_field(ui, &mut state.search, "Search", ui.available_width() - 12.0);
    });
    ui.add_space(8.0);
    let q = state.search.to_lowercase();
    let devices = model.insertable_devices();
    let (items, icon): (Vec<String>, Icon) = match layout.browser_tab {
        BrowserTab::Files => (
            FILES.iter().map(|s| (*s).to_owned()).collect(),
            Icon::FileAudio,
        ),
        BrowserTab::Devices => (devices, Icon::SlidersHorizontal),
        BrowserTab::Plugins => (Vec::new(), Icon::Plug),
    };
    let items: Vec<String> = items
        .into_iter()
        .filter(|s| q.is_empty() || s.to_lowercase().contains(&q))
        .collect();
    if items.is_empty() {
        let r = Rect::from_min_max(
            ui.cursor().min,
            Pos2::new(rect.right(), rect.bottom() - 40.0),
        );
        let (title, hint) = if layout.browser_tab == BrowserTab::Plugins && q.is_empty() {
            ("No plugins found", "Add CLAP folders in Settings → Plugins")
        } else {
            ("No results", "Try a different search")
        };
        toasts::empty_state(ui, r, icon, title, hint);
        return;
    }
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for name in items {
                browser_row(ui, icon, &name);
            }
        });
}

fn browser_row(ui: &mut Ui, icon: Icon, name: &str) {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click_and_drag());
    let n = name.to_owned();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, &n));
    let r = rect.shrink2(Vec2::new(8.0, 1.0));
    let hover = theme::animate_bool(ui.ctx(), resp.id.with("h"), resp.hovered());
    if hover > 0.0 {
        ui.painter().rect_filled(
            r,
            RADIUS_CONTROL,
            Color32::from_white_alpha((hover * 10.0) as u8),
        );
    }
    if resp.has_focus() {
        theme::paint_focus_ring(ui.painter(), r, RADIUS_CONTROL);
    }
    icon.paint(
        ui,
        Rect::from_center_size(Pos2::new(r.left() + 16.0, r.center().y), Vec2::splat(14.0)),
        14.0,
        lerp_color(TEXT_DIM, ACCENT_A, hover),
    );
    ui.painter().with_clip_rect(r).text(
        Pos2::new(r.left() + 34.0, r.center().y),
        Align2::LEFT_CENTER,
        name,
        theme::body(theme::FONT_BODY),
        TEXT,
    );
}

/// A search text field with a leading icon.
pub fn search_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width.max(60.0), 30.0), Sense::hover());
    ui.painter().rect(
        rect,
        RADIUS_CONTROL,
        BG,
        Stroke::new(1.0, STROKE),
        StrokeKind::Inside,
    );
    Icon::Search.paint(
        ui,
        Rect::from_center_size(
            Pos2::new(rect.left() + 15.0, rect.center().y),
            Vec2::splat(14.0),
        ),
        14.0,
        TEXT_DIM,
    );
    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + 28.0, rect.top() + 2.0),
        Pos2::new(rect.right() - 6.0, rect.bottom() - 2.0),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    let r = child.add(
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .frame(egui::Frame::NONE)
            .desired_width(inner.width())
            .min_size(inner.size())
            .align(egui::Align2::LEFT_CENTER),
    );
    if r.has_focus() {
        theme::paint_focus_ring(ui.painter(), rect, RADIUS_CONTROL);
    }
    r
}

/// Draws the bottom dock (tab header plus mixer or devices).
pub fn bottom_dock(
    ui: &mut Ui,
    layout: &mut LayoutState,
    state: &mut DockState,
    model: &dyn UiModel,
    intents: &mut Intents,
) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0, PANEL);
    ui.painter().hline(
        rect.x_range(),
        theme::snap(ui.painter(), rect.top() + 0.5),
        Stroke::new(1.0, STROKE),
    );
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        segmented(
            ui,
            "dock-tabs",
            &mut layout.dock_tab,
            &[(DockTab::Mixer, "Mixer"), (DockTab::Devices, "Devices")],
        );
        ui.add_space(8.0);
        if let Some(t) = model.doc().tracks.first()
            && layout.dock_tab == DockTab::Devices
        {
            ui.label(
                egui::RichText::new(format!("Track: {}", t.name))
                    .font(theme::body(theme::FONT_SMALL))
                    .color(TEXT_DIM),
            );
        }
    });
    ui.add_space(8.0);
    match layout.dock_tab {
        DockTab::Mixer => mixer(ui, model, intents),
        DockTab::Devices => device_chain(ui, &mut state.devices, model),
    }
}

fn mixer(ui: &mut Ui, model: &dyn UiModel, intents: &mut Intents) {
    let doc = model.doc();
    if doc.tracks.is_empty() {
        let r = ui.available_rect_before_wrap();
        toasts::empty_state(
            ui,
            r,
            Icon::SlidersHorizontal,
            "No tracks yet",
            "Import audio to create a channel strip",
        );
        return;
    }
    let avail_h = ui.available_height() - 8.0;
    egui::ScrollArea::horizontal()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.add_space(12.0);
                ui.spacing_mut().item_spacing.x = 6.0;
                for (i, t) in doc.tracks.iter().enumerate() {
                    let mut vol = t.volume_db;
                    let mut pan = t.pan;
                    let r = strip(
                        ui,
                        i,
                        &t.name,
                        t.color,
                        &mut vol,
                        Some(&mut pan),
                        Some((t.mute, t.solo)),
                        model.track_meter(i),
                        avail_h,
                    );
                    if vol.to_bits() != t.volume_db.to_bits() {
                        intents.action(ModelAction::SetTrackVolume(i, vol));
                    }
                    if pan.to_bits() != t.pan.to_bits() {
                        intents.action(ModelAction::SetTrackPan(i, pan));
                    }
                    if r.mute_clicked {
                        intents.action(ModelAction::SetMute(i, !t.mute));
                    }
                    if r.solo_clicked {
                        intents.action(ModelAction::SetSolo(i, !t.solo));
                    }
                }
                ui.add_space(12.0);
                let mut mv = doc.master_volume_db;
                strip(
                    ui,
                    usize::MAX,
                    "Master",
                    ACCENT_A,
                    &mut mv,
                    None,
                    None,
                    model.master_meter(),
                    avail_h,
                );
                if mv.to_bits() != doc.master_volume_db.to_bits() {
                    intents.action(ModelAction::SetMasterVolume(mv));
                }
                ui.add_space(12.0);
            });
        });
}

#[derive(Default)]
struct StripResult {
    mute_clicked: bool,
    solo_clicked: bool,
}

#[allow(clippy::too_many_arguments)]
fn strip(
    ui: &mut Ui,
    index: usize,
    name: &str,
    color: Color32,
    vol: &mut f32,
    pan: Option<&mut f32>,
    ms: Option<(bool, bool)>,
    meter: crate::model::MeterReading,
    height: f32,
) -> StripResult {
    let master = index == usize::MAX;
    let w = if master { 96.0 } else { 84.0 };
    let h = height.clamp(180.0, 420.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter();
    p.rect(
        rect,
        RADIUS_PANEL,
        RAISED,
        Stroke::new(1.0, STROKE),
        StrokeKind::Inside,
    );
    if master {
        theme::paint_gradient(
            p,
            Rect::from_min_size(rect.min + Vec2::new(10.0, 0.0), Vec2::new(w - 20.0, 2.0)),
            1,
            1.0,
        );
    } else {
        p.rect_filled(
            Rect::from_min_size(rect.min + Vec2::new(10.0, 0.0), Vec2::new(w - 20.0, 2.0)),
            1,
            color,
        );
    }
    p.with_clip_rect(rect.shrink(4.0)).text(
        Pos2::new(rect.center().x, rect.top() + 14.0),
        Align2::CENTER_CENTER,
        name,
        theme::medium(theme::FONT_SMALL + 1.0),
        TEXT,
    );
    let mut out = StripResult::default();
    let mut y = rect.top() + 26.0;
    if let Some(pan) = pan {
        let kr = Rect::from_min_size(Pos2::new(rect.center().x - 28.0, y), Vec2::new(56.0, 66.0));
        ui.put(
            kr,
            Knob::new(pan, -1.0..=1.0, "Pan")
                .default_value(0.0)
                .bipolar(true)
                .diameter(32.0)
                .double_click(DoubleClick::Reset)
                .format(|v| {
                    if v.abs() < 0.005 {
                        "C".to_owned()
                    } else if v < 0.0 {
                        format!("{:.0}L", -v * 100.0)
                    } else {
                        format!("{:.0}R", v * 100.0)
                    }
                }),
        );
        y += 70.0;
    } else {
        y += 70.0;
    }
    let bottom_reserved = if ms.is_some() { 34.0 } else { 8.0 };
    let fader_h = (rect.bottom() - bottom_reserved - y - 22.0).max(60.0);
    let fr = Rect::from_min_size(
        Pos2::new(rect.left() + 2.0, y),
        Vec2::new(52.0, fader_h + 22.0),
    );
    ui.put(
        fr,
        Fader::new(vol, format!("{name} volume")).height(fader_h),
    );
    let mr = Rect::from_min_size(
        Pos2::new(rect.right() - 26.0, y + 4.0),
        Vec2::new(14.0, fader_h - 6.0),
    );
    ui.put(
        mr,
        StereoMeter::new(("strip-meter", index), meter, format!("{name} level"))
            .size(mr.size())
            .orientation(Orientation::Vertical),
    );
    if let Some((mute, solo)) = ms {
        let by = rect.bottom() - 18.0;
        let bm =
            Rect::from_center_size(Pos2::new(rect.center().x - 15.0, by), Vec2::new(26.0, 20.0));
        let bs =
            Rect::from_center_size(Pos2::new(rect.center().x + 15.0, by), Vec2::new(26.0, 20.0));
        out.mute_clicked = ui
            .put(
                bm,
                Button::new("M")
                    .min_size(bm.size())
                    .selected(mute)
                    .accent(theme::WARNING)
                    .tooltip(format!("Mute {name}")),
            )
            .clicked();
        out.solo_clicked = ui
            .put(
                bs,
                Button::new("S")
                    .min_size(bs.size())
                    .selected(solo)
                    .accent(theme::SUCCESS)
                    .tooltip(format!("Solo {name}")),
            )
            .clicked();
    }
    let _ = format_db;
    out
}

fn device_chain(ui: &mut Ui, d: &mut MockDevices, model: &dyn UiModel) {
    let (gain_on, filter_on, comp_on) = (d.gain_on, d.filter_on, d.comp_on);
    if model.doc().tracks.is_empty() {
        let r = ui.available_rect_before_wrap();
        toasts::empty_state(
            ui,
            r,
            Icon::Plug,
            "No track selected",
            "Select a track to see its devices",
        );
        return;
    }
    egui::ScrollArea::horizontal()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.add_space(12.0);
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.allocate_ui(Vec2::new(200.0, ui.available_height()), |ui| {
                    Card::new("Gain / Pan").width(200.0).show(
                        ui,
                        |ui| {
                            device_menu(ui, "gain");
                            ui.add(Toggle::new(&mut d.gain_on, "Gain / Pan enabled").hide_label());
                        },
                        |ui| {
                            ui.horizontal(|ui| {
                                ui.add_enabled_ui(gain_on, |ui| {
                                    ui.add(
                                        Knob::new(&mut d.gain_db, -24.0..=24.0, "Gain")
                                            .default_value(0.0)
                                            .bipolar(true)
                                            .format(format_db_short),
                                    );
                                    ui.add(
                                        Knob::new(&mut d.pan, -1.0..=1.0, "Pan")
                                            .default_value(0.0)
                                            .bipolar(true)
                                            .format(|v| format!("{:+.0}", v * 100.0)),
                                    );
                                });
                            });
                        },
                    );
                });
                ui.allocate_ui(Vec2::new(340.0, ui.available_height()), |ui| {
                    Card::new("Filter").width(340.0).show(
                        ui,
                        |ui| {
                            device_menu(ui, "filter");
                            ui.add(Toggle::new(&mut d.filter_on, "Filter enabled").hide_label());
                        },
                        |ui| {
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::new(316.0, 72.0), Sense::hover());
                            paint_filter_curve(ui, r, d.freq, d.q, d.filter_gain, filter_on);
                            ui.horizontal(|ui| {
                                ui.add(
                                    Knob::new(&mut d.freq, 20.0..=20_000.0, "Freq")
                                        .default_value(1000.0)
                                        .format(|v| {
                                            if v >= 1000.0 {
                                                format!("{:.2} kHz", v / 1000.0)
                                            } else {
                                                format!("{v:.0} Hz")
                                            }
                                        })
                                        .enabled(filter_on),
                                );
                                ui.add(
                                    Knob::new(&mut d.q, 0.1..=10.0, "Q")
                                        .default_value(0.707)
                                        .enabled(filter_on),
                                );
                                ui.add(
                                    Knob::new(&mut d.filter_gain, -18.0..=18.0, "Gain")
                                        .default_value(0.0)
                                        .bipolar(true)
                                        .format(format_db_short)
                                        .enabled(filter_on),
                                );
                            });
                        },
                    );
                });
                ui.allocate_ui(Vec2::new(380.0, ui.available_height()), |ui| {
                    Card::new("Compressor").width(380.0).show(
                        ui,
                        |ui| {
                            device_menu(ui, "comp");
                            ui.add(Toggle::new(&mut d.comp_on, "Compressor enabled").hide_label());
                        },
                        |ui| {
                            ui.horizontal(|ui| {
                                let (r, _) =
                                    ui.allocate_exact_size(Vec2::new(84.0, 84.0), Sense::hover());
                                paint_transfer_curve(ui, r, d.threshold, d.ratio);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            Knob::new(&mut d.threshold, -60.0..=0.0, "Threshold")
                                                .default_value(-18.0)
                                                .format(format_db_short)
                                                .enabled(comp_on),
                                        );
                                        ui.add(
                                            Knob::new(&mut d.ratio, 1.0..=20.0, "Ratio")
                                                .default_value(4.0)
                                                .format(|v| format!("{v:.1}:1"))
                                                .enabled(comp_on),
                                        );
                                    });
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            Knob::new(&mut d.attack, 0.1..=100.0, "Attack")
                                                .default_value(10.0)
                                                .format(|v| format!("{v:.1} ms"))
                                                .enabled(comp_on),
                                        );
                                        ui.add(
                                            Knob::new(&mut d.release, 5.0..=1000.0, "Release")
                                                .default_value(120.0)
                                                .format(|v| format!("{v:.0} ms"))
                                                .enabled(comp_on),
                                        );
                                    });
                                });
                            });
                        },
                    );
                });
                let add = ui.add(
                    Button::icon(Icon::Plus, "Add device")
                        .kind(crate::widgets::ButtonKind::Secondary)
                        .min_size(Vec2::new(40.0, 40.0)),
                );
                let _ = add;
            });
        });
}

fn device_menu(ui: &mut Ui, id: &str) {
    ui.push_id(id, |ui| {
        let r = ui.add(Button::icon(Icon::Ellipsis, "Device menu").min_size(Vec2::splat(24.0)));
        egui::Popup::menu(&r).show(|ui| {
            for item in ["Presets…", "Move left", "Move right", "Remove"] {
                if ui.button(item).clicked() {
                    ui.close();
                }
            }
        });
    });
}

fn format_db_short(v: f32) -> String {
    format!("{v:+.1} dB").replace('-', "−")
}

/// Mock peaking-filter magnitude curve (T-21 computes it from coefficients).
fn paint_filter_curve(ui: &Ui, r: Rect, freq: f32, q: f32, gain: f32, on: bool) {
    let p = ui.painter();
    p.rect(
        r,
        RADIUS_CONTROL,
        BG,
        Stroke::new(1.0, STROKE),
        StrokeKind::Inside,
    );
    for f in [100.0f32, 1000.0, 10_000.0] {
        let x = r.left() + r.width() * ((f / 20.0).log10() / 3.0);
        p.vline(
            theme::snap(p, x),
            r.y_range(),
            Stroke::new(1.0, Color32::from_white_alpha(8)),
        );
    }
    p.hline(
        r.x_range(),
        theme::snap(p, r.center().y),
        Stroke::new(1.0, Color32::from_white_alpha(10)),
    );
    let n = 96;
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let f = 20.0 * 10f32.powf(t * 3.0);
            let x = (f / freq).log2();
            let bw = 1.0 / q.max(0.1);
            let db = gain * (-(x * x) / (2.0 * bw * bw * 0.25)).exp();
            Pos2::new(
                r.left() + r.width() * t,
                r.center().y - db / 18.0 * (r.height() * 0.45),
            )
        })
        .collect();
    let mut fill = pts.clone();
    fill.push(Pos2::new(r.right(), r.center().y));
    fill.push(Pos2::new(r.left(), r.center().y));
    let _ = Shape::Noop;
    theme::paint_gradient_polyline(p, &pts, 2.0, if on { 1.0 } else { 0.3 });
    let hx = r.left() + r.width() * ((freq / 20.0).log10() / 3.0);
    let hy = r.center().y - gain / 18.0 * (r.height() * 0.45);
    p.circle(Pos2::new(hx, hy), 5.0, TEXT, Stroke::new(2.0, ACCENT_A));
}

/// Static compressor transfer curve with the operating point.
fn paint_transfer_curve(ui: &Ui, r: Rect, threshold: f32, ratio: f32) {
    let p = ui.painter();
    p.rect(
        r,
        RADIUS_CONTROL,
        BG,
        Stroke::new(1.0, STROKE),
        StrokeKind::Inside,
    );
    let map = |db_in: f32, db_out: f32| {
        Pos2::new(
            r.left() + r.width() * (db_in + 60.0) / 60.0,
            r.bottom() - r.height() * (db_out + 60.0) / 60.0,
        )
    };
    p.line_segment(
        [map(-60.0, -60.0), map(0.0, 0.0)],
        Stroke::new(1.0, Color32::from_white_alpha(14)),
    );
    let pts: Vec<Pos2> = (0..=60)
        .map(|i| {
            let x = -60.0 + i as f32;
            let y = if x <= threshold {
                x
            } else {
                threshold + (x - threshold) / ratio.max(1.0)
            };
            map(x, y)
        })
        .collect();
    theme::paint_gradient_polyline(p, &pts, 2.0, 1.0);
    let x = -12.0f32;
    let y = if x <= threshold {
        x
    } else {
        threshold + (x - threshold) / ratio.max(1.0)
    };
    p.circle_filled(map(x, y), 3.5, TEXT);
}
