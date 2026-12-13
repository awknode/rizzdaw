//! Original factory scores. Each row sets oscillator pair, interval, balance,
//! spectral corner, ADSR, articulation strength and LFO speed. The bank gives
//! these last two their musical context (e.g. strike vs. swell vs. wobble).
use super::{
    Arp, BANKS, Filter, Patch, Route, Source, Target, Tone,
    Wave::{self, *},
};

type Score = (
    &'static str,
    Wave,
    Wave,
    i8,
    u8,
    u8,
    u16,
    u16,
    u8,
    u16,
    u8,
    u8,
);

#[rustfmt::skip]
const SCORES: [[Score;13];8] = [
    [ // Bright leads
        ("Nova", Saw, Pulse, 12, 27, 65, 7, 310, 74, 190, 48, 52),
        ("Nova Flare", Wire, Saw, 7, 39, 72, 2, 160, 60, 250, 71, 66),
        ("Nova Comet", Triangle, Reed, 19, 32, 80, 18, 440, 58, 380, 34, 48),
        ("Nova Horizon", Saw, Sine, -12, 40, 52, 74, 740, 83, 400, 88, 23),
        ("Nova Vector", Comb, Wire, 0, 52, 69, 4, 240, 56, 85, 64, 80),
        ("Nova Astrolabe", Pulse, Bell, 12, 38, 76, 31, 260, 68, 550, 82, 39),
        ("Nova Lander", Reed, Triangle, -7, 31, 59, 1, 85, 72, 75, 23, 71),
        ("Nova Beacon", Sine, Pulse, 24, 22, 64, 48, 315, 86, 240, 42, 55),
        ("Nova Rocket", Saw, Wire, 12, 48, 84, 1, 140, 70, 145, 93, 47),
        ("Nova Ray", Bell, Pulse, -12, 52, 78, 15, 180, 81, 120, 52, 61),
        ("Nova Radar", Pulse, Comb, 7, 15, 48, 9, 350, 46, 270, 79, 114),
        ("Nova Tail", Wire, Triangle, 0, 48, 54, 64, 400, 75, 730, 35, 32),
        ("Nova Solo", Triangle, Saw, 0, 24, 43, 22, 170, 90, 140, 18, 59),
    ],
    [ // Soft keys
        ("Velvet", Triangle, Sine, 12, 21, 41, 11, 940, 35, 410, 28, 36),
        ("Velvet Felt", Sine, Reed, 0, 14, 34, 21, 1370, 16, 270, 51, 17),
        ("Velvet Hearth", Reed, Triangle, -12, 40, 47, 45, 410, 62, 500, 73, 44),
        ("Velvet Tine", Sine, Bell, 12, 32, 64, 3, 860, 20, 310, 35, 55),
        ("Velvet Linen", Triangle, Pulse, 0, 20, 59, 14, 530, 28, 190, 16, 22),
        ("Velvet Book", Sine, Wire, 19, 11, 49, 4, 340, 10, 180, 42, 68),
        ("Velvet Nap", Triangle, Reed, 7, 26, 36, 75, 680, 45, 640, 82, 19),
        ("Velvet Pearl", Bell, Triangle, -12, 64, 45, 18, 1190, 31, 340, 45, 42),
        ("Velvet Cocoa", Pulse, Sine, 0, 66, 34, 27, 740, 27, 225, 58, 34),
        ("Velvet Reed", Reed, Sine, 12, 29, 62, 8, 530, 46, 160, 70, 57),
        ("Velvet Plum", Wire, Triangle, 0, 73, 51, 2, 470, 25, 130, 24, 41),
        ("Velvet Dusk", Saw, Sine, -12, 55, 32, 110, 1580, 41, 850, 60, 14),
        ("Velvet Dew", Sine, Comb, 24, 17, 71, 5, 1130, 11, 470, 33, 62),
    ],
    [ // Tuned percussion
        ("Glass", Bell, Sine, 19, 31, 84, 2, 1250, 12, 800, 44, 36),
        ("Glass Drop", Sine, Wire, 12, 26, 63, 5, 380, 4, 320, 26, 23),
        ("Glass Orbit", Comb, Bell, -12, 35, 89, 19, 1640, 22, 1100, 67, 11),
        ("Glass Jar", Triangle, Comb, 7, 45, 72, 1, 290, 0, 170, 72, 52),
        ("Glass Rain", Bell, Wire, 24, 40, 98, 8, 730, 6, 560, 85, 72),
        ("Glass Harp", Wire, Sine, 0, 31, 70, 30, 1720, 40, 820, 17, 32),
        ("Glass Dust", Sine, Bell, 18, 34, 87, 2, 450, 0, 310, 52, 47),
        ("Glass Tile", Pulse, Triangle, 12, 69, 52, 3, 195, 3, 225, 21, 63),
        ("Glass Bottle", Reed, Sine, 7, 36, 49, 18, 710, 7, 490, 41, 41),
        ("Glass Frost", Comb, Sine, 24, 28, 95, 36, 2080, 19, 1380, 93, 19),
        ("Glass Echo", Sine, Triangle, 19, 45, 80, 15, 970, 22, 720, 36, 26),
        ("Glass Needle", Wire, Pulse, 19, 19, 91, 1, 175, 8, 120, 67, 88),
        ("Glass Chalice", Bell, Reed, -7, 33, 68, 10, 1330, 17, 880, 61, 21),
    ],
    [ // Pads
        ("Bloom", Saw, Triangle, 12, 44, 52, 290, 900, 81, 1050, 52, 4),
        ("Bloom Iris", Pulse, Reed, 7, 27, 46, 130, 1500, 72, 900, 33, 8),
        ("Bloom Sky", Sine, Bell, 19, 19, 83, 560, 1740, 60, 1800, 70, 2),
        ("Bloom Ash", Wire, Sine, -12, 46, 38, 180, 725, 70, 780, 41, 6),
        ("Bloom Meadow", Triangle, Saw, 0, 24, 45, 415, 1300, 85, 960, 56, 11),
        ("Bloom Cloud", Bell, Triangle, -12, 65, 68, 740, 1800, 71, 1900, 62, 3),
        ("Bloom Tangle", Comb, Saw, -5, 28, 59, 230, 1140, 83, 1110, 79, 15),
        ("Bloom Mist", Sine, Reed, 12, 36, 43, 350, 800, 91, 820, 24, 12),
        ("Bloom Thorn", Wire, Pulse, 0, 58, 71, 92, 710, 58, 490, 84, 21),
        ("Bloom Pool", Triangle, Comb, 24, 12, 94, 510, 1940, 62, 1450, 38, 5),
        ("Bloom Fern", Reed, Pulse, 0, 30, 37, 205, 1370, 81, 1200, 43, 9),
        ("Bloom Canopy", Saw, Bell, 7, 50, 78, 810, 2250, 74, 2000, 66, 1),
        ("Bloom Garden", Pulse, Sine, -12, 62, 34, 125, 830, 77, 640, 29, 7),
    ],
    [ // Bass
        ("Subspace", Saw, Sine, -12, 35, 32, 3, 390, 73, 105, 60, 14),
        ("Subspace Rubber", Pulse, Triangle, 0, 40, 25, 2, 170, 52, 70, 84, 38),
        ("Subspace Bow", Reed, Pulse, -12, 35, 44, 42, 640, 69, 180, 28, 21),
        ("Subspace Floor", Sine, Triangle, -12, 28, 27, 9, 1100, 89, 260, 17, 8),
        ("Subspace Wobble", Wire, Saw, 0, 42, 51, 5, 750, 83, 165, 99, 40),
        ("Subspace Growl", Comb, Reed, -12, 46, 60, 11, 280, 72, 110, 90, 62),
        ("Subspace Pocket", Triangle, Saw, 12, 21, 37, 1, 210, 31, 55, 44, 19),
        ("Subspace Snap", Saw, Pulse, 19, 19, 46, 1, 125, 41, 40, 67, 53),
        ("Subspace Drone", Reed, Sine, -7, 31, 34, 68, 810, 91, 490, 36, 6),
        ("Subspace Tide", Pulse, Saw, -12, 42, 57, 29, 420, 75, 280, 73, 12),
        ("Subspace Pluck", Sine, Wire, 12, 48, 40, 2, 310, 20, 135, 57, 29),
        ("Subspace Engine", Saw, Comb, 7, 25, 67, 7, 510, 76, 160, 88, 80),
        ("Subspace Pillow", Triangle, Sine, 0, 42, 22, 27, 710, 66, 210, 22, 11),
    ],
    [ // Clocked patterns
        ("Mosaic", Saw, Pulse, 0, 33, 63, 3, 170, 45, 130, 43, 24),
        ("Mosaic Loom", Triangle, Reed, 12, 30, 49, 21, 240, 75, 180, 21, 17),
        ("Mosaic Steps", Bell, Pulse, 7, 36, 77, 6, 115, 26, 95, 56, 46),
        ("Mosaic Parade", Pulse, Sine, -12, 35, 68, 2, 260, 60, 115, 84, 31),
        ("Mosaic Chime", Sine, Bell, 19, 29, 80, 4, 195, 48, 320, 32, 20),
        ("Mosaic Arcade", Pulse, Wire, 12, 37, 89, 1, 92, 66, 75, 70, 78),
        ("Mosaic Train", Comb, Triangle, -12, 43, 56, 8, 280, 56, 205, 48, 13),
        ("Mosaic Cork", Reed, Saw, 0, 59, 53, 1, 73, 29, 60, 74, 40),
        ("Mosaic Ripple", Triangle, Wire, 7, 25, 74, 26, 310, 74, 240, 28, 9),
        ("Mosaic Wheel", Wire, Bell, 12, 37, 76, 11, 135, 60, 130, 63, 53),
        ("Mosaic Flicker", Saw, Comb, 19, 16, 83, 2, 78, 42, 65, 95, 81),
        ("Mosaic Grid", Saw, Sine, -12, 38, 39, 5, 140, 53, 135, 50, 18),
        ("Mosaic Sail", Reed, Triangle, 0, 26, 50, 42, 370, 76, 310, 17, 7),
    ],
    [ // Saturated and nasal
        ("Ember", Saw, Reed, 0, 39, 49, 7, 470, 71, 180, 69, 31),
        ("Ember Copper", Wire, Pulse, 7, 31, 58, 22, 390, 61, 310, 82, 25),
        ("Ember Torch", Pulse, Saw, 12, 55, 64, 3, 275, 88, 135, 96, 55),
        ("Ember Dust", Comb, Triangle, -12, 71, 61, 9, 615, 35, 470, 46, 15),
        ("Ember Smoke", Triangle, Saw, 7, 25, 36, 120, 920, 76, 680, 23, 9),
        ("Ember Coal", Reed, Wire, -12, 52, 42, 11, 710, 51, 225, 79, 44),
        ("Ember Sizzle", Saw, Comb, 24, 18, 80, 2, 140, 47, 195, 73, 71),
        ("Ember Firefly", Sine, Bell, 19, 44, 67, 13, 420, 33, 370, 52, 61),
        ("Ember Kiln", Pulse, Triangle, -7, 33, 38, 35, 280, 64, 265, 58, 20),
        ("Ember Rust", Wire, Saw, -12, 34, 75, 4, 200, 72, 145, 90, 81),
        ("Ember Glow", Triangle, Pulse, 0, 25, 47, 73, 860, 77, 510, 36, 13),
        ("Ember Brick", Comb, Pulse, 12, 54, 52, 2, 105, 41, 65, 61, 33),
        ("Ember Axe", Saw, Wire, -5, 27, 72, 16, 370, 69, 430, 87, 48),
    ],
    [ // Noise-transient one shots
        ("Impact", Sine, Triangle, -12, 42, 36, 1, 340, 0, 180, 19, 52),
        ("Impact Sand", Pulse, Wire, 12, 54, 87, 1, 85, 0, 70, 95, 91),
        ("Impact Rim", Bell, Comb, 19, 48, 75, 1, 112, 0, 95, 36, 58),
        ("Impact Floor", Triangle, Sine, -12, 59, 27, 3, 620, 0, 320, 12, 25),
        ("Impact Brush", Reed, Pulse, 7, 46, 65, 14, 240, 0, 210, 88, 80),
        ("Impact Tin", Comb, Bell, 11, 38, 90, 2, 435, 0, 295, 61, 75),
        ("Impact Wood", Triangle, Reed, 19, 32, 42, 1, 165, 0, 120, 28, 33),
        ("Impact Crash", Wire, Bell, 18, 53, 97, 6, 1330, 0, 820, 100, 62),
        ("Impact Stick", Saw, Pulse, 24, 39, 64, 1, 56, 0, 40, 52, 47),
        ("Impact Gong", Bell, Sine, -7, 35, 71, 11, 1950, 0, 1100, 47, 11),
        ("Impact Thud", Sine, Pulse, 0, 29, 31, 2, 210, 0, 150, 32, 27),
        ("Impact Clap", Saw, Comb, 7, 49, 83, 4, 185, 0, 130, 97, 140),
        ("Impact Stone", Reed, Sine, 12, 24, 59, 1, 370, 0, 240, 43, 40),
    ],
];

