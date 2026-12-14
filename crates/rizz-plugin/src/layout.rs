//! Inactive/main-thread policy for stereo hosting. Retain the original port
//! order even when presenting only the mains to the mixer. No native pointers,
//! cache schema, activation side effects or plugin-sized allocations here.

pub const MAX_PORTS: usize = 32;
pub const MAX_CHANNELS_PER_PORT: i64 = 64;
pub const MAX_CHANNELS_PER_DIRECTION: usize = 128;
pub const MAX_DIRECTION_SAMPLES: usize = 524_288;
pub const MAX_TOTAL_SAMPLES: usize = 786_432;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Direction {
    Input,
    Output,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    Main,
    Auxiliary,
    /// Adapter knows that silent/disconnected operation would not be safe.
    RequiredExtra,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Port {
    /// None for a format with no stable port identifier.
    pub id: Option<u32>,
    pub role: Role,
    /// Widen the native signed or unsigned count before calling the policy.
    pub channels: i64,
    pub default_active: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Precision {
    F32,
    F32AndF64,
    F64Only,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Effect,
    Instrument,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Policy {
    Strict,
    /// Still requires full tables (CLAP also requires neutral buffers).
    Deactivate,
    /// Only when the adapter supports keeping unused ports active.
    Neutral,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Disposition {
    Main,
    Deactivate,
    Silence,
    Discard,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unsupported {
    Count(Direction, i64),
    Width(Direction, u32, i64),
    InvalidId(Direction, u32),
    DirectionChannels(Direction),
    Precision,
    MissingMain(Direction),
    MultipleMains(Direction),
    MisplacedMain(Direction),
    NotStereo(Direction),
    InstrumentMainInput,
    MissingNotes,
    Extra(Direction, u32),
    InvalidBlock,
    DirectionSamples(Direction),
    TotalSamples,
}

/// Keep native probe failures distinct, including which query failed.
#[derive(Debug, Eq, PartialEq)]
pub enum CaptureError<E> {
    Probe(Direction, u32, E),
    Unsupported(Unsupported),
}

/// Also apply before enumerating event buses or preparing arrangements.
pub fn checked_count(direction: Direction, count: i64) -> Result<usize, Unsupported> {
    if !(0..=MAX_PORTS as i64).contains(&count) {
        return Err(Unsupported::Count(direction, count));
    }
    Ok(count as usize)
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Ports {
    ports: [Port; MAX_PORTS],
    count: usize,
    channels: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Inventory {
    inputs: Ports,
    outputs: Ports,
    /// True only for a verified, usable native note input at physical index 0.
    notes: bool,
    precision: Precision,
}

impl Inventory {
    pub fn notes(&self) -> bool {
        self.notes
    }

    pub fn precision(&self) -> Precision {
        self.precision
    }

    /// Call again after state restore, list changes and negotiation (even if
    /// declined). Adapters verify native type, stereo arrangement and flags.
    pub fn capture<E>(
        inputs: i64,
        outputs: i64,
        notes: bool,
        precision: Precision,
        mut get: impl FnMut(Direction, u32) -> Result<Port, E>,
    ) -> Result<Self, CaptureError<E>> {
        use CaptureError::{Probe, Unsupported as Reject};
        let ins = checked_count(Direction::Input, inputs).map_err(Reject)?;
        let outs = checked_count(Direction::Output, outputs).map_err(Reject)?;
        if precision == Precision::F64Only {
            return Err(Reject(Unsupported::Precision));
        }
        let mut collect = |dir, count| {
            const EMPTY: Port = Port {
                id: None,
                role: Role::Auxiliary,
                channels: 0,
                default_active: false,
            };
            let mut ports = [EMPTY; MAX_PORTS];
            let mut channels = 0;
            for i in 0..count {
                let index = i as u32;
                let port = get(dir, index).map_err(|e| Probe(dir, index, e))?;
                if !(1..=MAX_CHANNELS_PER_PORT).contains(&port.channels) {
                    return Err(Reject(Unsupported::Width(dir, index, port.channels)));
                }
                if let Some(id) = port.id
                    && (id == u32::MAX || ports[..i].iter().any(|p| p.id == Some(id)))
                {
                    return Err(Reject(Unsupported::InvalidId(dir, index)));
                }
                // At most 32 * 64, including unused ports.
                channels += port.channels as usize;
                if channels > MAX_CHANNELS_PER_DIRECTION {
                    return Err(Reject(Unsupported::DirectionChannels(dir)));
                }
                ports[i] = port;
            }
            Ok(Ports {
                ports,
                count,
                channels,
            })
        };
        Ok(Self {
            inputs: collect(Direction::Input, ins)?,
            outputs: collect(Direction::Output, outs)?,
            notes,
            precision,
        })
    }

    fn side(&self, dir: Direction) -> &Ports {
        match dir {
            Direction::Input => &self.inputs,
            Direction::Output => &self.outputs,
        }
    }

    /// Slice position is the physical ABI index, never sorted by ID or role.
    pub fn ports(&self, dir: Direction) -> &[Port] {
        let side = self.side(dir);
        &side.ports[..side.count]
    }

    /// Kind is chosen by the adapter (including class/trust checks); never
    /// infer an instrument merely from a missing input. Use activation's
    /// actual maximum block size before allocating any channel storage.
    pub fn plan(
        &self,
        kind: Kind,
        policy: Policy,
        max_frames: usize,
    ) -> Result<Plan<'_>, Unsupported> {
        if max_frames == 0 {
            return Err(Unsupported::InvalidBlock);
        }
        if kind == Kind::Instrument && !self.notes {
            return Err(Unsupported::MissingNotes);
        }
        let mut total = 0;
        for dir in [Direction::Input, Direction::Output] {
            let samples = self
                .side(dir)
                .channels
                .checked_mul(max_frames)
                .filter(|n| *n <= MAX_DIRECTION_SAMPLES)
                .ok_or(Unsupported::DirectionSamples(dir))?;
            total += samples;
            let ports = self.ports(dir);
            let mut mains = ports
                .iter()
                .enumerate()
                .filter(|(_, p)| p.role == Role::Main);
            let main = mains.next();
            if mains.next().is_some() {
                return Err(Unsupported::MultipleMains(dir));
            }
            match (kind, dir, main) {
                (Kind::Instrument, Direction::Input, None) => (),
                (Kind::Instrument, Direction::Input, Some(_)) => {
                    return Err(Unsupported::InstrumentMainInput);
                }
                (_, _, None) => return Err(Unsupported::MissingMain(dir)),
                (_, _, Some((0, p))) if p.channels == 2 => (),
                (_, _, Some((0, _))) => return Err(Unsupported::NotStereo(dir)),
                _ => return Err(Unsupported::MisplacedMain(dir)),
            }
            for (i, p) in ports.iter().enumerate() {
                if p.role == Role::RequiredExtra
                    || (policy == Policy::Strict && p.role != Role::Main)
                {
                    return Err(Unsupported::Extra(dir, i as u32));
                }
            }
        }
        if total > MAX_TOTAL_SAMPLES {
            return Err(Unsupported::TotalSamples);
        }
        Ok(Plan {
            inventory: self,
            kind,
            policy,
            total_samples: total,
        })
    }
}

#[derive(Debug)]
pub struct Plan<'a> {
    inventory: &'a Inventory,
    kind: Kind,
    policy: Policy,
    pub total_samples: usize,
}

impl Plan<'_> {
    pub fn main(&self, dir: Direction) -> Option<&Port> {
        self.inventory
            .ports(dir)
            .first()
            .filter(|p| p.role == Role::Main)
    }

    pub fn note_input(&self) -> Option<u32> {
        (self.kind == Kind::Instrument).then_some(0)
    }

    pub fn ports(
        &self,
        dir: Direction,
    ) -> impl ExactSizeIterator<Item = (u32, &Port, Disposition)> {
        self.inventory
            .ports(dir)
            .iter()
            .enumerate()
            .map(move |(i, port)| {
                let action = match (port.role, self.policy, dir) {
                    (Role::Main, _, _) => Disposition::Main,
                    (_, Policy::Neutral, Direction::Input) => Disposition::Silence,
                    (_, Policy::Neutral, Direction::Output) => Disposition::Discard,
                    _ => Disposition::Deactivate,
                };
                (i as u32, port, action)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Direction::*, Disposition::*, Kind::*, Policy::*, *};
    use Role::{Auxiliary as A, Main as M, RequiredExtra as R};

    fn inventory(
        inputs: &[(Role, i64)],
        outputs: &[(Role, i64)],
        notes: bool,
    ) -> Result<Inventory, CaptureError<()>> {
        Inventory::capture(
            inputs.len() as i64,
            outputs.len() as i64,
            notes,
            Precision::F32AndF64,
            |dir, i| {
                let (role, channels) = (if dir == Input { inputs } else { outputs })[i as usize];
                Ok(Port {
                    id: Some(90 - i),
                    channels,
                    role,
                    default_active: i == 0,
                })
            },
        )
    }

    #[test]
    fn ordered_routes_and_stereo_fallback() {
        let stereo = [(M, 2)];
        let old = inventory(&stereo, &stereo, false).unwrap();
        assert_eq!(old.plan(Effect, Strict, 512).unwrap().total_samples, 2048);
        let changed = inventory(&[(M, 2), (A, 1)], &stereo, false).unwrap();
        assert_eq!(
            changed.plan(Effect, Strict, 512).unwrap_err(),
            Unsupported::Extra(Input, 1)
        );
        let key = changed.plan(Effect, Policy::Deactivate, 512).unwrap();
        assert_eq!(
            key.ports(Input)
                .map(|(i, p, d)| (i, p.id, p.default_active, d))
                .collect::<Vec<_>>(),
            [
                (0, Some(90), true, Main),
                (1, Some(89), false, Disposition::Deactivate)
            ]
        );
        assert_eq!(key.main(Input).unwrap().channels, 2);
        assert_eq!(key.note_input(), None);
        let synth = inventory(&[(A, 1)], &[(M, 2), (A, 1), (A, 2)], true).unwrap();
        let plan = synth.plan(Instrument, Neutral, 64).unwrap();
        assert_eq!(plan.main(Input), None);
        assert_eq!(plan.note_input(), Some(0));
        assert_eq!(plan.ports(Input).next().unwrap().2, Silence);
        assert_eq!(
            plan.ports(Output).map(|(_, _, d)| d).collect::<Vec<_>>(),
            [Main, Discard, Discard]
        );
        assert_eq!(plan.total_samples, 384);
    }

    #[test]
    fn reject_without_guessing_or_reordering() {
        let stereo = [(M, 2)];
        let reason = |inputs: &[(Role, i64)], kind, notes| {
            inventory(inputs, &stereo, notes)
                .unwrap()
                .plan(kind, Neutral, 64)
                .unwrap_err()
        };
        assert_eq!(
            reason(&[(A, 1), (M, 2)], Effect, false),
            Unsupported::MisplacedMain(Input)
        );
        assert_eq!(
            reason(&[(M, 2), (M, 2)], Effect, false),
            Unsupported::MultipleMains(Input)
        );
        assert_eq!(
            reason(&[(M, 1)], Effect, false),
            Unsupported::NotStereo(Input)
        );
        assert_eq!(
            reason(&[(M, 2), (R, 1)], Effect, false),
            Unsupported::Extra(Input, 1)
        );
        assert_eq!(reason(&[], Effect, true), Unsupported::MissingMain(Input));
        assert_eq!(reason(&[], Instrument, false), Unsupported::MissingNotes);
        assert_eq!(
            reason(&stereo, Instrument, true),
            Unsupported::InstrumentMainInput
        );
        assert_eq!(
            inventory(&stereo, &[], false)
                .unwrap()
                .plan(Effect, Neutral, 1)
                .unwrap_err(),
            Unsupported::MissingMain(Output)
        );
    }

    #[test]
    fn hostile_inventory_and_failed_queries() {
        use CaptureError::{Probe, Unsupported as Reject};
        let no_read = |_, _| -> Result<Port, ()> { panic!("queried before validation") };
        for n in [-1, 33, i64::MAX] {
            assert_eq!(
                Inventory::capture(1, n, false, Precision::F32, no_read),
                Err(Reject(Unsupported::Count(Output, n)))
            );
        }
        assert_eq!(
            Inventory::capture(1, 1, false, Precision::F64Only, no_read),
            Err(Reject(Unsupported::Precision))
        );
        assert_eq!(
            Inventory::capture(0, 1, true, Precision::F32, |_, _| Err("get")),
            Err(Probe(Output, 0, "get"))
        );
        for width in [-1, 0, 65, i64::MAX] {
            assert_eq!(
                inventory(&[(A, width)], &[], false),
                Err(Reject(Unsupported::Width(Input, 0, width)))
            );
        }
        for (id, index) in [(u32::MAX, 0), (23, 1)] {
            assert_eq!(
                Inventory::capture(2, 0, false, Precision::F32, |_, _| Ok::<_, ()>(Port {
                    id: Some(id),
                    role: A,
                    channels: 1,
                    default_active: false
                })),
                Err(Reject(Unsupported::InvalidId(Input, index)))
            );
        }
        assert_eq!(
            inventory(&[(A, 1); 32], &[], true)
                .unwrap()
                .ports(Input)
                .len(),
            32
        );
        assert_eq!(
            inventory(&[], &[(M, 2), (A, 64), (A, 63)], true),
            Err(Reject(Unsupported::DirectionChannels(Output)))
        );
    }

    #[test]
    fn budget_includes_every_inactive_channel() {
        let full = [(M, 2), (A, 64), (A, 62)];
        let cap = inventory(&full, &[(M, 2), (A, 62)], false).unwrap();
        assert_eq!(
            cap.plan(Effect, Policy::Deactivate, 4096)
                .unwrap()
                .total_samples,
            786432
        );
        for frames in [4097, usize::MAX] {
            assert_eq!(
                cap.plan(Effect, Neutral, frames).unwrap_err(),
                Unsupported::DirectionSamples(Input)
            );
        }
        assert_eq!(
            cap.plan(Effect, Neutral, 0).unwrap_err(),
            Unsupported::InvalidBlock
        );
        assert_eq!(
            inventory(&full, &[(M, 2), (A, 63)], false)
                .unwrap()
                .plan(Effect, Neutral, 4096)
                .unwrap_err(),
            Unsupported::TotalSamples
        );
    }

    #[test]
    #[ignore = "timing diagnostic, use --ignored --nocapture"]
    fn capture_and_plan_cost() {
        use std::{hint::black_box, time::Instant};
        for count in [1, 32] {
            let mut ports = [(A, 2); 32];
            ports[0] = (M, 2);
            let side = &ports[..count];
            let run = || {
                let inv = inventory(black_box(side), black_box(side), false).unwrap();
                let plan = inv.plan(Effect, Neutral, 4096).unwrap();
                black_box(plan.total_samples);
            };
            for _ in 0..100 {
                run();
            }
            let start = Instant::now();
            for _ in 0..10_000 {
                run();
            }
            eprintln!(
                "{count} per direction: {:?} / 10000, inventory {} bytes",
                start.elapsed(),
                std::mem::size_of::<Inventory>()
            );
        }
    }
}
