//! Pure offline transformations. Always start from the roll, not the last preview.
use super::{BAR, MAX_NOTES, Note, Pattern, Scale, nearest};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tool {
    Pocket,
    Swing,
    Humanize,
    Timing,
    Velocity,
    Probability,
    Repeats,
    Ghost,
    ScaleFit,
    Chord,
    Inversion,
    Strum,
    Arp,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    All,
    Note,
    Pitch,
    Onset,
    Bar,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Settings {
    pub tool: Tool,
    pub scope: Scope,
    pub anchor: usize,
    pub seed: u16,
    pub chance: u32,
    pub grouped: bool,
    pub count: u32,
    pub gate: u32,
    pub shift: i32,
    pub swing: u32,
    pub strength: u32,
    pub accent: i32,
    pub jitter: u32,
    pub dynamics: u32,
    pub from: u8,
    pub to: u8,
    pub root: u8,
    pub scale: Scale,
    pub seventh: bool,
    pub inversion: u8,
    pub spacing: u32,
    pub down: bool,
    pub step: u32,
    pub ghost_level: u32,
}

impl Settings {
    pub fn new(p: &Pattern, anchor: usize) -> Self {
        Self {
            tool: Tool::Pocket,
            scope: Scope::All,
            anchor,
            seed: 1,
            chance: 70,
            grouped: true,
            count: 2,
            gate: 85,
            shift: 0,
            swing: 60,
            strength: 100,
            accent: 10,
            jitter: 12,
            dynamics: 6,
            from: 64,
            to: 112,
            root: p.root,
            scale: if p.scale == Scale::Chromatic {
                Scale::Major
            } else {
                p.scale
            },
            seventh: false,
            inversion: 0,
            spacing: 24,
            down: false,
            step: p.step,
            ghost_level: 30,
        }
    }

    fn targets(self, i: usize, note: Note, anchor: Note) -> bool {
        match self.scope {
            Scope::All => true,
            Scope::Note => i == self.anchor,
            Scope::Pitch => note.key == anchor.key,
            Scope::Onset => note.start == anchor.start,
            Scope::Bar => note.start / BAR == anchor.start / BAR,
        }
    }

    pub fn apply(self, source: &Pattern) -> Result<Pattern, &'static str> {
        use Tool::*;
        let &anchor = source
            .notes
            .get(self.anchor)
            .ok_or("Choose an existing note")?;
        let mut out = source.clone();
        out.notes.clear();
        if matches!(self.tool, Chord | ScaleFit) {
            out.root = self.root;
            out.scale = self.scale;
        }
        let keys: Vec<_> = (0..128u8).filter(|&k| out.in_scale(k)).collect();
        let mut groups: BTreeMap<u32, Vec<Note>> = BTreeMap::new();
        let mut pickups = Vec::new();
        let mut first = u32::MAX;
        let mut last = 0;
        for (i, &n) in source.notes.iter().enumerate() {
            if self.targets(i, n, anchor) {
                first = first.min(n.start);
                last = last.max(n.start);
                if matches!(self.tool, Strum | Arp | Inversion) {
                    groups.entry(n.start).or_default().push(n);
                }
            }
        }
        let length = source.bars * BAR;
        for (i, &note) in source.notes.iter().enumerate() {
            let mut n = note;
            if !self.targets(i, n, anchor) {
                push(&mut out, n)?;
                continue;
            }
            let onset = n.start;
            let random = |salt| {
                draw(
                    self.seed,
                    onset,
                    if self.grouped { 0 } else { i as u32 },
                    salt,
                )
            };
            match self.tool {
                Strum | Arp | Inversion => continue,
                Probability if random(0) % 100 >= self.chance => continue,
                Probability => (),
                Timing => {
                    n.start = n.start.saturating_add_signed(self.shift).min(length - 1);
                    n.duration = gate(n.duration, self.gate).min(length - n.start);
                }
                Swing | Humanize | Pocket => {
                    if self.tool != Humanize {
                        let tick = nearest(onset, self.step).min(length - self.step);
                        let offbeat = (tick / self.step) % 2 == 1;
                        let delay = if offbeat {
                            (self.swing * 2 - 100) * self.step / 100
                        } else {
                            0
                        };
                        n.start =
                            (onset * (100 - self.strength) + (tick + delay) * self.strength + 50)
                                / 100;
                        if self.tool == Pocket && tick.is_multiple_of(960) {
                            n.velocity = level(n.velocity as i32 + self.accent);
                        }
                    }
                    if self.tool != Swing {
                        let offset = bipolar(random(1), self.jitter);
                        n.start = n.start.saturating_add_signed(offset).min(length - 1);
                        let drift = bipolar(draw(self.seed, onset, i as u32, 2), self.dynamics);
                        n.velocity = level(n.velocity as i32 + drift);
                    }
                    n.duration = n.duration.min(length - n.start);
                }
                Velocity => {
                    let span = (last - first).max(1);
                    let t = onset - first;
                    n.velocity = ((self.from as u32 * (span - t) + self.to as u32 * t + span / 2)
                        / span) as u8;
                }
                Repeats => {
                    if n.duration < self.count {
                        return Err("Fewer ticks than repeats · reduce hits");
                    }
                    for hit in 0..self.count {
                        let at = hit * n.duration / self.count;
                        let next = (hit + 1) * n.duration / self.count;
                        push(
                            &mut out,
                            Note {
                                start: onset + at,
                                duration: gate(next - at, self.gate),
                                ..n
                            },
                        )?;
                    }
                    continue;
                }
                Ghost => {
                    if let Some(start) = onset.checked_sub(self.step) {
                        let duration = self.step / 2;
                        pickups.push(Note {
                            start,
                            duration,
                            velocity: level((n.velocity as u32 * self.ghost_level / 100) as i32),
                            ..n
                        });
                    }
                }
                ScaleFit | Chord => {
                    let degree = keys
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, k)| k.abs_diff(n.key))
                        .map(|(d, _)| d)
                        .ok_or("Choose a scale")?;
                    let voices = if self.tool == ScaleFit {
                        1
                    } else if self.seventh {
                        4
                    } else {
                        3
                    };
                    for voice in 0..voices {
                        let key = *keys.get(degree + voice * 2).ok_or(PITCH_ERROR)?;
                        let key = if self.tool == Chord && voice < self.inversion as usize {
                            octave(key, false)?
                        } else {
                            key
                        };
                        push(&mut out, Note { key, ..n })?;
                    }
                    continue;
                }
            }
            push(&mut out, n)?;
        }
        if !pickups.is_empty() {
            // Sweep the original notes once. Include unselected voices and
            // already placed pickups when testing for free space on a key.
            let mut sorted = source.notes.clone();
            sorted.sort_by_key(|n| n.start);
            pickups.sort_by_key(|n| n.start);
            let mut busy_until = [0; 128];
            let mut originals = sorted.into_iter().peekable();
            for n in pickups {
                let end = n.start + n.duration;
                while let Some(other) = originals.next_if(|other| other.start < end) {
                    let busy = &mut busy_until[other.key as usize];
                    *busy = (*busy).max(other.start + other.duration);
                }
                if busy_until[n.key as usize] <= n.start {
                    push(&mut out, n)?;
                    busy_until[n.key as usize] = end;
                }
            }
        }
        if !groups.is_empty() {
            if groups.values().all(|notes| notes.len() < 2) {
                return Err("Choose a group with at least two notes starting together");
            }
            for (_, group) in groups {
                self.voice(group, &mut out)?;
            }
        }
        if out.notes.is_empty() {
            return Err("No notes left · raise probability or change seed");
        }
        if !out.valid() {
            return Err("Edit exceeds pattern bounds");
        }
        Ok(out)
    }

    fn voice(self, mut group: Vec<Note>, out: &mut Pattern) -> Result<(), &'static str> {
        if group.len() == 1 {
            return push(out, group[0]);
        }
        group.sort_by_key(|n| n.key);
        if self.down {
            group.reverse();
        }
        if self.tool == Tool::Arp {
            let start = group[0].start;
            let span = group.iter().map(|n| n.duration).max().unwrap_or(1);
            for (i, offset) in (0..span).step_by(self.step as usize).enumerate() {
                push(
                    out,
                    Note {
                        start: start + offset,
                        duration: gate(self.step.min(span - offset), self.gate),
                        ..group[i % group.len()]
                    },
                )?;
            }
            return Ok(());
        }
        for (i, mut note) in group.into_iter().enumerate() {
            if self.tool == Tool::Strum {
                let delta = i as u32 * self.spacing;
                if delta >= note.duration {
                    return Err("Strum longer than a note · reduce spacing");
                }
                note.start += delta;
                note.duration -= delta;
            } else if i == 0 {
                note.key = octave(note.key, self.down)?;
            }
            push(out, note)?;
        }
        Ok(())
    }
}

