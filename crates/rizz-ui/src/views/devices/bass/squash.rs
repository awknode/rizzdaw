use super::*;

fn bands(live: Option<&BassReading>) -> Option<[f32; 3]> {
    match live {
        Some(BassReading::SquashDb(db)) if db.iter().all(|v| v.is_finite()) => Some(*db),
        _ => None,
    }
}

pub(super) fn draw(ui: &Ui, r: Rect, live: Option<&BassReading>) -> String {
    let db = bands(live);
    for (i, name) in ["Low", "Mid", "High"].iter().enumerate() {
        let x = r.left() + r.width() * (i as f32 + 0.5) / 3.;
        let y = r.bottom() - 8.;
        let half = r.width() / 7.;
        ui.painter()
            .hline(x - half..=x + half, y, Stroke::new(3., theme::STROKE));
        let label = if let Some(values) = db {
            let end = x + half * (values[i] / 24.).clamp(-1., 1.);
            ui.painter()
                .line_segment([pos2(x, y), pos2(end, y)], Stroke::new(4., theme::ACCENT_A));
            format!("{name} {:+.1} dB", values[i])
        } else {
            format!("{name} —")
        };
        ui.painter().text(
            pos2(x, r.top()),
            egui::Align2::CENTER_TOP,
            label,
            theme::mono(11.),
            theme::TEXT,
        );
    }
    "Applied gain by band · left cuts, right lifts · ±24 dB scale".into()
}

#[test]
fn absent_invalid_and_wrong_kind_are_not_zero_gain() {
    for live in [
        None,
        Some(BassReading::PumpTick(12.)),
        Some(BassReading::SquashDb([0., f32::NAN, 1.])),
    ] {
        assert_eq!(bands(live.as_ref()), None);
    }
    assert_eq!(
        bands(Some(&BassReading::SquashDb([-6., 0., 3.]))),
        Some([-6., 0., 3.])
    );
}
