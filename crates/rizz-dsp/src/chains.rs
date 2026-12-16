//! Named settings, not instances. Only specified values override device defaults.
use rizz_core::BuiltinKind as K;

/// A static parameter recipe in native descriptor units.
pub type Setting = (K, &'static [(&'static str, f32)]);
/// One factory signal path, in signal order.
pub type Chain = (&'static str, &'static str, &'static [Setting]);

/// Category, unique name, processors.
pub const FACTORY: &[Chain] = &[
    (
        "Voice",
        "Close up",
        &[
            (K::Gate, &[("threshold_db", -52.), ("range_db", 15.)]),
            (K::DeEsser, &[("freq_hz", 7200.)]),
            (K::Compressor, &[("ratio", 2.4), ("threshold_db", -19.)]),
        ],
    ),
    (
        "Voice",
        "Silk air",
        &[
            (K::Equalizer, &[("band8_mode", 2.), ("band8_gain_db", 2.5)]),
            (K::DeEsser, &[("range_db", 4.)]),
        ],
    ),
    (
        "Voice",
        "Shadow double",
        &[
            (K::Chorus, &[("rate_hz", 0.28), ("mix", 17.)]),
            (K::Delay, &[("division", 2.), ("mix", 13.)]),
        ],
    ),
    (
        "Voice",
        "Talkback",
        &[
            (
                K::Equalizer,
                &[
                    ("band1_mode", 4.),
                    ("band1_freq_hz", 360.),
                    ("band8_mode", 5.),
                    ("band8_freq_hz", 3400.),
                ],
            ),
            (K::Distortion, &[("mix", 32.)]),
        ],
    ),
    (
        "Voice",
        "Silver room",
        &[
            (K::DeEsser, &[]),
            (
                K::Reverb,
                &[("mode", 2.), ("predelay_ms", 44.), ("mix", 19.)],
            ),
        ],
    ),
    (
        "Drums",
        "Tight shells",
        &[
            (K::Gate, &[("hold_ms", 85.), ("range_db", 24.)]),
            (K::Compressor, &[("attack_ms", 25.), ("ratio", 4.)]),
        ],
    ),
    (
        "Drums",
        "Amber tape",
        &[
            (
                K::Saturation,
                &[("drive_db", 8.), ("tone", -12.), ("mix", 56.)],
            ),
            (K::Limiter, &[("release_ms", 65.)]),
        ],
    ),
    (
        "Drums",
        "Tiny booth",
        &[
            (K::Reverb, &[("mode", 3.), ("decay_ms", 320.), ("mix", 14.)]),
            (K::Gate, &[("hold_ms", 130.), ("range_db", 30.)]),
        ],
    ),
    (
        "Drums",
        "Split punch",
        &[
            (
                K::Multiband,
                &[
                    ("low_attack_ms", 35.),
                    ("mid_ratio", 3.),
                    ("high_ratio", 1.4),
                ],
            ),
            (K::Imager, &[("mono_bass_hz", 120.)]),
        ],
    ),
    (
        "Drums",
        "Parallel grit",
        &[
            (
                K::Distortion,
                &[("mode", 2.), ("drive_db", 25.), ("mix", 12.)],
            ),
            (K::Compressor, &[("attack_ms", 16.)]),
        ],
    ),
    (
        "Bass",
        "Solid floor",
        &[
            (K::Imager, &[("mono_bass_hz", 165.)]),
            (K::Compressor, &[("ratio", 3.), ("attack_ms", 20.)]),
        ],
    ),
    (
        "Bass",
        "Tube weight",
        &[
            (K::Saturation, &[("mode", 1.), ("mix", 61.)]),
            (
                K::Equalizer,
                &[("band2_freq_hz", 88.), ("band2_gain_db", 2.)],
            ),
        ],
    ),
    (
        "Bass",
        "Folding sub",
        &[
            (K::Distortion, &[("mode", 3.), ("mix", 16.)]),
            (K::Imager, &[("width", 0.)]),
        ],
    ),
    (
        "Bass",
        "Neon fret",
        &[
            (K::Chorus, &[("rate_hz", 0.39), ("mix", 22.)]),
            (K::Imager, &[("mono_bass_hz", 190.)]),
        ],
    ),
    (
        "Bass",
        "Low tide",
        &[
            (
                K::Multiband,
                &[
                    ("low_hz", 95.),
                    ("low_ratio", 4.),
                    ("low_threshold_db", -23.),
                ],
            ),
            (K::Saturation, &[("mode", 2.), ("mix", 34.)]),
        ],
    ),
    (
        "Strings",
        "Ribbon guitar",
        &[
            (K::Saturation, &[("mode", 1.), ("drive_db", 11.)]),
            (K::Reverb, &[("decay_ms", 870.), ("mix", 14.)]),
        ],
    ),
    (
        "Strings",
        "Slow orbit",
        &[
            (K::Phaser, &[("rate_hz", 0.12), ("mix", 30.)]),
            (K::Delay, &[("ping_pong", 1.), ("mix", 16.)]),
        ],
    ),
    (
        "Strings",
        "Hot wire",
        &[
            (K::Gate, &[("threshold_db", -55.)]),
            (K::Distortion, &[("drive_db", 27.), ("tone", -31.)]),
            (K::Reverb, &[("mix", 9.)]),
        ],
    ),
    (
        "Strings",
        "Steel arc",
        &[
            (K::Flanger, &[("feedback", -45.), ("mix", 28.)]),
            (K::Saturation, &[("mix", 32.)]),
        ],
    ),
    (
        "Strings",
        "High balcony",
        &[
            (K::Equalizer, &[("band3_gain_db", -2.)]),
            (
                K::Reverb,
                &[("mode", 1.), ("decay_ms", 3650.), ("mix", 24.)],
            ),
        ],
    ),
    (
        "Keys",
        "Night bus",
        &[
            (K::Chorus, &[("depth", 37.)]),
            (K::Saturation, &[("tone", -26.), ("drive_db", 5.)]),
        ],
    ),
    (
        "Keys",
        "Mirror glass",
        &[
            (K::Delay, &[("ping_pong", 1.), ("feedback", 48.)]),
            (K::Reverb, &[("mode", 2.), ("mix", 17.)]),
        ],
    ),
    (
        "Keys",
        "Distant bells",
        &[
            (K::Delay, &[("division", 6.), ("filter_hz", 2900.)]),
            (
                K::Reverb,
                &[("mode", 1.), ("decay_ms", 4800.), ("mix", 40.)],
            ),
        ],
    ),
    (
        "Keys",
        "Spin cycle",
        &[
            (K::Phaser, &[("rate_hz", 1.7), ("depth", 92.)]),
            (K::Chorus, &[("mix", 18.)]),
        ],
    ),
    (
        "Keys",
        "Jet stream",
        &[
            (K::Flanger, &[("rate_hz", 0.09), ("feedback", 68.)]),
            (K::Imager, &[("width", 133.)]),
        ],
    ),
    (
        "Master",
        "Gentle finish",
        &[
            (
                K::Compressor,
                &[("ratio", 1.4), ("threshold_db", -12.), ("attack_ms", 35.)],
            ),
            (K::Limiter, &[("ceiling_db", -1.2)]),
        ],
    ),
    (
        "Master",
        "Wide horizon",
        &[
            (K::Imager, &[("width", 113.), ("mono_bass_hz", 115.)]),
            (K::Limiter, &[("ceiling_db", -1.5)]),
        ],
    ),
    (
        "Master",
        "Soft edges",
        &[
            (K::Saturation, &[("mix", 22.), ("tone", -10.)]),
            (K::Limiter, &[("release_ms", 180.)]),
        ],
    ),
    (
        "Master",
        "Three zones",
        &[
            (
                K::Multiband,
                &[("low_ratio", 1.4), ("mid_ratio", 1.25), ("high_ratio", 1.3)],
            ),
            (K::Limiter, &[("ceiling_db", -1.3)]),
        ],
    ),
    (
        "Master",
        "Open window",
        &[
            (
                K::Equalizer,
                &[
                    ("band3_gain_db", -1.),
                    ("band8_mode", 2.),
                    ("band8_gain_db", 1.),
                ],
            ),
            (K::Limiter, &[("drive_db", 1.)]),
        ],
    ),
    (
        "Bass motion",
        "Canal Teeth",
        &[
            (
                K::AutoFilter,
                &[("cutoff_hz", 680.), ("lfo_sync", 10.), ("lfo_depth", 61.)],
            ),
            (K::Shaper, &[("drive_db", 9.), ("output_db", -6.)]),
            (K::Squash, &[("depth", 37.)]),
        ],
    ),
    (
        "Bass motion",
        "Split Reed",
        &[
            (
                K::AutoFilter,
                &[("mode", 4.), ("vowel", 62.), ("follower_amount", 24.)],
            ),
            (K::Shaper, &[("curve", 3.), ("bias", 0.2), ("mix", 48.)]),
        ],
    ),
    (
        "Bass motion",
        "Latch Gate",
        &[
            (
                K::Pump,
                &[("curve", 1.), ("depth", 92.), ("smoothing_ms", 3.)],
            ),
            (K::Crush, &[("bits", 7.), ("mix", 26.)]),
        ],
    ),
    (
        "Bass motion",
        "Riverbed",
        &[
            (K::Squash, &[("depth", 24.), ("low_gain_db", -2.)]),
            (K::Limiter, &[("ceiling_db", -1.3)]),
        ],
    ),
    (
        "Bass motion",
        "Quartz Steps",
        &[
            (
                K::Crush,
                &[("bits", 5.), ("rate_hz", 8400.), ("jitter", 8.)],
            ),
            (K::Squash, &[("depth", 44.), ("high_gain_db", -3.)]),
        ],
    ),
    (
        "Bass motion",
        "Under Current",
        &[
            (K::Pump, &[("curve", 0.), ("depth", 67.), ("offset", 8.)]),
            (K::Chorus, &[("rate_hz", 0.32), ("mix", 16.)]),
        ],
    ),
    (
        "Bass motion",
        "Ink Bloom",
        &[
            (
                K::AutoFilter,
                &[
                    ("cutoff_hz", 410.),
                    ("lfo_depth", 0.),
                    ("follower_amount", 72.),
                ],
            ),
            (K::Squash, &[("depth", 29.), ("time", 180.)]),
        ],
    ),
    (
        "Bass motion",
        "Slipstream",
        &[
            (K::Shaper, &[("curve", 2.), ("drive_db", 13.), ("mix", 29.)]),
            (
                K::AutoFilter,
                &[("mode", 3.), ("lfo_shape", 1.), ("lfo_sync", 7.)],
            ),
        ],
    ),
    (
        "Bass motion",
        "Paper Rotor",
        &[
            (
                K::Crush,
                &[
                    ("rate_hz", 12500.),
                    ("anti_alias", 1.),
                    ("jitter", 41.),
                    ("mix", 43.),
                ],
            ),
            (K::Pump, &[("curve", 2.), ("depth", 51.)]),
        ],
    ),
    (
        "Bass motion",
        "Cross Hatch",
        &[
            (
                K::AutoFilter,
                &[("mode", 1.), ("lfo_sync", 12.), ("resonance", 38.)],
            ),
            (K::Crush, &[("bits", 9.), ("rate_hz", 16000.)]),
        ],
    ),
    (
        "Bass motion",
        "Slate Punch",
        &[
            (
                K::Shaper,
                &[("curve", 1.), ("drive_db", 8.), ("output_db", -5.)],
            ),
            (
                K::Pump,
                &[("curve", 0.), ("depth", 33.), ("smoothing_ms", 7.)],
            ),
        ],
    ),
    (
        "Bass motion",
        "Cinder Halo",
        &[
            (K::Crush, &[("bits", 6.), ("mix", 19.)]),
            (K::Shaper, &[("curve", 6.), ("mix", 23.)]),
            (K::Squash, &[("depth", 18.), ("time", 240.)]),
        ],
    ),
];

#[test]
fn bass_bank_covers_the_five_editors_and_distinct_paths() {
    let mut paths = Vec::new();
    for &(_, _, stages) in FACTORY.iter().filter(|c| c.0 == "Bass motion") {
        assert!(stages.len() >= 2);
        let order: Vec<_> = stages.iter().map(|s| s.0).collect();
        assert!(!paths.contains(&order));
        paths.push(order);
    }
    assert!(paths.len() >= 12);
    for kind in [K::Crush, K::Shaper, K::Squash, K::AutoFilter, K::Pump] {
        assert!(paths.iter().flatten().any(|k| *k == kind));
    }
}

#[test]
fn every_factory_chain_uses_valid_native_settings() {
    let mut names = std::collections::HashSet::new();
    for &(_, name, stages) in FACTORY {
        assert!(names.insert(name));
        for &(kind, settings) in stages {
            for &(key, value) in settings {
                let desc = crate::builtin_params(kind)
                    .iter()
                    .find(|p| p.key == key)
                    .unwrap_or_else(|| panic!("{name}: {key}"));
                assert_eq!(desc.clamp(value), value, "{name}: {key}");
            }
        }
    }
}
