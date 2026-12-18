use super::{Color, Line};
use serde_json::{Value, json};

fn patch(set: Value, routes: &[(&str, &str, f64, &str)]) -> Value {
    let mut slots = Vec::new();
    for (i, &(source, dest, depth, via)) in routes.iter().enumerate() {
        let mut slot = json!({"slot":i+1, "source":source, "dest":dest, "depth":depth});
        if !via.is_empty() {
            slot["via"] = json!(via);
        }
        slots.push(slot);
    }
    json!({"version":1, "set":set, "route":slots})
}

fn chord(line: &mut Line, start: i64, gate: i64, keys: &[u8], velocity: u8) {
    line.extend(keys.iter().map(|&key| (start, gate, key, velocity)));
}

pub(super) fn colors() -> [Color; 12] {
    [
        estuary(),
        mallets(),
        turbine(),
        kite(),
        juniper(),
        braid(),
        semaphore(),
        frost(),
        bellows(),
        lantern(),
        gravel(),
        undertow(),
    ]
}

fn estuary() -> Color {
    let mut line = Line::new();
    chord(&mut line, 0, 29, &[45, 52, 59, 60], 78);
    chord(&mut line, 16, 12, &[67], 64);
    chord(&mut line, 30, 16, &[41, 48, 57, 64], 87);
    chord(&mut line, 46, 16, &[43, 50, 57, 62], 74);
    Color {
        name: "Estuary Glass",
        role: "evolving pad",
        bpm: 84,
        bars: 4,
        tail_ms: 2000,
        line,
        intent: "ENV1 swells; ENV2 opens the low pass before ENV3 brings in a second, independently scanning vowel layer.",
        play: "Hold the first Am(add9) for both stages. Macro 1 sets the late layer depth; the triangle counter-scans both tables.",
        gestures: &[],
        patch: patch(
            json!({
                "osc1.table":"Slow Braid", "osc1.pos":0.38, "osc1.level":0.35, "osc1.unison":3,
                "osc1.detune":0.09, "osc1.spread":0.94, "osc1.random":0.7,
                "osc2.table":"Velvet Mouth", "osc2.pos":0.61, "osc2.level":0.025, "osc2.unison":2,
                "osc2.detune":0.05, "osc2.spread":0.65, "filter1.cutoff":0.46, "filter1.resonance":0.18,
                "env1.attack":0.048, "env1.release":0.75, "env2.attack":0.084, "env2.decay":0.72,
                "env2.sustain":0.36, "env2.release":0.7, "env3.attack":0.21, "env3.sustain":1.0,
                "env3.release":0.73, "macro1":0.76, "lfo1.shape":"triangle", "lfo1.sync":"1/1D", "lfo1.global":true
            }),
            &[
                ("env2", "filter1.cutoff", 0.37, ""),
                ("env3", "osc2.level", 0.38, "macro1"),
                ("lfo1", "osc1.pos", 0.29, ""),
                ("lfo1", "osc2.pos", -0.31, ""),
            ],
        ),
    }
}

fn mallets() -> Color {
    let mut line = Line::new();
    for (t, keys) in [
        (0, [50, 57, 60, 65]),
        (16, [43, 53, 59, 64]),
        (32, [48, 55, 59, 64]),
        (48, [45, 52, 60, 67]),
    ] {
        chord(&mut line, t, 6, &keys, 53);
        chord(&mut line, t + 8, 7, &keys, 113);
    }
    Color {
        name: "Porch Mallets",
        role: "velocity keys",
        bpm: 90,
        bars: 4,
        tail_ms: 800,
        line,
        intent: "A pipe body sustains under a metal strike. Velocity scales the short ENV2 transient and opens the filter.",
        play: "Compare each identical voicing at velocities 53 and 113. Macro 2 sets the upward table shift on hard notes.",
        gestures: &[],
        patch: patch(
            json!({
                "osc1.table":"Portico", "osc1.pos":0.25, "osc1.level":0.39, "osc2.table":"Wire Chime",
                "osc2.pos":0.19, "osc2.level":0.015, "filter1.cutoff":0.46, "filter1.resonance":0.11,
                "env1.attack":0.0003, "env1.decay":0.69, "env1.sustain":0.32, "env1.release":0.65,
                "env2.attack":0.0001, "env2.decay":0.52, "env2.sustain":0.0, "env2.release":0.44, "macro2":0.66
            }),
            &[
                ("env2", "osc2.level", 0.53, "velocity"),
                ("velocity", "filter1.cutoff", 0.45, ""),
                ("velocity", "osc1.pos", 0.65, "macro2"),
                ("key", "osc2.pos", 0.5, ""),
            ],
        ),
    }
}

