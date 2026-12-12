//! Mixer view: one channel strip per track plus a distinct master strip
//! (R-UI-03; meter display for R-DSP-06).
//!
//! The view is pure: it receives immutable snapshots and returns edit commands.
//! It does not know whether ids belong to a mock or a real document, and it
//! does not touch undo state. Continuous fader/pan drags are wrapped in one
//! gesture edge pair so the consumer can create exactly one undo entry.

use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use rizz_core::edit::{EditCommand, TrackMix};
use rizz_core::ids::TrackId;

use super::{EditEvent, GestureTracker, StereoMeterData, core_db, stereo_meter};
use crate::theme::{
    self, ACCENT_A, RADIUS_PANEL, RAISED, STROKE, TEXT, TEXT_DIM, WARNING, lerp_color,
};
use crate::widgets::meter::Orientation;
use crate::widgets::{Button, DoubleClick, Fader, Knob};

/// One track strip as the mixer sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct MixerStripData {
    /// Stable document track id.
    pub track_id: TrackId,
    /// Display name.
    pub name: String,
    /// Track colour.
    pub color: Color32,
    /// Fader in dB (`-inf` allowed, maximum +6 dB in the core contract).
    pub volume_db: f32,
    /// Pan in `[-1, 1]`.
    pub pan: f32,
    /// Mute state.
    pub mute: bool,
    /// Solo state.
    pub solo: bool,
    /// Latest stereo meter snapshot (linear amplitudes).
    pub meter: StereoMeterData,
    /// Whether the track is selected in the application.
    pub selected: bool,
}

/// The master strip as the mixer sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MasterStripData {
    /// Master fader in dB.
    pub volume_db: f32,
    /// Latest stereo meter snapshot.
    pub meter: StereoMeterData,
}

/// Complete mixer input snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct MixerData {
    /// Track strips in display order.
    pub tracks: Vec<MixerStripData>,
    /// Master strip.
    pub master: MasterStripData,
}

/// User intent emitted by [`MixerView`].
#[derive(Debug, Clone, PartialEq)]
pub enum MixerAction {
    /// Starts one continuous-edit undo gesture.
    BeginGesture(String),
    /// A pure document edit.
    Command(EditCommand),
    /// Ends the current continuous-edit gesture.
    EndGesture,
    /// Select a track strip. T-22 maps this to the application's canonical
    /// selection; the mixer does not own selection state.
    SelectTrack(TrackId),
}

impl From<EditEvent> for MixerAction {
    fn from(e: EditEvent) -> Self {
        match e {
            EditEvent::BeginGesture(label) => Self::BeginGesture(label),
            EditEvent::Command(cmd) => Self::Command(cmd),
            EditEvent::EndGesture => Self::EndGesture,
        }
    }
}

/// Stateful mixer component. The state is only gesture bookkeeping; all data
/// remains outside the view.
#[derive(Debug, Default)]
pub struct MixerView {
    gestures: GestureTracker,
}

impl MixerView {
    /// Creates a mixer view.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Draws the complete mixer, including horizontal scrolling.
    ///
    /// The returned actions are in input order. Consumers should forward
    /// gesture edges to the undo stack and apply every [`EditCommand`] both to
    /// the document and (for fast parameter/mix paths) to the engine adapter.
    pub fn show(&mut self, ui: &mut Ui, data: &MixerData) -> Vec<MixerAction> {
        self.show_inner(ui, data, false)
    }

    /// Match the persisted dock height, including the 220 pt compact layout.
    pub(crate) fn show_fitted(&mut self, ui: &mut Ui, data: &MixerData) -> Vec<MixerAction> {
        self.show_inner(ui, data, true)
    }

