use super::*;

pub const NAMES: [&str; 4] = [
    "Crosswind · layered",
    "Understory · splits",
    "Side light · FX",
    "Empty · FX",
];

pub fn chain(name: &str, tone: Tone) -> RackChain {
    RackChain {
        name: name.into(),
        tone,
        mute: false,
        gain_db: -6.,
        pan: 0.,
        keys: [0, 127],
        velocities: [1, 127],
        transpose: 0,
        swing: 0.,
        beats: 4,
        stages: vec![],
    }
}

fn stage(kind: BuiltinKind, routes: &[(&str, u8, f32, f32)]) -> RackStage {
    RackStage {
        kind,
        enabled: true,
        params: routes
            .iter()
            .map(|&(key, i, a, b)| {
                (
                    key.into(),
                    RackControl {
                        value: a,
                        mapping: Some((i, a, b)),
                    },
                )
            })
            .collect(),
    }
}

pub fn example(index: usize) -> MusicRack {
    use BuiltinKind as K;
    let mut a = chain(
        "Foundation",
        Tone::named("Velvet Felt").unwrap_or(Tone::SILK),
    );
    let mut b = chain("Air", Tone::named("Bloom Sky").unwrap_or(Tone::PRISM));
    a.stages = vec![
        stage(
            K::Filter,
            &[("freq_hz", 0, 280., 16000.), ("q", 1, 0.7, 3.)],
        ),
        stage(
            K::Saturation,
            &[("drive_db", 2, 0., 14.), ("mix", 2, 12., 70.)],
        ),
        stage(K::GainPan, &[("gain_db", 3, 0., -10.)]),
    ];
    b.stages = vec![
        stage(K::Filter, &[("freq_hz", 0, 640., 18000.)]),
        stage(K::Chorus, &[("mix", 4, 0., 60.)]),
        stage(K::Delay, &[("mix", 5, 0., 42.), ("feedback", 6, 10., 64.)]),
        stage(K::Reverb, &[("mix", 7, 0., 70.)]),
        stage(K::GainPan, &[("gain_db", 3, -18., 0.)]),
    ];
    b.swing = 0.45;
    let chains = match index {
        1 => {
            a.name = "Left hand".into();
            a.keys[1] = 59;
            a.tone = Tone::HOLLOW;
            b.name = "Soft keys".into();
            b.keys[0] = 60;
            b.velocities[1] = 89;
            b.tone = Tone::named("Velvet").unwrap_or(Tone::SILK);
            let mut c = b.clone();
            c.name = "Hard strike".into();
            c.velocities = [90, 127];
            c.swing = -0.3;
            c.tone = Tone::named("Glass Tine").unwrap_or(Tone::PRISM);
            vec![a, b, c]
        }
        2 => {
            a.name = "Close".into();
            b.name = "Reflections".into();
            b.beats = 2;
            vec![a, b]
        }
        3 => {
            let mut c = chain("Direct", Tone::SILK);
            c.gain_db = 0.;
            vec![c]
        }
        _ => {
            b.transpose = 12;
            vec![a, b]
        }
    };
    MusicRack {
        version: 1,
        name: NAMES[index].into(),
        bypass: false,
        instrument: index < 2,
        labels: [
            "Open", "Peak", "Heat", "Distance", "Swirl", "Echo", "Repeats", "Space",
        ]
        .map(String::from),
        macros: [0.75, 0.12, 0.2, 0.5, 0.5, 0.36, 0.4, 0.45],
        chains,
    }
}
