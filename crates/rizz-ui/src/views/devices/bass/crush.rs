use super::*;

fn quantized(x: f32, bits: f32) -> f32 {
    let level = |n: f32| {
        let half = (n - 1.).exp2();
        (x * half).round().clamp(-half, half - 1.) / half
    };
    level(bits.floor()) * (1. - bits.fract()) + level(bits.ceil()) * bits.fract()
}

pub(super) fn draw(ui: &Ui, r: Rect, d: &DeviceCardData, live: Option<&BassReading>) -> String {
    let bits = value(d, "bits").clamp(1., 24.);
    trace(
        ui,
        r,
        (0..=256).map(|i| 0.5 + 0.5 * quantized(i as f32 / 128. - 1., bits)),
        theme::ACCENT_A,
    );
    if let Some(BassReading::CrushWet(wet)) = live
        && (0.0..=1.).contains(wet)
    {
        ui.painter().text(
            r.left_top(),
            egui::Align2::LEFT_TOP,
            format!("Wet {:.0}%", 100. * wet),
            theme::mono(11.),
            theme::TEXT,
        );
    }
    format!(
        "Quantizer transfer · {bits:.1} bits · {:.0} Hz target hold rate",
        value(d, "rate_hz")
    )
}

#[test]
fn signed_staircase_has_one_less_positive_code() {
    assert_eq!(quantized(1., 2.), 0.5);
    assert_eq!(quantized(-1., 2.), -1.);
    assert_eq!(quantized(1., 2.5), 0.625);
}