    fn show_inner(&mut self, ui: &mut Ui, data: &MixerData, fit: bool) -> Vec<MixerAction> {
        let mut out = Vec::new();
        if data.tracks.is_empty() {
            crate::toasts::empty_state(
                ui,
                ui.available_rect_before_wrap(),
                theme::Icon::SlidersHorizontal,
                "No tracks yet",
                "Import audio to create a channel strip",
            );
            return out;
        }
        // 220 pt dock - 52 pt tab row - 8 pt bottom inset = 160 pt strip.
        let avail_h = (ui.available_height() - 8.0).max(if fit { 160.0 } else { 180.0 });
        // Full pan ends at y=98. Allow 64 pt for the fader, 22 for
        // its value, and 34 for M/S before using the normal layout.
        let compact = fit && avail_h < 98.0 + 64.0 + 22.0 + 34.0;
        let strip_h = if compact {
            avail_h
        } else {
            avail_h.clamp(190.0, 460.0)
        };
        // Keep the master strip pinned at the right edge. Track strips scroll
        // horizontally; the master bus is a persistent mix control rather than
        // just another track at the end of a potentially long scrollable list.
        const MASTER_SLOT_W: f32 = 112.0;
        let scroll_w = (ui.available_width() - MASTER_SLOT_W - 34.0).max(140.0);
        ui.horizontal_top(|ui| {
            ui.add_space(12.0);
            ui.allocate_ui(Vec2::new(scroll_w, avail_h), |ui| {
                egui::ScrollArea::horizontal()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            for strip in &data.tracks {
                                self.strip(ui, strip, strip_h, compact, fit, &mut out);
                            }
                            ui.add_space(6.0);
                        });
                    });
            });
            ui.add_space(10.0);
            self.master_strip(ui, &data.master, strip_h, &mut out);
            ui.add_space(12.0);
        });
        out
    }

    fn strip(
        &mut self,
        ui: &mut Ui,
        data: &MixerStripData,
        height: f32,
        compact: bool,
        fit: bool,
        out: &mut Vec<MixerAction>,
    ) {
        let w = 86.0;
        let (rect, frame_response) = ui.allocate_exact_size(Vec2::new(w, height), Sense::click());
        frame_response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::ListItem, true, format!("Channel {}", data.name))
        });
        ui.ctx()
            .accesskit_node_builder(frame_response.id, |n| n.set_selected(data.selected));
        if frame_response.clicked() {
            out.push(MixerAction::SelectTrack(data.track_id));
        }
        paint_strip_frame(
            ui,
            rect,
            data.name.as_str(),
            data.color,
            false,
            data.selected,
            fit.then_some(&frame_response),
        );
        if frame_response.has_focus() {
            theme::paint_focus_ring(ui.painter(), rect, RADIUS_PANEL);
        }
        let mut y = rect.top() + if compact { 24.0 } else { 28.0 };

        // Pan knob: double-click resets it through the shared Knob widget.
        let mut pan = data.pan;
        let size = if compact {
            Vec2::new(64.0, 28.0)
        } else {
            Vec2::new(56.0, 66.0)
        };
        let kr = Rect::from_min_size(Pos2::new(rect.center().x - size.x * 0.5, y), size);
        let knob = Knob::new(&mut pan, -1.0..=1.0, format!("{} pan", data.name));
        let knob = if fit { knob.caption("Pan") } else { knob };
        let pan_response = ui.put(
            kr,
            knob.default_value(0.0)
                .bipolar(true)
                .diameter(if compact { 28.0 } else { 32.0 })
                .inline(compact)
                .double_click(DoubleClick::Reset)
                .format(format_pan),
        );
        let pan_cmd = (pan.to_bits() != data.pan.to_bits()).then(|| EditCommand::SetTrackMix {
            track: data.track_id,
            mix: TrackMix::Pan(pan.clamp(-1.0, 1.0)),
        });
        let mut edits = Vec::new();
        self.gestures
            .command(&mut edits, &pan_response, "Track Pan", pan_cmd);
        out.extend(edits.into_iter().map(MixerAction::from));
        y = kr.bottom() + 4.0;

        // Fader + meter.
        let bottom_reserved = 34.0;
        let fader_h =
            (rect.bottom() - bottom_reserved - y - 22.0).max(if compact { 48.0 } else { 64.0 });
        let mut volume = data.volume_db;
        let fr = Rect::from_min_size(
            Pos2::new(rect.left() + 2.0, y),
            Vec2::new(52.0, fader_h + 22.0),
        );
        let fader_response = ui.put(
            fr,
            Fader::new(&mut volume, format!("{} volume", data.name)).height(fader_h),
        );
        let volume_cmd = (volume.to_bits() != data.volume_db.to_bits())
            .then(|| core_db(volume))
            .flatten()
            .map(|volume_db| EditCommand::SetTrackMix {
                track: data.track_id,
                mix: TrackMix::Volume(volume_db),
            });
        let mut edits = Vec::new();
        self.gestures
            .command(&mut edits, &fader_response, "Track Volume", volume_cmd);
        out.extend(edits.into_iter().map(MixerAction::from));

        let mr = Rect::from_min_size(
            Pos2::new(rect.right() - 27.0, y + 4.0),
            Vec2::new(14.0, fader_h - 6.0),
        );
        let mut meter_ui = ui.new_child(egui::UiBuilder::new().max_rect(mr));
        stereo_meter(
            &mut meter_ui,
            ("mixer-strip-meter", data.track_id.as_uuid()),
            data.meter,
            format!("{} level", data.name),
            mr.size(),
            Orientation::Vertical,
            !data.mute,
        );

        // M/S buttons.
        let by = rect.bottom() - 18.0;
        let bm =
            Rect::from_center_size(Pos2::new(rect.center().x - 15.0, by), Vec2::new(26.0, 20.0));
        let bs =
            Rect::from_center_size(Pos2::new(rect.center().x + 15.0, by), Vec2::new(26.0, 20.0));
        let mute_response = ui.put(
            bm,
            Button::new("M")
                .min_size(bm.size())
                .selected(data.mute)
                .accent(WARNING)
                .full_name(format!("Mute {}", data.name)),
        );
        if mute_response.clicked() {
            out.push(MixerAction::Command(EditCommand::SetTrackMix {
                track: data.track_id,
                mix: TrackMix::Mute(!data.mute),
            }));
        }
        let solo_response = ui.put(
            bs,
            Button::new("S")
                .min_size(bs.size())
                .selected(data.solo)
                .accent(theme::SUCCESS)
                .full_name(format!("Solo {}", data.name)),
        );
        if solo_response.clicked() {
            out.push(MixerAction::Command(EditCommand::SetTrackMix {
                track: data.track_id,
                mix: TrackMix::Solo(!data.solo),
            }));
        }
    }

    fn master_strip(
        &mut self,
        ui: &mut Ui,
        data: &MasterStripData,
        height: f32,
        out: &mut Vec<MixerAction>,
    ) {
        let w = 100.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
        paint_strip_frame(ui, rect, "Master", ACCENT_A, true, false, None);
        let mut y = rect.top() + 32.0;
        // A small caption makes the master strip visually distinct even at a glance.
        ui.painter().text(
            Pos2::new(rect.center().x, y),
            Align2::CENTER_CENTER,
            "MASTER",
            theme::semibold(9.0),
            TEXT_DIM,
        );
        y += 22.0;

        let bottom_reserved = 10.0;
        let fader_h = rect.bottom() - bottom_reserved - y - 22.0;
        let mut volume = data.volume_db;
        let fr = Rect::from_min_size(
            Pos2::new(rect.left() + 8.0, y),
            Vec2::new(52.0, fader_h + 22.0),
        );
        let response = ui.put(fr, Fader::new(&mut volume, "Master volume").height(fader_h));
        let cmd = (volume.to_bits() != data.volume_db.to_bits())
            .then(|| core_db(volume))
            .flatten()
            .map(|volume_db| EditCommand::SetMasterVolume { volume_db });
        let mut edits = Vec::new();
        self.gestures
            .command(&mut edits, &response, "Master Volume", cmd);
        out.extend(edits.into_iter().map(MixerAction::from));

        let mr = Rect::from_min_size(
            Pos2::new(rect.right() - 31.0, y + 4.0),
            Vec2::new(16.0, fader_h - 6.0),
        );
        let mut meter_ui = ui.new_child(egui::UiBuilder::new().max_rect(mr));
        stereo_meter(
            &mut meter_ui,
            "mixer-master-meter",
            data.meter,
            "Master level",
            mr.size(),
            Orientation::Vertical,
            true,
        );
    }
}