fn turbine() -> Color {
    let mut line = Line::new();
    for (bar, root) in [29, 29, 32, 34, 36, 29].into_iter().enumerate() {
        let t = bar as i64 * 16;
        if bar.is_multiple_of(2) {
            line.extend([(t, 11, root, 109), (t + 12, 3, root + 12, 91)]);
        } else {
            line.extend([
                (t, 3, root, 114),
                (t + 5, 2, root + 7, 81),
                (t + 8, 8, root, 105),
            ]);
        }
    }
    Color {
        name: "Turbine Teeth",
        role: "moving bass",
        bpm: 140,
        bars: 6,
        tail_ms: 350,
        line,
        intent: "A quarter-triplet triangle scans a comb spectrum against a descending eighth-note ladder sweep. Basic stays at sine position.",
        play: "Alternate held roots and clipped replies. Macro 1 scales the cutoff stroke; macro 2 scales table travel.",
        gestures: &[],
        patch: patch(
            json!({
                "mode":"mono", "osc1.table":"Coil Jaw", "osc1.pos":0.49, "osc1.level":0.45,
                "osc2.table":"Basic", "osc2.pos":0.0, "osc2.level":0.23, "filter1.mode":"ladder",
                "filter1.cutoff":0.52, "filter1.drive":0.14, "filter1.resonance":0.32, "env1.release":0.43,
                "lfo1.shape":"triangle", "lfo1.sync":"1/4T", "lfo1.global":true,
                "lfo2.shape":"saw-down", "lfo2.sync":"1/8", "lfo2.global":true, "macro1":0.69, "macro2":0.81
            }),
            &[
                ("lfo1", "osc1.pos", 0.46, "macro2"),
                ("lfo2", "filter1.cutoff", 0.32, "macro1"),
                ("lfo1", "osc1.level", 0.16, "velocity"),
                ("velocity", "filter1.cutoff", 0.07, ""),
            ],
        ),
    }
}

fn kite() -> Color {
    Color {
        name: "Kite String",
        role: "pressure and wheel lead",
        bpm: 88,
        bars: 4,
        tail_ms: 650,
        intent: "Overlap notes for portamento. Pressure opens the low pass and brings forward a mirrored countervoice; wheel controls wavetable flutter.",
        play: "Begin dry, press into the high D, then raise wheel on the answering phrase. Bend scoops into the first and last notes.",
        line: vec![
            (0, 7, 65, 93),
            (6, 4, 69, 87),
            (9, 5, 72, 96),
            (16, 10, 74, 109),
            (25, 4, 72, 90),
            (31, 4, 69, 84),
            (34, 6, 67, 87),
            (41, 3, 69, 98),
            (43, 5, 72, 101),
            (49, 4, 64, 86),
            (52, 10, 65, 95),
        ],
        gestures: &[
            (0, [0., -0.5, 0.]),
            (1, [0., 0., 0.]),
            (9, [0., 0., 0.16]),
            (16, [0.12, 0., 0.35]),
            (22, [0.32, 0., 0.96]),
            (29, [0., 0., 0.08]),
            (34, [0.15, 0., 0.12]),
            (41, [0.8, 0., 0.35]),
            (47, [0.98, 0., 0.68]),
            (51, [0.08, 0., 0.2]),
            (52, [0.08, -0.35, 0.2]),
            (53, [0.12, 0., 0.36]),
            (59, [0.6, 0., 0.75]),
            (63, [0., 0., 0.]),
        ],
        patch: patch(
            json!({
                "mode":"legato", "glide.time":0.047, "glide.trigger":"legato", "osc1.table":"Side Lit",
                "osc1.pos":0.43, "osc1.level":0.43, "osc2.table":"Paper Tenor", "osc2.pos":0.3,
                "osc2.level":0.025, "osc2.warp.mode":"mirror-aa", "osc2.warp.amount":0.22,
                "filter1.cutoff":0.55, "filter1.resonance":0.21, "env1.attack":0.0012, "env1.release":0.59,
                "lfo1.shape":"triangle", "lfo1.sync":"free", "lfo1.rate":0.75, "lfo1.origin":"note"
            }),
            &[
                ("pressure", "filter1.cutoff", 0.36, ""),
                ("pressure", "osc2.level", 0.27, ""),
                ("lfo1", "osc1.pos", 0.34, "wheel"),
                ("wheel", "osc2.pos", 0.52, ""),
            ],
        ),
    }
}