pub(super) fn presets() -> impl Iterator<Item = Tone> {
    SCORES.iter().enumerate().flat_map(|(bank, rows)| {
        rows.iter().enumerate().map(move |(i, &score)| {
            let (
                name,
                a,
                b,
                interval,
                blend,
                cutoff,
                attack,
                decay,
                sustain,
                release,
                strength,
                lfo,
            ) = score;
            let amount = strength as i8;
            use Source::*;
            use Target::*;
            let route = |source, target, depth| Route {
                source,
                target,
                depth,
            };
            let mut p = Patch {
                a,
                b,
                interval,
                blend,
                attack,
                decay,
                sustain,
                release,
                cutoff,
                lfo,
                unison: 1,
                detune: 8,
                sub: 0,
                noise: 0,
                filter: Filter::Low,
                resonance: strength / 2,
                rise: 0,
                fall: decay,
                arp: Arp::Off,
                division: 4,
                gate: 72,
                drive: 0,
                ring: 0,
                chorus: 0,
                brightness: 0,
                motion: 0,
                body: 0,
                space: 0,
                matrix: [
                    route(Envelope, Cutoff, 26),
                    route(Lfo, Phase, 9),
                    route(Velocity, Blend, 20),
                    route(Key, Cutoff, -15),
                ],
            };
            match bank {
                0 => {
                    p.unison = 2 + strength / 30;
                    p.detune = 4 + strength / 5;
                    p.drive = strength / 3;
                    p.chorus = strength / 2;
                }
                1 => {
                    p.chorus = strength;
                    p.matrix[1] = route(Lfo, Level, amount / 3);
                    p.noise = 2;
                }
                2 => {
                    p.ring = strength / 2;
                    p.matrix[0] = route(Envelope, Ring, amount / 3);
                    p.chorus = 22;
                }
                3 => {
                    p.rise = attack * 2;
                    p.unison = 3;
                    p.detune = strength / 3;
                    p.chorus = 67;
                    p.matrix[1] = route(Lfo, Blend, amount / 2);
                }
                4 => {
                    p.sub = 76;
                    p.drive = strength / 2;
                    p.resonance = strength;
                    p.matrix[1] = route(Lfo, Cutoff, amount / 3);
                }
                5 => {
                    p.arp = [
                        Arp::Pendulum,
                        Arp::Fifths,
                        Arp::Minor,
                        Arp::Pulse,
                        Arp::Major,
                        Arp::Octaves,
                    ][i % 6];
                    p.division = [4, 2, 3, 4, 2, 6, 3, 8, 2, 4, 6, 3, 1][i];
                    p.gate = 100 - strength / 2;
                    p.matrix[1] = route(Lfo, Cutoff, amount / 4);
                }
                6 => {
                    p.drive = strength;
                    p.noise = strength / 7;
                    p.unison = 2;
                    p.detune = strength / 3;
                    if i % 3 == 0 {
                        p.filter = Filter::Band;
                    }
                    p.matrix[1] = route(Lfo, Cutoff, 18);
                }
                _ => {
                    p.noise = strength;
                    p.drive = 32;
                    p.fall = (decay / 6).max(15);
                    if strength > 80 {
                        p.filter = Filter::High;
                    }
                    p.matrix[0] = route(Envelope, Phase, -95);
                    p.matrix[1] = route(Lfo, Level, amount / 3);
                }
            }
            Tone {
                name,
                bank: BANKS[bank + 1],
                patch: Some(p),
            }
        })
    })
}