/// Unit-aware pan formatting used by mixer strips.
#[must_use]
pub fn format_pan(v: f32) -> String {
    if v.abs() < 0.005 {
        "C".to_owned()
    } else if v < 0.0 {
        format!("{:.0}L", -v * 100.0)
    } else {
        format!("{:.0}R", v * 100.0)
    }
}

fn paint_strip_frame(
    ui: &Ui,
    rect: Rect,
    name: &str,
    color: Color32,
    master: bool,
    selected: bool,
    live_row: Option<&egui::Response>,
) {
    let p = ui.painter();
    let stroke = if selected {
        lerp_color(ACCENT_A, theme::ACCENT_B, 0.35)
    } else {
        STROKE
    };
    p.rect(
        rect,
        RADIUS_PANEL,
        RAISED,
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    if selected {
        p.rect_stroke(
            rect.expand(1.0),
            RADIUS_PANEL,
            Stroke::new(1.0, stroke.gamma_multiply(0.65)),
            StrokeKind::Outside,
        );
    }
    let bar = Rect::from_min_size(
        rect.min + Vec2::new(10.0, 0.0),
        Vec2::new(rect.width() - 20.0, 2.0),
    );
    if master {
        theme::paint_gradient(p, bar, 1, 1.0);
    } else {
        p.rect_filled(bar, 1, color);
    }
    let center = Pos2::new(rect.center().x, rect.top() + 14.0);
    let font = theme::medium(theme::FONT_SMALL + 1.0);
    let ink = if master {
        TEXT
    } else {
        lerp_color(TEXT, color, 0.08)
    };
    if let Some(row) = live_row {
        let slot = Rect::from_center_size(center, Vec2::new(rect.width() - 16.0, 18.0));
        super::track_title(ui, row, slot, Align2::CENTER_CENTER, name, font, ink);
    } else {
        p.with_clip_rect(rect.shrink(4.0))
            .text(center, Align2::CENTER_CENTER, name, font, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pan_formatting_is_center_left_right() {
        assert_eq!(format_pan(0.0), "C");
        assert_eq!(format_pan(-0.5), "50L");
        assert_eq!(format_pan(0.25), "25R");
    }

    #[test]
    fn mixer_data_is_plain_snapshot_data() {
        let d = MixerData {
            tracks: vec![MixerStripData {
                track_id: TrackId::from_u128(1),
                name: "Kick".to_owned(),
                color: Color32::RED,
                volume_db: -3.0,
                pan: 0.0,
                mute: false,
                solo: false,
                meter: StereoMeterData::default(),
                selected: true,
            }],
            master: MasterStripData {
                volume_db: 0.0,
                meter: StereoMeterData::default(),
            },
        };
        assert_eq!(d.tracks.len(), 1);
        assert!(d.tracks[0].selected);
    }
}
