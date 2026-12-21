//! Note-only SMF interchange. Metrical tracks share a beat axis; tempo belongs to the host.
use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    io::Read,
};

use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};
use rizz_core::PPQ;

use super::{BAR, MAX_BARS, MAX_NOTES, MidiStudio, Note, Pattern};

const MAX_BYTES: u64 = 2 * 1024 * 1024;

fn dialog() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("MIDI", &["mid", "midi"])
}

impl MidiStudio {
    pub(super) fn import(&mut self) -> Result<(), String> {
        let Some(path) = dialog().pick_file() else {
            return Ok(());
        };
        self.import_path(&path)
    }

    pub(crate) fn import_path(&mut self, path: &std::path::Path) -> Result<(), String> {
        let mut bytes = vec![];
        File::open(path)
            .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())?;
        let (bars, notes) = decode(&bytes)?;
        self.pattern.bars = bars;
        self.pattern.notes = notes;
        self.focus_notes();
        self.message = format!(
            "Imported {} notes at project tempo",
            self.pattern.notes.len()
        );
        Ok(())
    }

    pub(super) fn export(&mut self, bpm: f64) -> Result<(), String> {
        let bytes = encode(&self.pattern, bpm)?;
        if let Some(path) = dialog().set_file_name("Pattern.mid").save_file() {
            std::fs::write(path, bytes).map_err(|e| e.to_string())?;
            self.message = "Saved MIDI file".into();
        }
        Ok(())
    }
}

fn decode(bytes: &[u8]) -> Result<(u32, Vec<Note>), String> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err("MIDI file exceeds 2 MiB".into());
    }
    let (header, tracks) = midly::parse(bytes).map_err(|e| e.to_string())?;
    let Timing::Metrical(ppq) = header.timing else {
        return Err("Timecode MIDI is not metrical".into());
    };
    let ppq = u64::from(ppq.as_int());
    if ppq == 0 || header.format == Format::Sequential {
        return Err("Use a type 0/1 file with nonzero PPQ".into());
    }
    let mut notes = vec![];
    let mut length = 0;
    let mut starts = 0;
    for track in tracks {
        let mut pending = HashMap::<_, VecDeque<_>>::new();
        let mut absolute = 0u64;
        let mut ended = false;
        for event in track.map_err(|e| e.to_string())? {
            let event = event.map_err(|e| e.to_string())?;
            absolute += u64::from(event.delta.as_int());
            let tick = (absolute * PPQ as u64 + ppq / 2) / ppq;
            if tick > u64::from(BAR * MAX_BARS) {
                return Err(format!("Import a phrase of up to {MAX_BARS} bars"));
            }
            let tick = tick as u32;
            length = length.max(tick);
            let TrackEventKind::Midi { channel, message } = event.kind else {
                if event.kind == TrackEventKind::Meta(MetaMessage::EndOfTrack) {
                    ended = true;
                    break;
                }
                continue;
            };
            match message {
                MidiMessage::NoteOn { key, vel } if vel.as_int() > 0 => {
                    starts += 1;
                    if starts > MAX_NOTES {
                        return Err("MIDI file exceeds 4096 notes".into());
                    }
                    pending
                        .entry((channel, key))
                        .or_default()
                        .push_back((tick, vel.as_int()));
                }
                MidiMessage::NoteOff { key, .. } | MidiMessage::NoteOn { key, .. } => {
                    if let Some((start, velocity)) = pending
                        .get_mut(&(channel, key))
                        .and_then(VecDeque::pop_front)
                    {
                        let duration = (tick - start).max(1);
                        length = length.max(start + duration);
                        notes.push(Note {
                            start,
                            duration,
                            key: key.as_int(),
                            velocity,
                        });
                    }
                }
                _ => {}
            }
        }
        if !ended || starts != notes.len() {
            return Err("Incomplete MIDI track or unclosed notes".into());
        }
    }
    if notes.is_empty() || length > MAX_BARS * BAR {
        return Err("No usable note phrase".into());
    }
    notes.sort_by_key(|n| n.start);
    Ok((length.div_ceil(BAR), notes))
}

fn encode(pattern: &Pattern, bpm: f64) -> Result<Vec<u8>, String> {
    rizz_core::TempoBpm::new(bpm).map_err(|e| e.to_string())?;
    let tempo = (60_000_000. / bpm).round() as u32;
    let mut events = vec![(0, TrackEventKind::Meta(MetaMessage::Tempo(tempo.into())))];
    // Give overlapping unisons separate channels so nested gates survive import.
    let mut free_at = [[0; 16]; 128];
    let mut notes = pattern.notes.clone();
    notes.sort_by_key(|n| n.start);
    for n in notes {
        let end = n.start + n.duration;
        let (ch, until) = free_at[n.key as usize]
            .iter_mut()
            .enumerate()
            .find(|(i, t)| *i != 9 && **t <= n.start)
            .ok_or("Over 15 simultaneous unisons")?;
        *until = end;
        let midi = |message| TrackEventKind::Midi {
            channel: (ch as u8).into(),
            message,
        };
        let key = n.key.into();
        events.push((
            n.start,
            midi(MidiMessage::NoteOn {
                key,
                vel: n.velocity.into(),
            }),
        ));
        events.push((end, midi(MidiMessage::NoteOff { key, vel: 0.into() })));
    }
    events.push((
        pattern.bars * BAR,
        TrackEventKind::Meta(MetaMessage::EndOfTrack),
    ));
    events.sort_by_key(|e| e.0);
    let mut prev = 0;
    let track = events
        .into_iter()
        .map(|(t, kind)| {
            let delta = (t - prev).into();
            prev = t;
            TrackEvent { delta, kind }
        })
        .collect();
    let mut smf = Smf::new(Header::new(
        Format::SingleTrack,
        Timing::Metrical((PPQ as u16).into()),
    ));
    smf.tracks.push(track);
    let mut bytes = vec![];
    smf.write_std(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_480_ppq_fixture_running_status_and_zero_off() {
        let raw = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk\0\0\0\x0d\x81\x70\x92\x40\x60\x83\x60\x40\0\0\xff\x2f\0";
        assert_eq!(
            decode(raw).unwrap(),
            (
                1,
                vec![Note {
                    start: 480,
                    duration: 960,
                    key: 64,
                    velocity: 96
                }]
            )
        );
        assert!(decode(&raw[..raw.len() - 4]).is_err());
        assert!(decode(&[]).is_err());
    }

    #[test]
    fn nested_unisons_and_empty_tail_survive_export() {
        let p = Pattern {
            bars: 4,
            notes: vec![
                Note {
                    start: 120,
                    duration: 1440,
                    key: 71,
                    velocity: 101,
                },
                Note {
                    start: 720,
                    duration: 120,
                    key: 71,
                    velocity: 50,
                },
            ],
            ..Pattern::default()
        };
        let data = encode(&p, 120.).unwrap();
        assert_eq!(&data[12..14], &[3, 192]);
        assert_eq!(&data[22..29], &[0, 255, 81, 3, 7, 161, 32]);
        assert_eq!(decode(&data).unwrap(), (4, p.notes));
    }
}
