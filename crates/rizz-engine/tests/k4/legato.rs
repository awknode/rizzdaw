//! CR-draft-T-295: isolated legato chains at the engine boundary. This
//! oracle evaluates transitions without admitting v2 in the live node.
use super::{common::assert_no_alloc, k4, resolve};
use rizz_core::{ConstantTempoMap, TempoBpm, Ticks, TimeMap};
use rizz_dsp::forge::{
    Seed,
    matrix::{Source, Sources},
    voice::{Gate, Mode, VoiceManager, VoiceParams, Voices},
};
use serde_json::{Value, json};

#[path = "legato/playback.rs"]
mod playback;

const FIXTURE: &[u8] = include_bytes!("../../../../docs/schema/pattern-v2-slide.json");

// Compile knot coordinates in units of 1/duration frames. Never round two
// different points to the same frame, even for a short emitted gate.
struct Curve(Vec<(i64, f64)>);
impl Curve {
    fn prepare(points: &Value, unit: &str, frames: i64) -> Self {
        let mut knots = Vec::new();
        if let Some(points) = points.as_array() {
            for p in points {
                knots.push((
                    p["tick"].as_i64().unwrap() * frames,
                    p[unit].as_f64().unwrap(),
                ));
            }
        }
        Self(knots)
    }

    fn at(&self, position: i64) -> f64 {
        let Some(&(mut left, mut value)) = self.0.first() else {
            return 0.;
        };
        if position <= left {
            return value;
        }
        for &(right, end) in self.0.iter().skip(1) {
            if position == right {
                return end;
            }
            if position < right {
                return value + (end - value) * (position - left) as f64 / (right - left) as f64;
            }
            (left, value) = (right, end);
        }
        value
    }
}

struct Row {
    ordinal: usize,
    on: i64,
    off: i64,
    ticks: i64,
    from: f64,
    target: u8,
    frames: i64,
    pitch: Curve,
    pressure: Curve,
}

#[derive(Debug, PartialEq)]
struct Reading {
    ordinal: usize,
    base: f64,
    cents: f64,
    pressure: f64,
}

impl Reading {
    fn apply(&self, sources: &mut Sources) -> f64 {
        sources.bend = (self.cents / 2400.) as f32;
        sources.pressure = (self.pressure / 127.) as f32;
        self.base + self.cents / 100.
    }
}

impl Row {
    fn base(&self, elapsed: i64) -> f64 {
        let to = f64::from(self.target);
        if elapsed >= self.frames {
            to
        } else {
            self.from + (to - self.from) * elapsed as f64 / self.frames as f64
        }
    }
}

struct Chain(Vec<Row>);
impl Chain {
    // One isolated clip at project tick zero. Entire chain must be explicit
    // and end without returning to an older held note. The wire validation
    // bounds tick counts by 245760 and each curve by 16 points. At the
    // maximum rate and minimum tempo their frame products fit in i64.
    fn prepare(bytes: &[u8], rate: u32, trim: i64, mode: Mode) -> Option<Self> {
        if !matches!(mode, Mode::Legato)
            || !(44100..=192000).contains(&rate)
            || !(0..=i64::from(rate) * 3600).contains(&trim)
        {
            return None;
        }
        let k4::Status::Checked {
            midi,
            downgrade: false,
            ..
        } = k4::outer(bytes, resolve).ok()?
        else {
            return None;
        };
        let value: Value = serde_json::from_str(midi).ok()?;
        let mut notes: Vec<_> = value["notes"].as_array()?.iter().enumerate().collect();
        notes.sort_by_key(|(_, note)| note["start"].as_i64());
        if notes.len() < 2 {
            return None;
        }
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, rate).ok()?;
        let at = |tick| map.ticks_to_samples(Ticks(tick)).get() - trim;
        let mut rows: Vec<Row> = Vec::with_capacity(notes.len());
        let mut next_ms = None;
        for (ordinal, note) in notes {
            let tick = note["start"].as_i64()?;
            let ticks = note["duration"].as_i64()?;
            let target = u8::try_from(note["key"].as_u64()?).ok()?;
            let (on, off) = (at(tick), at(tick + ticks));
            if off <= on {
                return None;
            }
            let (from, frames) = match rows.last() {
                None => (f64::from(target), 0),
                Some(prev) if prev.on < on && on < prev.off => {
                    // Evaluate once on the worker. A bend never changes the
                    // base of the next glide, even if it is interrupted.
                    (
                        prev.base(on - prev.on),
                        (i64::from(rate) * next_ms? + 500) / 1000,
                    )
                }
                Some(_) => return None,
            };
            next_ms = note["slide"]["time_ms"].as_i64();
            rows.push(Row {
                ordinal,
                on,
                off,
                ticks,
                from,
                target,
                frames,
                pitch: Curve::prepare(&note["pitch"], "cents", off - on),
                pressure: Curve::prepare(&note["pressure"], "value", off - on),
            });
        }
        let end = rows.last()?.off;
        if rows.iter().any(|r| r.off > end) {
            return None;
        }
        Some(Self(rows))
    }

    fn at(&self, sample: i64) -> Option<Reading> {
        let i = self.0.partition_point(|row| row.on <= sample);
        let row = self.0.get(i.checked_sub(1)?)?;
        if sample >= row.off || sample < 0 {
            return None;
        }
        let elapsed = sample - row.on;
        let position = elapsed * row.ticks;
        Some(Reading {
            ordinal: row.ordinal,
            base: row.base(elapsed),
            cents: row.pitch.at(position),
            pressure: row.pressure.at(position),
        })
    }
}

