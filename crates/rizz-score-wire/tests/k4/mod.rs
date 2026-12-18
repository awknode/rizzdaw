//! Test-only experiment for CR-draft-T-295. No mutation or publication.
pub(crate) mod raw;
mod tone;

use raw::{Check, get, integer, object, string, token, version};
use rizz_score_wire::{Invalid, elements};

#[derive(Debug, PartialEq, Eq)]
pub enum Status<'a> {
    Opaque(&'a str),
    Checked {
        token: &'a str,
        midi: &'a str,
        tone: &'a str,
        downgrade: bool,
    },
}

// Caller owns actual catalog lookup, Classic restrictions and decoder checks.
// Return Err(Invalid) for invalid combinations, not Unknown.
pub enum Tone {
    Validated,
    Unknown,
}

pub fn outer(bytes: &[u8], resolve: impl FnOnce(&str) -> Check<Tone>) -> Check<Status<'_>> {
    let raw = token(bytes, false)?;
    let fields = object(raw)?;
    match version(&fields)? {
        3.. => return Ok(Status::Opaque(raw)),
        2 if fields.len() == 3 && string(get(&fields, "instrument")?)? == "synth" => (),
        _ => return Err(Invalid),
    }
    validate(raw, get(&fields, "midi")?, resolve)
}

pub fn inner(bytes: &[u8], resolve: impl FnOnce(&str) -> Check<Tone>) -> Check<Status<'_>> {
    let midi = token(bytes, true)?;
    match validate(midi, midi, resolve)? {
        Status::Opaque(_) => Err(Invalid),
        checked => Ok(checked),
    }
}

fn validate<'a>(
    raw: &'a str,
    midi: &'a str,
    resolve: impl FnOnce(&str) -> Check<Tone>,
) -> Check<Status<'a>> {
    let fields = object(midi)?;
    if fields.len() != 7 || version(&fields)? != 2 {
        return Err(Invalid);
    }
    let ticks = integer(get(&fields, "bars")?, 1, 64)? * 3840;
    integer(get(&fields, "root")?, 0, 11)?;
    if !matches!(
        get(&fields, "step")?,
        "960" | "480" | "320" | "240" | "160" | "120"
    ) || !matches!(
        string(get(&fields, "scale")?)?.as_str(),
        "Chromatic" | "Major" | "Minor" | "Dorian" | "Pentatonic"
    ) {
        return Err(Invalid);
    }
    let tone = get(&fields, "tone")?;
    tone::shape(tone)?;
    let mut notes = Vec::new();
    elements(get(&fields, "notes")?, |span| {
        if notes.len() == 4096 {
            return Err(Invalid);
        }
        notes.push(note(span, ticks)?);
        Ok(())
    })?;
    // Only metadata is sorted. Equal starts retain wire order, but neither
    // endpoint of a slide may participate in such a tie.
    notes.sort_by_key(|n| n.start);
    for (i, a) in notes.iter().enumerate().filter(|(_, n)| n.slide) {
        let b = notes.get(i + 1).ok_or(Invalid)?;
        if (i > 0 && notes[i - 1].start == a.start)
            || a.start >= b.start
            || b.start >= a.off
            || notes.get(i + 2).is_some_and(|c| c.start == b.start)
        {
            return Err(Invalid);
        }
    }
    match resolve(tone)? {
        Tone::Unknown => Ok(Status::Opaque(raw)),
        Tone::Validated => Ok(Status::Checked {
            token: raw,
            midi,
            tone,
            downgrade: !notes.iter().any(|n| n.slide || n.curves),
        }),
    }
}

struct Gate {
    start: i32,
    off: i32,
    slide: bool,
    curves: bool,
}

fn note(span: &str, ticks: i32) -> Check<Gate> {
    let mut f = object(span)?;
    let start = integer(get(&f, "start")?, 0, ticks - 1)?;
    let duration = integer(get(&f, "duration")?, 1, ticks - start)?;
    integer(get(&f, "key")?, 0, 127)?;
    integer(get(&f, "velocity")?, 1, 127)?;
    let slide = f.remove("slide");
    if let Some(raw) = slide {
        let s = object(raw)?;
        if s.len() != 1 {
            return Err(Invalid);
        }
        integer(get(&s, "time_ms")?, 1, 2000)?;
    }
    let mut curves = false;
    for (name, unit, min, max) in [
        ("pitch", "cents", -2400, 2400),
        ("pressure", "value", 0, 127),
    ] {
        let Some(raw) = f.remove(name) else { continue };
        let mut previous = -1;
        let mut count = 0;
        elements(raw, |point| {
            if count == 16 {
                return Err(Invalid);
            }
            let p = object(point)?;
            if p.len() != 2 {
                return Err(Invalid);
            }
            previous = integer(get(&p, "tick")?, previous + 1, duration)?;
            integer(get(&p, unit)?, min, max)?;
            count += 1;
            Ok(())
        })?;
        if count == 0 {
            return Err(Invalid);
        }
        curves = true;
    }
    if f.len() != 4 {
        return Err(Invalid);
    }
    Ok(Gate {
        start,
        off: start + duration,
        slide: slide.is_some(),
        curves,
    })
}
