//! A header click only chooses a destination; microphone permission is separate.
use super::{Align2, ArrangeView, Button, Orientation, Rect, StereoMeter, Ui, theme};
use crate::model::{MeterReading, TrackView};

impl ArrangeView {
    pub(super) fn arm_button(&mut self, ui: &mut Ui, track: &TrackView, rect: Rect, armed: bool) {
        let action = if armed { "Disarm" } else { "Arm" };
        let hint = if armed {
            "Disarm track and close Record"
        } else {
            "Arm at the playhead and choose an input · microphone stays off"
        };
        if ui
            .put(
                rect,
                Button::new("R")
                    .min_size(rect.size())
                    .accent(theme::DANGER)
                    .selected(armed)
                    .full_name(format!("{action} track {}", track.name))
                    .tooltip(hint),
            )
            .clicked()
        {
            self.toggle_arm = Some(track.id);
        }
    }
}

pub(super) fn input_meter(
    ui: &mut Ui,
    track: &TrackView,
    mut rect: Rect,
    [peak_l, peak_r]: [f32; 2],
) {
    ui.painter().text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        "IN",
        theme::semibold(10.),
        theme::DANGER,
    );
    rect.min.x += 18.;
    let reading = MeterReading {
        peak_l,
        peak_r,
        ..Default::default()
    };
    ui.put(
        rect,
        StereoMeter::new(
            ("input", track.id.as_uuid()),
            reading,
            format!("{} input level", track.name),
        )
        .orientation(Orientation::Horizontal)
        .size(rect.size()),
    );
}