#[test]
fn real_legato_retarget_and_uncut_slide_clock_agree_on_the_owner() {
    let chain = Chain::prepare(FIXTURE, 48000, 0, Mode::Legato).unwrap();
    let trimmed = Chain::prepare(FIXTURE, 48000, 31200, Mode::Legato).unwrap();
    assert_eq!((trimmed.0[0].off, trimmed.0[1].on), (-1200, -7200));
    let mut voices = Voices::prepare(
        48000,
        VoiceParams {
            mode: Mode::Legato,
            polyphony: 1,
            glide_s: 0.2,
            legato_only: true,
            constant_rate: true,
        },
    );
    let mut sources = Sources::default();
    assert_no_alloc(|| {
        let Gate::Start { id, .. } = voices.on(
            0,
            Seed {
                note_tick: 0,
                key: 24,
            },
            110. / 127.,
        ) else {
            panic!()
        };
        voices.advance(|_, pitch, _| assert_eq!(pitch, 24.));
        let Gate::Retarget {
            id: next,
            note,
            retrigger: false,
        } = voices.on(
            1,
            Seed {
                note_tick: 960,
                key: 31,
            },
            100. / 127.,
        )
        else {
            panic!()
        };
        // A legato retarget keeps the voice generation. An ID alone cannot
        // select the new curves. The normal V5 ramp also advances first.
        assert_eq!(id, next);
        assert_eq!(note.lane, 1);
        let mut previous = 0.;
        voices.advance(|_, pitch, _| previous = pitch);
        assert!(previous > 24.);
        assert_eq!(voices.off(0), Gate::None);
        for (sample, base) in [
            (31200, 29.25),
            (24000, 24.),
            (33600, 31.),
            (28800, 27.5),
            (24001, 24. + 7. / 9600.),
        ] {
            let value = chain.at(sample).unwrap();
            assert_eq!(value.ordinal, 1);
            assert_eq!(value.base, base);
        }
        for s in 0..=40800 {
            assert_eq!(trimmed.at(s), chain.at(s + 31200));
        }
        assert_eq!(chain.at(72000), None);
        assert_eq!(chain.at(36000).unwrap().pressure, 112.);
        assert_eq!(chain.at(54000).unwrap().apply(&mut sources), 30.75);
        assert_eq!(sources.read(Source::Bend), -25. / 2400.);
        assert_eq!(sources.read(Source::Pressure), 56. / 127.);
        assert_eq!(chain.at(1).unwrap().apply(&mut sources), 24.);
        assert_eq!(sources.read(Source::Bend), 0.);
        assert_eq!(sources.read(Source::Pressure), 0.);
    });
}

#[test]
fn interrupted_slide_keeps_the_base_without_carrying_the_bend() {
    let mut doc: Value = serde_json::from_slice(FIXTURE).unwrap();
    let notes = doc["midi"]["notes"].as_array_mut().unwrap();
    notes[1]["pitch"] = json!([{"tick":0,"cents":200}]);
    notes[1]["slide"] = json!({"time_ms":200});
    notes.insert(
        0,
        json!({"start":1248,"duration":2100,"key":36,"velocity":100}),
    );
    let bytes = serde_json::to_vec(&doc).unwrap();
    let chain = Chain::prepare(&bytes, 48000, 0, Mode::Legato).unwrap();
    let mut sources = Sources::default();
    assert_no_alloc(|| {
        let before = chain.at(31199).unwrap();
        assert_eq!(before.ordinal, 2);
        assert!(before.apply(&mut sources) > 31.);
        assert!(sources.read(Source::Pressure) > 0.);
        let switched = chain.at(31200).unwrap();
        assert_eq!(switched.ordinal, 0);
        assert_eq!(switched.apply(&mut sources), 29.25);
        assert_eq!(sources.read(Source::Bend), 0.);
        assert_eq!(sources.read(Source::Pressure), 0.);
        assert_eq!(chain.at(36000).unwrap().base, 32.625);
        assert_eq!(chain.at(40800).unwrap().base, 36.);
    });
}

#[test]
fn half_frame_duration_and_incompatible_histories() {
    let mut doc: Value = serde_json::from_slice(FIXTURE).unwrap();
    doc["midi"]["notes"][0]["slide"]["time_ms"] = json!(5);
    let bytes = serde_json::to_vec(&doc).unwrap();
    let chain = Chain::prepare(&bytes, 44100, 0, Mode::Legato).unwrap();
    assert_eq!(chain.0[1].frames, 221);
    assert!(chain.at(22270).unwrap().base < 31.);
    assert_eq!(chain.at(22271).unwrap().base, 31.);
    let short = Curve::prepare(&doc["midi"]["notes"][1]["pressure"], "value", 7);
    assert_eq!(short.at(1920), 64.);
    for mode in [Mode::Mono, Mode::Poly] {
        assert!(Chain::prepare(FIXTURE, 48000, 0, mode).is_none());
    }
    doc["midi"]["notes"][1]["duration"] = json!(120);
    doc["midi"]["notes"][1]
        .as_object_mut()
        .unwrap()
        .retain(|key, _| !matches!(key.as_str(), "pitch" | "pressure"));
    let bytes = serde_json::to_vec(&doc).unwrap();
    // Valid on the wire, but the final off would return to the held A.
    assert!(matches!(
        k4::outer(&bytes, resolve),
        Ok(k4::Status::Checked { .. })
    ));
    assert!(Chain::prepare(&bytes, 48000, 0, Mode::Legato).is_none());
}