const PITCH_ERROR: &str = "Voicing outside MIDI range · transpose first";

fn octave(key: u8, down: bool) -> Result<u8, &'static str> {
    key.checked_add_signed(if down { -12 } else { 12 })
        .filter(|k| *k < 128)
        .ok_or(PITCH_ERROR)
}

fn push(out: &mut Pattern, note: Note) -> Result<(), &'static str> {
    if out.notes.len() >= MAX_NOTES {
        return Err("Edit exceeds 4096 notes · narrow scope");
    }
    out.notes.push(note);
    Ok(())
}

fn gate(duration: u32, percent: u32) -> u32 {
    ((duration * percent + 50) / 100).max(1)
}
fn level(v: i32) -> u8 {
    v.clamp(1, 127) as u8
}
fn bipolar(value: u32, limit: u32) -> i32 {
    (value % (2 * limit + 1)) as i32 - limit as i32
}

// Fixed integer mixer, independent of process hash keys, frame rate and platform.
fn draw(seed: u16, onset: u32, index: u32, salt: u32) -> u32 {
    let mut x = ((seed as u32) << 16 | onset)
        ^ index.wrapping_mul(0x9e37_79b9)
        ^ salt.wrapping_mul(0x85eb_ca6b);
    x = (x ^ (x >> 16)).wrapping_mul(0x7feb_352d);
    x = (x ^ (x >> 15)).wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}
