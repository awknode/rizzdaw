//! Worker-compiled Forge instrument. The host supplies absolute frame positions
//! (including wraps) and retains ownership of the node through retirement.
use rizz_core::{ConstantTempoMap, TimeMap};
use rizz_dsp::{
    forge::{
        Seed,
        env::{Adsr, Env, Envelope, Retrigger},
        filter::{Filter, FilterParams, Mode, Zdf},
        lfo::{Clock, Frame, Lfo, LfoParams, Modulator, Origin, Rate, Shape},
        matrix::{Destination, Matrix, ModMatrix, Route, Source, Sources, TrackInput},
        osc::{Osc, OscParams, Oscillator, Warp},
        params::{ParamId, Taper},
        tables::{CYCLE, TableBank, Tables},
        voice::{self, Fade, Gate, StealFade, VoiceId, VoiceManager, VoiceParams, Voices},
    },
    motion::division::{Division, Feel},
};
use std::{
    array,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

type Stereo = [f32; 2];
const SLOTS: usize = 32;

/// Absolute trimmed half-open frame interval; note_tick is the *original*
/// project tick before trimming. Lanes are zero-based; velocity is MIDI 1–127.
#[derive(Clone, Copy, Debug, Hash)]
pub struct CompiledNote {
    pub start: i64,
    pub off: i64,
    pub note_tick: i64,
    pub lane: u8,
    pub key: u8,
    pub velocity: u8,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    InvalidPatch,
    InvalidNote,
    TooManyNotes,
    OverlappingLane,
    ChaseWindowExceeded,
}

/// Dense node-local IDs: 0/1 cutoff, 2/3 table position, 4/5 oscillator
/// level, 6 glide seconds. The registry adapter resolves these on the worker.
pub const CONTROLS: usize = 7;
pub struct Patch {
    pub voices: VoiceParams,
    pub tables: [Arc<Tables>; 2],
    pub oscillators: [OscParams; 2],
    pub levels: Stereo,
    pub filters: [FilterParams; 2],
    pub parallel: bool,
    pub envelopes: [Adsr; 3],
    pub retrigger: [Retrigger; 3],
    pub lfos: [LfoParams; 4],
    pub global: [bool; 4],
    pub macros: [f32; 8],
    pub routes: [Option<Route>; 16],
}

impl Patch {
    /// Worker-only example: transport triplet moving a resonant low-pass.
    pub fn wobble() -> Self {
        let frames = [
            array::from_fn(|i| 2. * i as f32 / CYCLE as f32 - 1.),
            array::from_fn(|i| (std::f32::consts::TAU * i as f32 / CYCLE as f32).sin()),
        ];
        let table = Tables::build(&frames).expect("finite two-frame bank");
        let osc = OscParams {
            pos: 0.,
            warp: Warp::None,
            amount: 0.,
            unison: 3,
            detune_cents: 15.,
            curve: 1.,
            spread: 0.85,
            blend: 0.6,
            random: 0.4,
        };
        let filter = FilterParams {
            mode: Mode::Low,
            cascade: false,
            cutoff_hz: 800.,
            resonance: 0.5,
            drive_db: 0.,
            vowel: 0.,
            negative_feedback: false,
        };
        let mut routes = [None; 16];
        routes[0] = Some(Route {
            source: Source::Lfo(1),
            via: None,
            dest: ParamId(0),
            depth: 0.32,
        });
        Self {
            voices: VoiceParams {
                mode: voice::Mode::Poly,
                polyphony: 32,
                glide_s: 0.,
                legato_only: true,
                constant_rate: false,
            },
            tables: [table.clone(), table],
            oscillators: [
                osc,
                OscParams {
                    pos: 1.,
                    unison: 1,
                    ..osc
                },
            ],
            levels: [0.75, 0.25],
            filters: [
                filter,
                FilterParams {
                    cutoff_hz: 16000.,
                    resonance: 0.,
                    ..filter
                },
            ],
            parallel: false,
            envelopes: [Adsr {
                attack_s: 0.005,
                decay_s: 0.12,
                sustain: 0.8,
                release_s: 0.2,
                curves: [0.; 3],
            }; 3],
            retrigger: [Retrigger::Restart; 3],
            lfos: array::from_fn(|_| LfoParams {
                shape: Shape::Sine,
                rate: Rate::Sync(Division::new(8, Feel::Triplet).expect("1/8T")),
                fine: 1.,
                phase_deg: 0.,
                origin: Origin::Transport,
                delay_bars: 0.,
                fade_bars: 0.,
                bipolar: true,
                width: 0.5,
                steps: [(0., 0.); 32],
                count: 1,
            }),
            global: [true; 4],
            macros: [0.; 8],
            routes,
        }
    }

    fn bases(&self) -> [f64; CONTROLS] {
        [
            self.filters[0].cutoff_hz,
            self.filters[1].cutoff_hz,
            self.oscillators[0].pos,
            self.oscillators[1].pos,
            self.levels[0],
            self.levels[1],
            self.voices.glide_s,
        ]
        .map(f64::from)
    }
}

struct Slot {
    id: Option<VoiceId>,
    seed: Seed,
    sources: Sources,
    env: [Env; 3],
    osc: [Osc; 2],
    filters: [[Zdf; 2]; 2],
    matrix: [Matrix; CONTROLS],
    values: [f32; CONTROLS],
    fade: Fade,
    last: Stereo,
    released: bool,
}

struct State {
    slots: Box<[Slot]>,
    voices: Voices,
    next: Option<i64>,
    cursor: usize,
    last: Stereo,
    transition: Fade,
    invalid: u64,
}

#[derive(Clone, Copy)]
struct Edge {
    at: i64,
    note: CompiledNote,
    on: bool,
}

pub struct ForgeNode {
    patch: Patch,
    map: ConstantTempoMap,
    targets: [Destination; CONTROLS],
    lanes: [Vec<CompiledNote>; SLOTS],
    edges: Vec<Edge>,
    score_key: u64,
    state: Box<State>,
}

impl ForgeNode {
    /// Compile once off the audio thread. On error use the whole-track backing.
    pub fn prepare(
        map: ConstantTempoMap,
        patch: Patch,
        notes: &[CompiledNote],
    ) -> Result<Self, Error> {
        if notes.len() > 4096 {
            return Err(Error::TooManyNotes);
        }
        let rate = map.sample_rate();
        if !(44100..=192000).contains(&rate) {
            return Err(Error::InvalidPatch);
        }
        let targets = array::from_fn(|i| Destination {
            id: ParamId(i as u16),
            min: if i < 2 { 20. } else { 0. },
            max: match i {
                0 | 1 => 20000.,
                6 => 2.,
                _ => 1.,
            },
            taper: if i < 2 { Taper::Log } else { Taper::Linear },
            ramp_samples: (rate + 100) / 200,
        });
        let valid = |s| match s {
            Source::Lfo(n) => (1..=4).contains(&n),
            Source::Env(n) => (1..=3).contains(&n),
            Source::Macro(n) => (1..=8).contains(&n),
            _ => true,
        };
        if !(1..=32).contains(&patch.voices.polyphony)
            || patch
                .bases()
                .iter()
                .zip(&targets)
                .any(|(base, d)| !(d.min..=d.max).contains(base))
            || patch
                .oscillators
                .iter()
                .any(|o| !(1..=16).contains(&o.unison))
            || patch
                .global
                .iter()
                .zip(&patch.lfos)
                .any(|(&global, lfo)| global && !matches!(lfo.origin, Origin::Transport))
            || patch.routes.iter().flatten().any(|r| {
                usize::from(r.dest.0) >= CONTROLS
                    || !(-1.0..=1.).contains(&r.depth)
                    || !valid(r.source)
                    || !r.via.is_none_or(valid)
            })
        {
            return Err(Error::InvalidPatch);
        }
        let mut lanes: [Vec<CompiledNote>; SLOTS] = array::from_fn(|_| Vec::new());
        let mut edges = Vec::with_capacity(notes.len() * 2);
        for &note in notes {
            let lane = lanes
                .get_mut(usize::from(note.lane))
                .ok_or(Error::InvalidNote)?;
            if note.start < 0
                || note.start >= note.off
                || note.key > 127
                || !(1..=127).contains(&note.velocity)
            {
                return Err(Error::InvalidNote);
            }
            lane.push(note);
            edges.push(Edge {
                at: note.start,
                note,
                on: true,
            });
            edges.push(Edge {
                at: note.off,
                note,
                on: false,
            });
        }
        for lane in &mut lanes {
            lane.sort_unstable_by_key(|n| n.start);
            if lane.windows(2).any(|w| w[0].off > w[1].start) {
                return Err(Error::OverlappingLane);
            }
        }
        let mut key = DefaultHasher::new();
        lanes.hash(&mut key);
        edges.sort_unstable_by_key(|e| (e.at, e.on, e.note.lane));
        let slots = (0..patch.voices.polyphony)
            .map(|_| Slot {
                id: None,
                seed: Seed {
                    note_tick: 0,
                    key: 0,
                },
                sources: Sources::default(),
                env: [Env::default(); 3],
                osc: array::from_fn(|_| Osc::default()),
                filters: array::from_fn(|_| array::from_fn(|_| Zdf::prepare(rate))),
                matrix: array::from_fn(|_| Matrix::default()),
                values: [0.; CONTROLS],
                fade: Fade::default(),
                last: [0.; 2],
                released: false,
            })
            .collect();
        let state = Box::new(State {
            slots,
            voices: Voices::prepare(rate, patch.voices),
            next: None,
            cursor: 0,
            last: [0.; 2],
            transition: Fade::default(),
            invalid: 0,
        });
        Ok(Self {
            patch,
            map,
            targets,
            lanes,
            edges,
            score_key: key.finish(),
            state,
        })
    }

    /// Preflight before replaying the entire graph from origin, never just this node.
    pub fn check_prefix(rate: u32, frames: u64) -> Result<(), Error> {
        if frames > 600 * u64::from(rate) {
            Err(Error::ChaseWindowExceeded)
        } else {
            Ok(())
        }
    }

    /// Base-rate V1–V5 path only. Add any later oversampler/insert latency in the host.
    pub fn latency_frames(&self) -> u32 {
        0
    }
}
