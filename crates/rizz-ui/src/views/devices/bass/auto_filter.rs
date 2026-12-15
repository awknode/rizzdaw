use super::*;

fn position(hz: f32) -> f32 {
    (hz / 20.).log10() / 3.
}

pub(super) fn draw(ui: &Ui, r: Rect, d: &DeviceCardData, live: Option<&BassReading>) -> String {
    let base = value(d, "cutoff_hz").clamp(20., 20000.);
    ui.painter().hline(
        r.x_range(),
        r.bottom() - position(base) * r.height(),
        Stroke::new(1., theme::TEXT_DIM),
    );
    if let Some(BassReading::AutoFilter(history)) = live {
        let samples = &history[history.len().saturating_sub(192)..];
        if samples.len() >= 2
            && samples
                .iter()
                .all(|(lfo, hz)| (-1.0..=1.).contains(lfo) && (20.0..=20000.).contains(hz))
        {
            trace(
                ui,
                r,
                samples.iter().map(|v| 0.5 + v.0 * 0.5),
                theme::TRACK_COLORS[4],
            );
            trace(
                ui,
                r,
                samples.iter().map(|v| position(v.1)),
                theme::ACCENT_A,
            );
            return "Live LFO and cutoff · grey line is the base frequency".into();
        }
    }
    ui.painter().text(
        r.left_top(),
        egui::Align2::LEFT_TOP,
        format!("Base {base:.0} Hz · trace unavailable"),
        theme::mono(11.),
        theme::TEXT,
    );
    "Cutoff reference · no modulation history".into()
}

#[test]
fn logarithmic_decades() {
    assert_eq!(position(20.), 0.);
    assert!((position(200.) - 1. / 3.).abs() < 1e-6);
    assert_eq!(position(20000.), 1.);
}