fn juniper() -> Color {
    let mut line = Line::new();
    for (t, tones) in [
        (0, [52, 59, 64, 67]),
        (16, [48, 55, 64, 67]),
        (32, [50, 57, 62, 66]),
        (48, [47, 54, 62, 66]),
    ] {
        for (at, d, v) in [
            (0, 0, 108),
            (3, 2, 82),
            (5, 1, 62),
            (8, 3, 102),
            (11, 2, 79),
            (14, 1, 92),
        ] {
            line.push((t + at, 2, tones[d], v));
        }
    }
    Color {
        name: "Juniper Pick",
        role: "short pluck",
        bpm: 94,
        bars: 4,
        tail_ms: 450,
        line,
        intent: "A fast noise pick falls away before the hollow string body. Per-note random position varies the pick.",
        play: "Accent the first and fourth strokes. Velocity scales the ENV2 filter snap; Macro 1 trims the noise strike.",
        gestures: &[],
        patch: patch(
            json!({
                "osc1.table":"Square Sail", "osc1.level":0.44, "osc1.pos":0.76,
                "osc1.warp.mode":"pulse-width", "osc1.warp.amount":0.22,
                "osc2.table":"Sand Tray", "osc2.level":0.0, "osc2.pos":0.36,
                "env1.attack":0.00015, "env1.decay":0.54, "env1.sustain":0.04, "env1.release":0.5,
                "env2.attack":0.0001, "env2.decay":0.47, "env2.sustain":0.0,
                "env3.attack":0.00005, "env3.decay":0.35, "env3.sustain":0.0,
                "filter1.cutoff":0.43, "filter1.resonance":0.3, "macro1":0.64
            }),
            &[
                ("env2", "filter1.cutoff", 0.57, "velocity"),
                ("env3", "osc2.level", 0.44, "macro1"),
                ("random", "osc2.pos", 0.18, ""),
                ("env2", "osc1.pos", -0.29, ""),
            ],
        ),
    }
}

fn braid() -> Color {
    let mut line = Line::new();
    for (t, keys) in [
        (0, [48, 55, 63]),
        (16, [44, 55, 60]),
        (32, [51, 58, 67]),
        (48, [46, 53, 62]),
        (64, [43, 55, 59]),
        (80, [48, 55, 63]),
    ] {
        chord(&mut line, t, 5, &keys, 95);
        chord(&mut line, t + 7, 2, &keys, 73);
        chord(&mut line, t + 11, 4, &keys, 109);
    }
    Color {
        name: "Ribbon Braid",
        role: "wide chord stabs",
        bpm: 128,
        bars: 6,
        tail_ms: 650,
        line,
        intent: "A narrow core anchors a seven-copy fan. Parallel low and high passes separate the moving edges.",
        play: "Play short offbeats against the longer stabs. Macro 1 balances the wide layer; velocity opens the lower branch.",
        gestures: &[],
        patch: patch(
            json!({
                "osc1.table":"Felt Tooth", "osc1.level":0.27, "osc1.pos":0.46,
                "osc2.table":"Glass Pennant", "osc2.level":0.04, "osc2.pos":0.52, "osc2.unison":7,
                "osc2.detune":0.18, "osc2.spread":1.0, "osc2.random":0.63, "osc2.blend":0.82,
                "routing":"parallel", "filter1.mode":"low", "filter1.cutoff":0.54,
                "filter2.mode":"high", "filter2.cutoff":0.69, "env1.attack":0.0015, "env1.release":0.61,
                "lfo1.shape":"triangle", "lfo1.sync":"1/2D", "lfo1.global":true, "macro1":0.79
            }),
            &[
                ("macro1", "osc2.level", 0.48, ""),
                ("lfo1", "filter2.cutoff", 0.15, ""),
                ("velocity", "filter1.cutoff", 0.24, ""),
                ("lfo1", "osc2.pos", -0.21, "macro1"),
            ],
        ),
    }
}

