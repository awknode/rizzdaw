//! B7 factory wiring. Selection and transactional editing belong to the host.
use super::v2::Tap;
use rizz_core::BuiltinKind;

pub const MAX_TRACKS: usize = 32;

#[derive(Clone, Copy)]
pub enum Wiring {
    Group,
    Return { reverb: bool, tap: Tap, db: f32 },
    Duck { ghost: bool, db: f32 },
}

pub type Insert = (BuiltinKind, &'static [(&'static str, f32)]);

pub struct Recipe {
    pub name: &'static str,
    pub label: &'static str,
    pub wiring: Wiring,
    pub inserts: &'static [Insert],
}

pub const ALL: &[Recipe] = &[
    Recipe {
        name: "drum_bus",
        label: "Drum bus",
        wiring: Wiring::Group,
        inserts: &[(
            BuiltinKind::Compressor,
            &[
                ("threshold_db", -18.),
                ("ratio", 2.),
                ("attack_ms", 15.),
                ("release_ms", 110.),
            ],
        )],
    },
    Recipe {
        name: "parallel_crush",
        label: "Parallel crush",
        wiring: Wiring::Return {
            reverb: false,
            tap: Tap::PreFader,
            db: -12.,
        },
        inserts: &[
            (BuiltinKind::Saturation, &[("drive_db", 9.)]),
            (BuiltinKind::Squash, &[("depth", 85.)]),
        ],
    },
    Recipe {
        name: "reverb_return",
        label: "Filtered reverb",
        wiring: Wiring::Return {
            reverb: true,
            tap: Tap::PostFader,
            db: -15.,
        },
        // Equalizer's high_pass is choice 4; the agent test checks its name.
        inserts: &[(
            BuiltinKind::Equalizer,
            &[("band1_mode", 4.), ("band1_freq_hz", 250.)],
        )],
    },
    Recipe {
        name: "ghost_kick_pump",
        label: "Ghost kick pump",
        wiring: Wiring::Duck {
            ghost: true,
            db: 12.,
        },
        inserts: &[],
    },
    Recipe {
        name: "kick_bass_duck",
        label: "Kick / bass duck",
        wiring: Wiring::Duck {
            ghost: false,
            db: 9.,
        },
        inserts: &[],
    },
];
