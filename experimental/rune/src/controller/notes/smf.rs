//! Note-only interchange, matching apps/rizzdaw/src/midi/smf.rs. Use the
//! shipping midly codec directly; the app's dialog and draft are GUI-owned.
use super::{BAR, DocumentController, Grid, Note};
use anyhow::{Context, Result, ensure};
use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};
use rizz_core::{Clip, ClipId, PPQ};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;

const LIMIT: u64 = 2 << 20;

fn check_extension(path: &Path) -> Result<()> {
    ensure!(
        path.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("mid") || s.eq_ignore_ascii_case("midi")),
        "Choose a .mid or .midi file"
    );
    Ok(())
}

pub(super) fn load(path: &Path) -> Result<(i64, Vec<Note>)> {
    check_extension(path)?;
    ensure!(path.is_file(), "Choose a regular MIDI file");
    let file = File::open(path)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= LIMIT,
        "MIDI file exceeds 2 MiB"
    );
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 == meta.len(),
        "MIDI file changed during import"
    );
    decode(&bytes)
}

// Stream events from the same bounded snapshot. Never reserve from a file's
// chunk length or event count. Match note offs FIFO per track, channel and key.
fn decode(bytes: &[u8]) -> Result<(i64, Vec<Note>)> {
    let (header, tracks) = midly::parse(bytes).context("Invalid MIDI header")?;
    let Timing::Metrical(ppq) = header.timing else {
        anyhow::bail!("Timecode MIDI is not metrical");
    };
    let ppq = i64::from(ppq.as_int());
    let expected = tracks.size_hint().0;
    ensure!(
        ppq > 0
            && header.format != Format::Sequential
            && (header.format != Format::SingleTrack || expected == 1),
        "Use type 0/1 MIDI with nonzero PPQ"
    );
    let mut count = 0;
    let mut length = 0;
    let mut starts = 0;
    let mut notes = Vec::new();
    for track in tracks {
        count += 1;
        let mut pending = HashMap::<_, VecDeque<_>>::new();
        let mut absolute = 0;
        let mut ended = false;
        for event in track? {
            ensure!(!ended, "Unexpected data after MIDI track end");
            let event = event?;
            absolute += i64::from(event.delta.as_int());
            let tick = (absolute * PPQ + ppq / 2) / ppq;
            ensure!(tick <= BAR * 16, "Import up to 16 bars");
            length = length.max(tick);
            let TrackEventKind::Midi { channel, message } = event.kind else {
                ended = event.kind == TrackEventKind::Meta(MetaMessage::EndOfTrack);
                continue;
            };
            match message {
                MidiMessage::NoteOn { key, vel } if vel.as_int() != 0 => {
                    starts += 1;
                    ensure!(starts <= 4096, "Import up to 4096 notes");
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
        ensure!(
            ended && starts == notes.len(),
            "Incomplete MIDI track or unclosed notes"
        );
    }
    ensure!(expected == count, "Incorrect MIDI track count");
    ensure!(
        !notes.is_empty() && length <= BAR * 16,
        "No usable MIDI phrase"
    );
    notes.sort_by_key(|n| n.start);
    Ok(((length + BAR - 1) / BAR, notes))
}

fn encode(mut grid: Grid, bpm: f64) -> Result<Vec<u8>> {
    ensure!(!grid.notes.is_empty(), "Add notes before exporting MIDI");
    let tempo = (60_000_000. / bpm).round() as u32;
    let mut events = vec![(0, TrackEventKind::Meta(MetaMessage::Tempo(tempo.into())))];
    // Separate overlapping unisons, skipping the percussion channel.
    let mut free_at = [[0; 16]; 128];
    grid.notes.sort_by_key(|n| n.start);
    for n in &grid.notes {
        let end = n.start + n.duration;
        let (ch, until) = free_at[n.key as usize]
            .iter_mut()
            .enumerate()
            .find(|(i, t)| *i != 9 && **t <= n.start)
            .context("Over 15 simultaneous unisons")?;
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
        grid.bars * BAR,
        TrackEventKind::Meta(MetaMessage::EndOfTrack),
    ));
    events.sort_by_key(|event| event.0);
    let mut smf = Smf::new(Header::new(
        Format::SingleTrack,
        Timing::Metrical((PPQ as u16).into()),
    ));
    let mut prev = 0;
    smf.tracks.push(
        events
            .into_iter()
            .map(|(tick, kind)| {
                let delta = ((tick - prev) as u32).into();
                prev = tick;
                TrackEvent { delta, kind }
            })
            .collect(),
    );
    let mut bytes = vec![];
    smf.write_std(&mut bytes)?;
    let (bars, mut back) = decode(&bytes)?;
    let order = |n: &Note| (n.start, n.key, n.duration, n.velocity);
    back.sort_unstable_by_key(order);
    grid.notes.sort_unstable_by_key(order);
    ensure!(
        bars == grid.bars && back == grid.notes,
        "MIDI verification failed"
    );
    Ok(bytes)
}

impl DocumentController {
    pub fn export_midi(&self, source: &Arc<Clip>, path: &Path) -> Result<()> {
        check_extension(path)?;
        ensure!(
            self.project()
                .tracks()
                .iter()
                .any(|t| t.clip(source.id()).is_some_and(|c| Arc::ptr_eq(c, source))),
            "MIDI clip changed · select again"
        );
        let bytes = encode(Self::midi_grid(source)?, self.project().tempo().get())?;
        let staging = path.with_file_name(format!(".midi-{}.tmp", ClipId::new()));
        let mut file = File::create_new(&staging)?;
        let result = (|| {
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::hard_link(&staging, path)
                .context("Choose a new MIDI filename on a volume supporting hard links")
        })();
        let _ = fs::remove_file(staging);
        result
    }
}