fn semaphore() -> Color {
    let mut line = Line::new();
    for (t, root) in [(0, 50), (16, 53), (32, 48), (48, 43), (64, 45), (80, 50)] {
        chord(&mut line, t, 10, &[root, root + 7], 94);
        line.push((t + 10, 6, root + 12, 106));
    }
    Color {
        name: "Semaphore Row",
        role: "rhythmic sequence",
        bpm: 124,
        bars: 6,
        tail_ms: 400,
        line,
        intent: "Six amplitude steps over a dotted quarter interlock with a quarter-note pulse on the second oscillator.",
        play: "Hold each fifth, then answer an octave up. Macro 3 sets step contrast; pitch changes come from the notes.",
        gestures: &[],
        patch: patch(
            json!({
                "osc1.table":"Amber Cursor", "osc1.pos":0.33, "osc1.level":0.28,
                "osc2.table":"Blue Shutters", "osc2.level":0.12, "osc2.pos":0.63,
                "filter1.cutoff":0.61, "filter1.resonance":0.21, "env1.release":0.44, "macro3":0.94,
                "lfo1.shape":"steps", "lfo1.count":6, "lfo1.sync":"1/4D", "lfo1.global":true,
                "lfo1.step.1.value":1.0, "lfo1.step.2.value":0.08, "lfo1.step.3.value":0.52,
                "lfo1.step.4.value":0.88, "lfo1.step.5.value":0.0, "lfo1.step.6.value":0.32,
                "lfo1.step.3.glide":0.52, "lfo1.step.6.glide":0.85,
                "lfo2.shape":"pulse", "lfo2.width":0.32, "lfo2.sync":"1/4", "lfo2.global":true
            }),
            &[
                ("lfo1", "osc1.level", 0.29, "macro3"),
                ("lfo1", "filter1.cutoff", 0.23, ""),
                ("lfo2", "osc2.level", 0.11, ""),
                ("lfo2", "osc1.pos", -0.19, ""),
            ],
        ),
    }
}

fn frost() -> Color {
    Color {
        name: "Frost Atlas",
        role: "atmospheric texture",
        bpm: 86,
        bars: 4,
        tail_ms: 2250,
        line: vec![
            (0, 40, 36, 92),
            (6, 24, 55, 74),
            (14, 31, 62, 67),
            (27, 31, 43, 89),
            (38, 21, 58, 71),
            (47, 14, 60, 88),
        ],
        intent: "A pitched stop sits behind a spread noise band. Two note-relative random curves move table color and notch independently.",
        play: "Overlap low fifths with isolated high notes. Macro 4 scales spectral drift; each key has a different starting registration.",
        gestures: &[],
        patch: patch(
            json!({
                "osc1.table":"Night Gravel", "osc1.pos":0.39, "osc1.level":0.35, "osc1.unison":3,
                "osc1.detune":0.21, "osc1.random":0.8, "osc1.spread":0.96,
                "osc2.table":"Quiet Nave", "osc2.pos":0.27, "osc2.level":0.15,
                "filter1.mode":"notch", "filter1.cutoff":0.58, "filter1.resonance":0.29,
                "filter2.mode":"low", "filter2.cutoff":0.87, "env1.attack":0.078, "env1.release":0.77,
                "lfo1.shape":"smooth-random", "lfo1.origin":"note", "lfo1.sync":"free", "lfo1.rate":0.48,
                "lfo2.shape":"smooth-random", "lfo2.origin":"note", "lfo2.sync":"1/4D", "macro4":0.84
            }),
            &[
                ("lfo1", "osc1.pos", 0.42, "macro4"),
                ("lfo2", "filter1.cutoff", 0.33, ""),
                ("random", "osc2.pos", 0.18, ""),
                ("lfo2", "osc2.level", -0.08, ""),
            ],
        ),
    }
}

