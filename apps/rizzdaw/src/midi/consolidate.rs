//! Join visible note windows in arrangement order, without quantizing.
use super::{BAR, MAX_BARS, MAX_NOTES, MidiStudio, Pattern};

impl MidiStudio {
    /// Positions and lengths are relative to the consolidated start. Only
    /// the tone affects playback; keep the first roll's grid and scale.
    pub(crate) fn join(
        length: i64,
        windows: impl Iterator<Item = Result<(Self, i64, i64, i64), String>>,
    ) -> Result<Self, String> {
        if !(1..=i64::from(BAR * MAX_BARS)).contains(&length) {
            return Err(format!("Select at most {MAX_BARS} bars of MIDI"));
        }
        let mut joined: Option<Pattern> = None;
        for window in windows {
            let (roll, at, offset, span) = window?;
            let Pattern { notes, .. } = roll.pattern;
            let pattern = joined.get_or_insert_with(|| Pattern {
                notes: Vec::new(),
                bars: (length as u32).div_ceil(BAR),
                ..roll.pattern
            });
            if pattern.tone != roll.pattern.tone {
                return Err("Choose MIDI clips with the same synth tone".into());
            }
            for mut note in notes {
                let start = (i64::from(note.start) - offset).max(0);
                let end = (i64::from(note.start + note.duration) - offset).min(span);
                if start >= end {
                    continue;
                }
                if pattern.notes.len() == MAX_NOTES {
                    return Err(format!("Consolidated MIDI exceeds {MAX_NOTES} notes"));
                }
                note.start = (at + start) as u32;
                note.duration = (end - start) as u32;
                pattern.notes.push(note);
            }
        }
        let mut pattern = joined.ok_or("No MIDI clips selected")?;
        pattern.notes.sort_by_key(|note| note.start);
        Ok(Self {
            pattern,
            ..Self::default()
        })
    }
}
