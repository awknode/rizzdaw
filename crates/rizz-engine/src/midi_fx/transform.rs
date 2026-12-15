use super::{Curve, Effect, MAX_NOTES, Mode, Note, ProjectKey, ticks};
use crate::music::scale::{SnapDirection, degree_to_key, snap};

// Match motion::steps' counter-based SplitMix64 and high 24 bits. Integer
// scaling keeps draws independent of floating-point math and pointer width.
fn draw(seed: u64, index: usize, choices: usize) -> usize {
    let mut z = seed.wrapping_add(0x9e37_79b9_7f4a_7c15_u64.wrapping_mul(index as u64 + 1));
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (((z >> 40) * choices as u64) >> 24) as usize
}

fn scatter(seed: u64, index: usize, radius: u16) -> i64 {
    draw(seed, index, 2 * usize::from(radius) + 1) as i64 - i64::from(radius)
}

fn quantize(n: Note, key: ProjectKey) -> Note {
    Note {
        key: snap(n.key, key.root, key.scale, SnapDirection::Nearest),
        ..n
    }
}

fn transpose(root: u8, offset: i8, key: Option<ProjectKey>) -> Option<u8> {
    let Some(k) = key else {
        return root.checked_add_signed(offset).filter(|&v| v <= 127);
    };
    let delta = i32::from(root) - i32::from(k.root);
    let pc = delta.rem_euclid(12) as u8;
    let degree = k.scale.intervals().iter().position(|&i| i == pc)? as i32 + 1;
    degree_to_key(
        k.root,
        k.scale,
        degree + i32::from(offset),
        delta.div_euclid(12) - 1,
    )
}

fn curved(v: u8, curve: Curve) -> i64 {
    // Integer quadratics with fixed endpoints 1 and 127, rounded nearest.
    let square = |x: i64| (x * x + 63) / 126;
    let v = i64::from(v);
    match curve {
        Curve::Linear => v,
        Curve::Soft => 1 + square(v - 1),
        Curve::Hard => 127 - square(127 - v),
    }
}

// Count actual emissions, including truncated notes and dropped out-of-range
// pitches. Never reserve a product of unchecked effect expansion factors.
pub(super) fn stage(
    effect: &Effect,
    notes: &[Note],
    length: i64,
    key: Option<ProjectKey>,
) -> Result<Vec<Note>, String> {
    let mut count = 0;
    emit(effect, notes, length, key, &mut |_| {
        if count == MAX_NOTES {
            return Err("MIDI FX exceeds 4096 notes per pattern".into());
        }
        count += 1;
        Ok(())
    })?;
    let mut result = Vec::with_capacity(count);
    emit(effect, notes, length, key, &mut |n| {
        result.push(n);
        Ok(())
    })?;
    // Stable ties preserve the order used by As Played and by note-on edges.
    result.sort_by_key(|n| n.start);
    Ok(result)
}

type Output<'a> = dyn FnMut(Note) -> Result<(), String> + 'a;