fn bellows() -> Color {
    let mut line = Line::new();
    for (t, pair) in [
        (0, [57, 65]),
        (16, [55, 64]),
        (32, [53, 62]),
        (48, [52, 60]),
    ] {
        chord(&mut line, t, 9, &pair, 90);
        line.extend([(t + 10, 2, pair[0] + 12, 99), (t + 13, 2, pair[1], 77)]);
    }
    Color {
        name: "Brass Bellows",
        role: "paired reed phrases",
        bpm: 92,
        bars: 4,
        tail_ms: 650,
        line,
        intent: "A note-triggered rising ramp trades two registers against each other. ENV2 supplies the initial breath through a parallel band pass.",
        play: "Hold the opening dyad through two cycles and compare the short replies. Macro 2 sets the register exchange.",
        gestures: &[],
        patch: patch(
            json!({
                "osc1.table":"Gold Keys", "osc1.pos":0.83, "osc1.level":0.29,
                "osc2.table":"Skyline Alto", "osc2.pos":0.29, "osc2.level":0.23,
                "routing":"parallel", "filter1.mode":"band", "filter1.cutoff":0.45, "filter1.resonance":0.35,
                "filter2.mode":"low", "filter2.cutoff":0.69, "env1.attack":0.003, "env1.release":0.56,
                "env2.attack":0.004, "env2.decay":0.59, "env2.sustain":0.14,
                "lfo1.shape":"saw-up", "lfo1.sync":"1/4", "lfo1.origin":"note", "macro2":0.72
            }),
            &[
                ("lfo1", "osc1.level", -0.26, "macro2"),
                ("lfo1", "osc2.level", 0.26, "macro2"),
                ("env2", "filter1.cutoff", 0.32, "velocity"),
                ("key", "osc2.pos", 0.68, ""),
            ],
        ),
    }
}

fn lantern() -> Color {
    let mut line = Line::new();
    for (t, notes) in [
        (0, [59, 66, 71, 74]),
        (16, [55, 62, 69, 71]),
        (32, [52, 59, 67, 71]),
        (48, [54, 61, 70, 73]),
    ] {
        for (i, key) in notes.into_iter().enumerate() {
            let delay = 2 * i as i64;
            line.extend([(t + delay, 6, key, 99), (t + 14 - delay, 2, key, 68)]);
        }
    }
    Color {
        name: "Lantern Rain",
        role: "ringing pluck",
        bpm: 89,
        bars: 4,
        tail_ms: 1800,
        line,
        intent: "A short sync-AA strike excites a longer metallic voice. Two independent decays separate the attack from the falling partials.",
        play: "Let rising arpeggios overlap softer descending echoes. Velocity scales strike level and Macro 1 controls spectral drop.",
        gestures: &[],
        patch: patch(
            json!({
                "osc1.table":"Tin Harbor", "osc1.pos":0.13, "osc1.level":0.39, "osc1.unison":2,
                "osc1.detune":0.035, "osc1.spread":0.82, "osc1.random":0.28,
                "osc2.table":"Needle Flag", "osc2.pos":0.56, "osc2.level":0.0,
                "osc2.warp.mode":"sync-aa", "osc2.warp.amount":0.28, "filter1.cutoff":0.84,
                "env1.attack":0.0002, "env1.decay":0.69, "env1.sustain":0.09, "env1.release":0.72,
                "env2.attack":0.0001, "env2.decay":0.39, "env2.sustain":0.0,
                "env3.attack":0.0003, "env3.decay":0.59, "env3.sustain":0.0, "macro1":0.53
            }),
            &[
                ("env2", "osc2.level", 0.36, "velocity"),
                ("env3", "osc1.pos", 0.54, "macro1"),
                ("key", "filter1.cutoff", -0.31, ""),
            ],
        ),
    }
}

