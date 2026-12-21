use super::*;

fn gain(phase: f32, depth: f32, custom: Option<&[(f32, f32); 16]>) -> f32 {
    let raw = if let Some(points) = custom {
        let s = phase * 16.;
        let i = s as usize % 16;
        let t = points[i].1;
        let u = if t >= 0. {
            s.fract().powf(1. + 2. * t)
        } else {
            1. - (1. - s.fract()).powf(1. - 2. * t)
        };
        points[i].0 * (1. - u) + points[(i + 1) % 16].0 * u
    } else {
        1. - (1. - phase / 0.75).max(0.).powi(2)
    };
    1. - depth * (1. - raw)
}

pub(super) fn draw(ui: &Ui, r: Rect, d: &DeviceCardData, live: Option<&BassReading>) -> String {
    let curve = value(d, "curve") as usize;
    let period = match curve {
        1 => 480.,
        2 => 1920.,
        _ => 960.,
    };
    let offset = value(d, "offset") / 100.;
    let depth = value(d, "depth") / 100.;
    let custom = (curve == 3).then(|| {
        std::array::from_fn(|i| {
            let get = |index: usize| d.params.get(index).map_or(0., |p| p.value / 100.);
            (get(4 + i), get(20 + i))
        })
    });
    trace(
        ui,
        r,
        (0..256).map(|i| {
            gain(
                (i as f32 / 256. - offset).rem_euclid(1.),
                depth,
                custom.as_ref(),
            )
        }),
        theme::ACCENT_A,
    );
    if let Some(BassReading::PumpTick(tick)) = live
        && tick.is_finite()
    {
        let x = r.left() + r.width() * (tick / period).rem_euclid(1.) as f32;
        ui.painter()
            .vline(x, r.y_range(), Stroke::new(2., theme::TEXT));
    }
    format!("{period} ticks · target gain before smoothing")
}

#[test]
fn quarter_cycle_recovery_and_custom_wrap() {
    assert_eq!(gain(0., 0.75, None), 0.25);
    assert_eq!(gain(0.375, 1., None), 0.75);
    assert_eq!(gain(0.75, 1., None), 1.);
    let mut points = [(0., 0.); 16];
    points[0].0 = 1.;
    assert_eq!(gain(31. / 32., 1., Some(&points)), 0.5);
}
