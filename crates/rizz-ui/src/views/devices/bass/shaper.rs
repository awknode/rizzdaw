use super::*;

fn sample(d: &DeviceCardData, x: f64) -> f32 {
    let curve = value(d, "curve") as usize;
    let bias = f64::from(value(d, "bias"));
    let gain = 10f64.powf(f64::from(value(d, "drive_db")) / 20.);
    let shape = |v| rizz_dsp::shaper::transfer(curve, v, bias);
    (shape(gain * x) - shape(0.)) as f32
}

pub(super) fn draw(ui: &Ui, r: Rect, d: &DeviceCardData) -> String {
    ui.painter()
        .hline(r.x_range(), r.center().y, Stroke::new(1., theme::STROKE));
    trace(
        ui,
        r,
        (0..=256).map(|i| 0.5 + 0.25 * sample(d, f64::from(i) / 128. - 1.)),
        theme::ACCENT_A,
    );
    "Driven transfer · before DC filtering, output and mix".into()
}

#[test]
fn hard_clip_and_biased_silence() {
    let mut d = DeviceCardData::builtin(
        rizz_core::DeviceId::new(),
        K::Shaper,
        &[("curve".into(), 1.), ("drive_db".into(), 12.)],
    );
    assert_eq!(sample(&d, -0.5), -1.);
    d.param_mut("curve").unwrap().value = 3.;
    d.param_mut("bias").unwrap().value = 0.6;
    assert_eq!(sample(&d, 0.), 0.);
}