fn gravel() -> Color {
    let mut line = Line::new();
    for bar in 0..6 {
        let t = bar * 16;
        for (offset, key, v) in [
            (0, 33, 118),
            (3, 57, 62),
            (6, 40, 93),
            (8, 50, 111),
            (11, 57, 71),
            (14, 38, 92),
        ] {
            line.push((t + offset, 1, key, v));
        }
        if matches!(bar, 2 | 5) {
            line.extend([
                (t + 12, 1, 45, 73),
                (t + 13, 1, 50, 84),
                (t + 15, 1, 62, 104),
            ]);
        }
    }
    Color {
        name: "Gravel Relay",
        role: "pitched percussion",
        bpm: 132,
        bars: 6,
        tail_ms: 350,
        line,
        intent: "Low hits retain a tuned core; higher notes add a noise burst. A held random value changes the noise band on each eighth.",
        play: "Alternate low accents with high ghost notes. Macro 1 scales ENV2's short cutoff sweep. Raise the key for more rattle.",
        gestures: &[],
        patch: patch(
            json!({
                "osc1.table":"Cold Rivet", "osc1.pos":0.09, "osc1.level":0.44,
                "osc2.table":"Steam Tunnel", "osc2.pos":0.31, "osc2.level":0.19,
                "env1.attack":0.00008, "env1.decay":0.49, "env1.sustain":0.0, "env1.release":0.41,
                "env2.attack":0.00006, "env2.decay":0.38, "env2.sustain":0.0,
                "filter1.cutoff":0.36, "filter1.drive":0.08, "filter1.resonance":0.26,
                "lfo1.shape":"hold", "lfo1.sync":"1/8", "lfo1.global":true, "macro1":0.86
            }),
            &[
                ("env2", "filter1.cutoff", 0.63, "macro1"),
                ("key", "osc2.level", 0.85, ""),
                ("lfo1", "osc2.pos", 0.28, ""),
                ("velocity", "osc1.level", 0.17, ""),
            ],
        ),
    }
}

fn undertow() -> Color {
    Color {
        name: "Undertow Ink",
        role: "legato sub bass",
        bpm: 90,
        bars: 4,
        tail_ms: 550,
        intent: "A sine foundation carries a low Reese layer. New strikes expose its overtones, while overlapping notes glide without a new attack.",
        play: "Compare detached notes and overlapping octave drops. Macro 1 lengthens glide; Macro 2 controls the transient layer.",
        line: vec![
            (0, 7, 33, 110),
            (6, 4, 45, 91),
            (9, 5, 33, 99),
            (16, 6, 29, 107),
            (23, 3, 36, 89),
            (27, 6, 41, 103),
            (32, 8, 31, 108),
            (42, 3, 38, 95),
            (46, 5, 40, 99),
            (50, 5, 28, 105),
            (56, 3, 45, 101),
            (58, 5, 33, 109),
        ],
        gestures: &[],
        patch: patch(
            json!({
                "mode":"legato", "glide.time":0.017, "glide.trigger":"legato", "glide.type":"time",
                "osc1.table":"Basic", "osc1.pos":0.0, "osc1.level":0.52,
                "osc2.table":"Harbor Freight", "osc2.pos":0.32, "osc2.level":0.055,
                "filter1.cutoff":0.37, "filter1.cascade":true, "env1.release":0.52,
                "env2.attack":0.0007, "env2.decay":0.6, "env2.sustain":0.06,
                "macro1":0.59, "macro2":0.75
            }),
            &[
                ("macro1", "glide.time", 0.12, ""),
                ("env2", "osc2.level", 0.4, "macro2"),
                ("env2", "filter1.cutoff", 0.29, "velocity"),
                ("velocity", "osc2.pos", 0.39, ""),
            ],
        ),
    }
}