fn emit(
    effect: &Effect,
    notes: &[Note],
    length: i64,
    key: Option<ProjectKey>,
    out: &mut Output<'_>,
) -> Result<(), String> {
    match *effect {
        Effect::Scale {} => {
            let k = key.ok_or("Scale requires a project key")?;
            for &n in notes {
                out(quantize(n, k))?;
            }
        }
        Effect::Chord { ref intervals } => {
            for &n in notes {
                let root = key.map_or(n, |k| quantize(n, k));
                out(root)?;
                for &interval in intervals {
                    if let Some(key) = transpose(root.key, interval, key) {
                        out(Note { key, ..root })?;
                    }
                }
            }
        }
        Effect::Velocity {
            curve,
            min,
            max,
            random,
            seed,
        } => {
            for (i, &n) in notes.iter().enumerate() {
                let value = curved(n.velocity, curve) + scatter(seed, i, random.into());
                let velocity = value.clamp(min.into(), max.into()) as u8;
                out(Note { velocity, ..n })?;
            }
        }
        Effect::Humanize {
            timing,
            velocity,
            seed,
        } => {
            for (i, &n) in notes.iter().enumerate() {
                let at = n.start + scatter(seed, i * 2, timing);
                let v = i64::from(n.velocity) + scatter(seed, i * 2 + 1, velocity.into());
                out(Note {
                    start: at.clamp(0, length - n.duration),
                    velocity: v.clamp(1, 127) as u8,
                    ..n
                })?;
            }
        }
        Effect::Ratchet {
            ref division,
            count,
            ramp,
        } => {
            let step = ticks(division)?;
            let last = i64::from(count - 1).max(1);
            for &n in notes {
                for i in 0..i64::from(count) {
                    let left = n.duration - step * i;
                    if left <= 0 {
                        break;
                    }
                    let v = i64::from(n.velocity) + i64::from(ramp) * i / last;
                    out(Note {
                        start: n.start + step * i,
                        duration: step.min(left),
                        velocity: v.clamp(1, 127) as u8,
                        ..n
                    })?;
                }
            }
        }
        Effect::Arp {
            mode,
            ref division,
            gate,
            swing,
            octaves,
            seed,
        } => {
            Arp {
                mode,
                step: ticks(division)?,
                gate,
                swing,
                octaves,
                seed,
            }
            .run(notes, out)?;
        }
    }
    Ok(())
}

struct Arp {
    mode: Mode,
    step: i64,
    gate: u8,
    swing: u8,
    octaves: u8,
    seed: u64,
}

impl Arp {
    // A connected group of overlapping notes shares a clock. Restart on a
    // fresh attack after release, even if that gap is shorter than a cell.
    fn run(&self, mut notes: &[Note], out: &mut Output<'_>) -> Result<(), String> {
        let delay = (self.step * i64::from(self.swing) + 50) / 100;
        let mut draw_index = 0;
        let mut active: Vec<Note> = Vec::with_capacity(128);
        let mut pool = Vec::with_capacity(128 * usize::from(self.octaves));
        while let Some(first) = notes.first() {
            let mut end = first.start + first.duration;
            let mut size = 1;
            while let Some(n) = notes.get(size).filter(|n| n.start < end) {
                end = end.max(n.start + n.duration);
                size += 1;
            }
            let (phrase, rest) = notes.split_at(size);
            notes = rest;
            let mut at = first.start;
            let mut pending = phrase.iter().peekable();
            active.clear();
            let mut index = 0usize;
            while at < end {
                let cell = self.step
                    + if index.is_multiple_of(2) {
                        delay
                    } else {
                        -delay
                    };
                let gate = ((cell * i64::from(self.gate) + 50) / 100).max(1);
                // Bound the notes sampled at each grid point, not all attacks
                // between points. A note already released cannot join the pool.
                active.retain(|n| n.start + n.duration > at);
                while let Some(&n) = pending.next_if(|n| n.start <= at) {
                    if n.start + n.duration > at {
                        if active.len() == 128 {
                            return Err("Arp exceeds 128 held notes".into());
                        }
                        active.push(n);
                    }
                }
                pool.clear();
                for octave in 0..self.octaves {
                    for &n in &active {
                        let key = n.key + 12 * octave;
                        if key <= 127 {
                            pool.push(Note {
                                key,
                                start: at,
                                duration: gate.min(n.start + n.duration - at),
                                ..n
                            });
                        }
                    }
                }
                if self.mode == Mode::Chord {
                    for &n in &pool {
                        out(n)?;
                    }
                } else {
                    if self.mode != Mode::AsPlayed {
                        pool.sort_by_key(|n| n.key);
                    }
                    out(pool[self.pick(index, draw_index, pool.len())])?;
                }
                at += cell;
                index += 1;
                draw_index += 1;
            }
        }
        Ok(())
    }

    fn pick(&self, index: usize, draw_index: usize, len: usize) -> usize {
        match self.mode {
            Mode::Down => len - 1 - index % len,
            Mode::UpDown if len > 1 => {
                let span = 2 * (len - 1);
                let i = index % span;
                i.min(span - i)
            }
            Mode::Random => draw(self.seed, draw_index, len),
            _ => index % len,
        }
    }
}
