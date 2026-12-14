//! CR-013 track modulation. Decode on the original track, prune follower
//! dependencies before scheduling, then compile with the final PDC layout.
use rizz_core::{DeviceId, DeviceKind, Passthrough, Track, TrackId, params::ParamDesc};
use rizz_dsp::motion::{
    division::{Division, Feel},
    lfo::Shape,
    steps::Step,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const KEY: &str = "org.rizzdaw.modulators";
pub const MAX_BYTES: usize = 131072;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Address {
    Device(DeviceId, String),
    Macro(u8),
    Forge(String),
}
struct Target {
    address: Address,
    depth: f32,
    bipolar: bool,
}
#[derive(PartialEq)]
enum Source {
    Lfo(Division, Wave, f64),
    Steps(Division, Vec<Step>, f32),
    Random(Division, bool),
    Follower(TrackId, f32, f32, f32, Option<f32>),
}
#[derive(PartialEq)]
struct Wave(&'static str);
const WAVES: [(&str, Shape); 7] = [
    ("sine", Shape::Sine),
    ("triangle", Shape::Triangle),
    ("saw_up", Shape::SawUp),
    ("saw_down", Shape::SawDown),
    ("square", Shape::Square),
    ("sample_hold", Shape::Hold),
    ("smooth_random", Shape::SmoothRandom),
];
struct Slot {
    index: u8,
    source: Source,
    targets: Vec<Target>,
}
pub struct Extension(Vec<Slot>);

fn fields(v: &Value, path: &str, allowed: &[&str]) -> Result<(), String> {
    for k in v
        .as_object()
        .ok_or_else(|| format!("{path}: expected object"))?
        .keys()
    {
        if !allowed.contains(&k.as_str()) {
            return Err(format!("{path}.{k}: unknown field"));
        }
    }
    Ok(())
}
fn number(v: &Value, p: &str, k: &str, min: f64, max: f64) -> Result<f64, String> {
    v[k].as_f64()
        .filter(|x| (min..=max).contains(x) && (*x == 0. || *x as f32 != 0.))
        .ok_or_else(|| format!("{p}.{k}: expected {min}..{max}"))
}
fn list<'a>(v: &'a Value, p: &str, k: &str, min: usize, max: usize) -> Result<&'a [Value], String> {
    v[k].as_array()
        .filter(|a| (min..=max).contains(&a.len()))
        .map(Vec::as_slice)
        .ok_or_else(|| format!("{p}.{k}: expected {min}..{max} entries"))
}
fn id<T: std::str::FromStr + ToString>(v: &Value, p: &str, k: &str) -> Result<T, String> {
    v[k].as_str()
        .and_then(|s| s.parse::<T>().ok().filter(|x| x.to_string() == s))
        .ok_or_else(|| format!("{p}.{k}: expected lowercase UUID"))
}
fn division(s: &str) -> Option<Division> {
    let n = s.strip_prefix("1/")?;
    let (digits, feel) = if let Some(n) = n.strip_suffix('D') {
        (n, Feel::Dotted)
    } else if let Some(n) = n.strip_suffix('T') {
        (n, Feel::Triplet)
    } else {
        (n, Feel::Straight)
    };
    let d = digits.parse::<u8>().ok()?;
    if digits != d.to_string() {
        return None;
    }
    Division::new(d, feel)
}
fn source(v: &Value, p: &str) -> Result<Source, String> {
    let sync = || {
        v["sync"]
            .as_str()
            .and_then(division)
            .ok_or_else(|| format!("{p}.sync: invalid division"))
    };
    let n = |k, a, b| number(v, p, k, a, b).map(|x| x as f32);
    Ok(match v["type"].as_str() {
        Some("steps") => {
            fields(v, p, &["type", "sync", "steps", "swing"])?;
            let mut table = Vec::new();
            for (i, s) in list(v, p, "steps", 2, 64)?.iter().enumerate() {
                let q = format!("{p}.steps[{i}]");
                fields(s, &q, &["value", "glide", "probability"])?;
                table.push(Step {
                    value: number(s, &q, "value", -1., 1.)? as f32,
                    glide: number(s, &q, "glide", 0., 1.)? as f32,
                    probability: number(s, &q, "probability", 0., 1.)? as f32,
                });
            }
            Source::Steps(sync()?, table, n("swing", 0., 0.6)?)
        }
        Some("random") => {
            fields(v, p, &["type", "sync", "mode"])?;
            Source::Random(
                sync()?,
                match v["mode"].as_str() {
                    Some("stepped") => false,
                    Some("smooth") => true,
                    _ => return Err(format!("{p}.mode")),
                },
            )
        }
        Some("follower") => {
            fields(
                v,
                p,
                &[
                    "type",
                    "from",
                    "attack_ms",
                    "release_ms",
                    "gain_db",
                    "focus_hz",
                ],
            )?;
            Source::Follower(
                id(v, p, "from")?,
                n("attack_ms", 0.1, 500.)?,
                n("release_ms", 1., 2000.)?,
                n("gain_db", -24., 24.)?,
                v.get("focus_hz")
                    .map(|_| n("focus_hz", 20., 20000.))
                    .transpose()?,
            )
        }
        Some("lfo") => {
            fields(v, p, &["type", "sync", "retrigger", "shape", "phase_deg"])?;
            if v["retrigger"] != "transport" {
                return Err(format!("{p}.retrigger"));
            }
            let (wave, _) = WAVES
                .into_iter()
                .find(|(s, _)| v["shape"] == *s)
                .ok_or_else(|| format!("{p}.shape"))?;
            Source::Lfo(
                sync()?,
                Wave(wave),
                v.get("phase_deg")
                    .map(|_| number(v, p, "phase_deg", 0., 360.))
                    .transpose()?
                    .unwrap_or(0.),
            )
        }
        _ => return Err(format!("{p}.type")),
    })
}
fn segment(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}
fn address(v: &Value, p: &str) -> Result<Address, String> {
    let err = || format!("{p}.param: invalid address");
    let k = v["param"]
        .as_str()
        .filter(|s| s.len() <= 128)
        .ok_or_else(err)?;
    if v.get("device").is_some() {
        if !segment(k) {
            return Err(err());
        }
        return Ok(Address::Device(id(v, p, "device")?, k.into()));
    }
    if let Some([n @ b'1'..=b'8']) = k.strip_prefix("rack.macro.").map(str::as_bytes) {
        return Ok(Address::Macro(n - b'0'));
    }
    if k.strip_prefix("forge.")
        .is_some_and(|s| s.split('.').all(segment))
    {
        return Ok(Address::Forge(k.into()));
    }
    Err(err())
}

/// A failure makes the whole extension opaque. Never serialize a resolved plan.
pub fn decode(v: &Value) -> Result<Extension, String> {
    if v.to_string().len() > MAX_BYTES {
        return Err(format!("{KEY}: too large"));
    }
    fields(v, KEY, &["version", "modulators"])?;
    number(v, KEY, "version", 1., 1.)?;
    let mut slots = Vec::new();
    let mut seen = BTreeSet::new();
    for (i, m) in list(v, KEY, "modulators", 0, 8)?.iter().enumerate() {
        let p = format!("modulators[{i}]");
        fields(m, &p, &["slot", "source", "targets"])?;
        let index = number(m, &p, "slot", 0., 7.)?;
        if index.fract() != 0. || !seen.insert(index as u8) {
            return Err(format!("{p}.slot: expected distinct integer"));
        }
        let source = source(&m["source"], &format!("{p}.source"))?;
        let mut targets: Vec<Target> = Vec::new();
        for (j, t) in list(m, &p, "targets", 0, 8)?.iter().enumerate() {
            let q = format!("{p}.targets[{j}]");
            fields(t, &q, &["device", "param", "depth", "polarity"])?;
            let address = address(t, &q)?;
            if targets.iter().any(|a| a.address == address) {
                return Err(format!("{q}.param: duplicate"));
            }
            let bipolar = match t["polarity"].as_str() {
                Some("bipolar") => true,
                Some("unipolar") => false,
                _ => return Err(format!("{q}.polarity")),
            };
            targets.push(Target {
                address,
                bipolar,
                depth: number(t, &q, "depth", -1., 1.)? as f32,
            });
        }
        slots.push(Slot {
            index: index as u8,
            source,
            targets,
        });
    }
    Ok(Extension(slots))
}
fn data(track: &Track) -> Result<serde_json::Map<String, Value>, String> {
    serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))
        .map_err(|_| format!("{KEY}: invalid track data"))
}
pub fn read(track: &Track) -> Result<Option<Extension>, String> {
    data(track)?.get(KEY).map(decode).transpose()
}

pub type SourceId = (TrackId, u8);
/// Owner and slot, key, expanded consumer (one tuple per dependent strip).
pub type Dependency = (SourceId, TrackId, TrackId);

/// Iterative Kosaraju on the union. Test all edges before removing any;
/// one internal edge disables the entire slot, not just one macro consumer.
pub fn cycles(audio: &[(TrackId, TrackId)], followers: &[Dependency]) -> BTreeSet<SourceId> {
    let mut forward = BTreeMap::<_, Vec<_>>::new();
    let mut reverse = BTreeMap::<_, Vec<_>>::new();
    for (a, b) in audio
        .iter()
        .copied()
        .chain(followers.iter().map(|&(_, a, b)| (a, b)))
    {
        forward.entry(a).or_default().push(b);
        reverse.entry(b).or_default().push(a);
    }
    let mut seen = BTreeSet::new();
    let mut order = Vec::new();
    for &root in forward.keys() {
        let mut stack = vec![(root, false)];
        while let Some((node, exit)) = stack.pop() {
            if exit {
                order.push(node)
            } else if seen.insert(node) {
                stack.push((node, true));
                stack.extend(
                    forward
                        .get(&node)
                        .into_iter()
                        .flatten()
                        .map(|&n| (n, false)),
                );
            }
        }
    }
    let mut component = BTreeMap::new();
    for root in order.into_iter().rev() {
        let mut stack = vec![root];
        while let Some(n) = stack.pop() {
            if let std::collections::btree_map::Entry::Vacant(e) = component.entry(n) {
                e.insert(root);
                stack.extend(reverse.get(&n).into_iter().flatten().copied());
            }
        }
    }
    followers
        .iter()
        .filter_map(|&(id, a, b)| (component[&a] == component[&b]).then_some(id))
        .collect()
}

use rizz_dsp::forge::params::{ParamId, Registry, Taper};

/// Only the enabled global Forge instance on `track` may supply this registry.
/// `keys` names unique original post-fader taps; muted taps remain available.
pub struct Owner<'a> {
    pub track: &'a Track,
    pub keys: &'a BTreeSet<TrackId>,
    pub forge: Option<&'a dyn Registry>,
}

#[derive(Clone, Copy)]
pub enum Destination {
    Device {
        device: DeviceId,
        index: usize,
        desc: &'static ParamDesc,
    },
    Macro {
        index: usize,
        manual: f32,
    },
    Forge {
        id: ParamId,
        min: f32,
        max: f32,
        default: f32,
    },
}
fn destination(
    owner: &Owner<'_>,
    rack: Option<&crate::music_rack::MusicRack>,
    addr: &Address,
) -> Option<Destination> {
    Some(match addr {
        Address::Device(device, key) => {
            let mut devices = owner.track.devices().iter().filter(|d| d.id() == *device);
            let d = devices.next()?;
            if devices.next().is_some() || !d.enabled() || key == "bpm" {
                return None;
            }
            let DeviceKind::Builtin(kind) = d.kind() else {
                return None;
            };
            let mut params = rizz_dsp::builtin_params(*kind)
                .iter()
                .enumerate()
                .filter(|(_, p)| p.key == key);
            let (index, desc) = params.next()?;
            if params.next().is_some() || desc.is_discrete() || desc.check().is_err() {
                return None;
            }
            Destination::Device {
                device: *device,
                index,
                desc,
            }
        }
        Address::Macro(n) => {
            let index = usize::from(*n) - 1;
            Destination::Macro {
                index,
                manual: rack?.macros[index],
            }
        }
        Address::Forge(key) => {
            let reg = owner.forge?;
            let id = reg.resolve(key)?;
            let ds = reg.descriptors();
            let d = ds.get(usize::from(id.0))?;
            if d.key != key
                || ds.iter().filter(|p| p.key == key).count() != 1
                || !matches!(d.taper, Taper::Linear | Taper::Log)
                || !d.min.is_finite()
                || !d.max.is_finite()
                || d.min >= d.max
                || !(d.min..=d.max).contains(&d.default)
                || matches!(d.taper, Taper::Log) && d.min <= 0.
            {
                return None;
            }
            Destination::Forge {
                id,
                min: d.min,
                max: d.max,
                default: d.default,
            }
        }
    })
}
struct Link {
    dest: Destination,
    address: Address,
    depth: f32,
    bipolar: bool,
}
struct Live {
    slot: u8,
    source: Source,
    links: Vec<Link>,
}
pub struct Resolved {
    owner: TrackId,
    live: Vec<Live>,
}
impl Owner<'_> {
    /// Missing and opaque payloads both select the legacy signal path.
    pub fn resolve(&self) -> Resolved {
        let ext = read(self.track).ok().flatten().unwrap_or(Extension(vec![]));
        self.bind(ext, None).unwrap_or_else(|_| Resolved {
            owner: self.track.id(),
            live: vec![],
        })
    }
    fn bind(&self, ext: Extension, edit: Option<&Extension>) -> Result<Resolved, String> {
        let owner = self.track.id();
        let mut live = vec![];
        let rack = crate::music_rack::MusicRack::read(self.track)
            .ok()
            .flatten()
            .filter(|r| !r.bypass && r.check_track(self.track).is_ok());
        for (
            i,
            Slot {
                index,
                source,
                targets,
            },
        ) in ext.0.into_iter().enumerate()
        {
            let prior = edit.and_then(|old| old.0.iter().find(|s| s.index == index));
            let mut available = true;
            if let Source::Follower(from, ..) = source {
                available = self.keys.contains(&from);
                if edit.is_some()
                    && (from == owner
                        || !available
                            && !prior.is_some_and(
                                |s| matches!(s.source,Source::Follower(k,..) if k==from),
                            ))
                {
                    return Err(format!("modulators[{i}].source.from: self or missing key"));
                }
            }
            let mut links = vec![];
            for (
                j,
                Target {
                    address,
                    depth,
                    bipolar,
                },
            ) in targets.into_iter().enumerate()
            {
                if let Some(dest) = destination(self, rack.as_ref(), &address) {
                    if available && depth != 0. {
                        links.push(Link {
                            dest,
                            address,
                            depth,
                            bipolar,
                        })
                    }
                } else if edit.is_some()
                    && !prior.is_some_and(|s| s.targets.iter().any(|t| t.address == address))
                {
                    return Err(format!("modulators[{i}].targets[{j}].param: unavailable"));
                }
            }
            if !links.is_empty() {
                live.push(Live {
                    slot: index,
                    source,
                    links,
                })
            }
        }
        live.sort_by_key(|s| s.slot);
        Ok(Resolved { owner, live })
    }
    /// Rebuild candidate edges (including expanded consumers) against the other
    /// tracks. Return a new passthrough only after every check succeeds.
    pub fn edit(
        &self,
        value: Value,
        audio: &[(TrackId, TrackId)],
        others: &[Dependency],
        consumers: impl FnMut(Destination) -> Vec<TrackId>,
    ) -> Result<Passthrough, String> {
        let old = read(self.track)?.unwrap_or(Extension(vec![]));
        let ext = decode(&value)?;
        let order: Vec<_> = ext.0.iter().map(|s| s.index).collect();
        let candidate = self.bind(ext, Some(&old))?;
        let mut edges = candidate.dependencies(consumers);
        edges.extend(others.iter().copied().filter(|e| e.0.0 != self.track.id()));
        for (owner, slot) in cycles(audio, &edges) {
            if owner == self.track.id() {
                let i = order.iter().position(|n| *n == slot).unwrap_or_default();
                return Err(format!("modulators[{i}].source.from: cycle"));
            }
        }
        let mut map = data(self.track)?;
        map.insert(KEY.into(), value);
        Ok(Passthrough::from_json(Value::Object(map).to_string()))
    }
}
impl Resolved {
    pub fn dependencies(
        &self,
        mut consumers: impl FnMut(Destination) -> Vec<TrackId>,
    ) -> Vec<Dependency> {
        let mut edges = BTreeSet::new();
        for s in &self.live {
            if let Source::Follower(key, ..) = s.source {
                for link in &s.links {
                    for node in consumers(link.dest) {
                        edges.insert(((self.owner, s.slot), key, node));
                    }
                }
            }
        }
        edges.into_iter().collect()
    }
    /// Call with the result of `cycles` on the complete graph before computing PDC.
    pub fn prune(&mut self, disabled: &BTreeSet<SourceId>) {
        self.live
            .retain(|s| !disabled.contains(&(self.owner, s.slot)))
    }
    pub fn active(&self) -> usize {
        self.live.iter().map(|s| s.links.len()).sum()
    }
}

use rizz_dsp::{
    forge::Seed,
    motion::{
        follower::Follower,
        lfo::{Clock, Lfo, LfoParams, Modulator, Origin, Rate},
        random::random,
        steps::{Position, steps as step_value},
    },
};

/// Split host/tempo/transport fragments again on the absolute 32-frame grid.
pub fn span(at: i64, remaining: usize) -> usize {
    remaining.min(32 - at.rem_euclid(32) as usize)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Write {
    Plain(f32),
    Forge { base: f32, offset: f64 },
}
impl Destination {
    fn compose(self, base: f32, offset: f64) -> Write {
        let (min, max, default) = match self {
            Self::Device { desc, .. } => (desc.min, desc.max, desc.default),
            Self::Macro { manual, .. } => (0., 1., manual),
            Self::Forge {
                min, max, default, ..
            } => (min, max, default),
        };
        let base = if (min..=max).contains(&base) {
            base
        } else {
            default
        };
        let add = |n: f32| (f64::from(n) + offset).clamp(0., 1.) as f32;
        match self {
            Self::Forge { .. } => Write::Forge { base, offset },
            _ if offset == 0. => Write::Plain(base),
            Self::Macro { .. } => Write::Plain(add(base)),
            Self::Device { desc, .. } => Write::Plain(desc.denormalize(add(desc.normalize(base)))),
        }
    }
}

#[derive(Clone, Copy)]
struct Sample {
    at: i64,
    value: f32,
}
const EMPTY: Sample = Sample { at: -1, value: 0. };
struct State {
    slot: u8,
    config: Source,
    seed: u64,
    lfo: Option<LfoParams>,
    follower: Option<Follower>,
    tap: Option<(usize, usize)>,
    history: Vec<Sample>,
    cursor: usize,
}
struct Route {
    state: usize,
    bipolar: bool,
    depth: f32,
}
struct Output {
    dest: Destination,
    routes: Vec<Route>,
}
pub struct Plan {
    owner: TrackId,
    rate: u32,
    bpm: f64,
    states: Vec<State>,
    outputs: Vec<Output>,
}

/// Bound control history separately from the host's PDC audio delay budget.
pub const MAX_LAG: usize = 65535;
impl Resolved {
    /// `taps` in callback order, paired with their compiled key path latency.
    /// `max_lag` includes any within-block readback needed by strip-major renders.
    pub fn compile(
        self,
        rate: u32,
        bpm: f64,
        max_lag: usize,
        taps: &[(TrackId, usize)],
    ) -> Result<Plan, String> {
        if !(44100..=192000).contains(&rate)
            || !(20.0..=999.).contains(&bpm)
            || max_lag > MAX_LAG
            || taps.len() > 8
            || taps
                .iter()
                .enumerate()
                .any(|(i, (id, _))| taps[..i].iter().any(|(k, _)| k == id))
        {
            return Err("Unsupported modulation clock, tap list or history length".into());
        }
        let mut states = Vec::with_capacity(8);
        let mut outputs = BTreeMap::new();
        let owner = self.owner;
        let uuid = owner.as_uuid().as_u128();
        for Live {
            slot,
            source,
            links,
        } in self.live
        {
            let mut tap = None;
            let mut lfo = None;
            match &source {
                Source::Follower(key, ..) => {
                    let Some(i) = taps.iter().position(|(k, _)| k == key) else {
                        continue;
                    };
                    tap = Some((i, taps[i].1))
                }
                Source::Lfo(d, wave, phase) => {
                    let (_, shape) = WAVES
                        .into_iter()
                        .find(|(name, _)| wave.0 == *name)
                        .ok_or("Unsupported wave")?;
                    lfo = Some(LfoParams {
                        shape,
                        rate: Rate::Sync(*d),
                        fine: 1.,
                        phase_deg: *phase,
                        origin: Origin::Transport,
                        delay_bars: 0.,
                        fade_bars: 0.,
                        bipolar: true,
                        width: 0.5,
                        steps: [(0., 0.); 32],
                        count: 0,
                    });
                }
                _ => {}
            }
            for link in links {
                outputs
                    .entry(link.address)
                    .or_insert_with(|| Output {
                        dest: link.dest,
                        routes: vec![],
                    })
                    .routes
                    .push(Route {
                        state: states.len(),
                        bipolar: link.bipolar,
                        depth: link.depth,
                    });
            }
            let seed = (uuid >> 64) as u64 ^ uuid as u64 ^ u64::from(slot);
            states.push(State {
                slot,
                seed,
                lfo,
                tap,
                follower: source.prepare(rate),
                config: source,
                history: vec![EMPTY; max_lag + 1],
                cursor: 0,
            });
        }
        Ok(Plan {
            owner: self.owner,
            rate,
            bpm,
            states,
            outputs: outputs.into_values().collect(),
        })
    }
}
impl Source {
    fn prepare(&self, rate: u32) -> Option<Follower> {
        if let Self::Follower(_, a, r, g, f) = *self {
            Some(Follower::new(rate, a, r, g, f))
        } else {
            None
        }
    }
}
/// M1 represents swing in ten-millionths. Snap only on the absolute rounded
/// frame; otherwise use fractional inverse-map ticks, never accumulated periods.
fn position(at: i64, rate: u32, bpm: f64, d: Division, swing: f32, seed: u64) -> Position {
    let tick = at as f64 * bpm * 960. / (60. * f64::from(rate));
    let div = d.ticks() as f64;
    let start = (tick / (2. * div)).floor() * (2. * div);
    let delay = d.ticks() as u64 * (f64::from(swing) * 1e7).round() as u64;
    let odd = (start + div + (delay / 10000000) as f64) + (delay % 10000000) as f64 / 1e7;
    let tick = [start, odd, start + 2. * div]
        .into_iter()
        .find(|&t| (t * 60. * f64::from(rate) / (bpm * 960.)).round() as i64 == at)
        .unwrap_or(tick);
    Position {
        tick,
        division: d.ticks() as u32,
        seed,
    }
}
impl State {
    fn sample(&mut self, at: i64, rate: u32, bpm: f64, keys: &[[f32; 2]]) -> Option<f32> {
        if at < 0 {
            return None;
        }
        let pos = |d, s| position(at, rate, bpm, d, s, self.seed);
        let x = match &self.config {
            Source::Steps(d, t, s) => step_value(t, *s, pos(*d, *s)),
            Source::Random(d, s) => random(pos(*d, 0.), *s),
            Source::Lfo(d, ..) => Lfo::value(
                Clock {
                    tick: pos(*d, 0.).tick,
                    frame: None,
                    pattern: None,
                    bpm,
                    voice_start: 0,
                    seed: Seed {
                        note_tick: self.seed as i64,
                        key: self.slot,
                    },
                },
                self.lfo.as_ref()?,
            ),
            Source::Follower(..) => self.follower.as_mut()?.push(*keys.get(self.tap?.0)?),
        };
        x.is_finite().then_some(x)
    }
    fn get(&self, lag: usize) -> Option<Sample> {
        let n = self.history.len();
        if lag >= n {
            return None;
        }
        self.history.get((self.cursor + n - lag) % n).copied()
    }
}
impl Plan {
    pub fn active(&self) -> usize {
        self.outputs.iter().map(|o| o.routes.len()).sum()
    }
    /// Bind destination indices once, off RT. One macro may be read at several lags.
    pub fn destinations(&self) -> impl Iterator<Item = Destination> + '_ {
        self.outputs.iter().map(|o| o.dest)
    }
    /// Once per common timeline sample, with post-fader stereo keys aligned to
    /// `now` by PDC. A muted tap supplies zeros; a missing slice supplies no offset.
    pub fn push(&mut self, now: i64, keys: &[[f32; 2]]) {
        for state in &mut self.states {
            let sample = state
                .sample(now, self.rate, self.bpm, keys)
                .map_or(EMPTY, |value| Sample { at: now, value });
            state.cursor = (state.cursor + 1) % state.history.len();
            state.history[state.cursor] = sample;
        }
    }
    /// `at` is Flow's actual delayed transport position, not `now - lag`.
    /// Supply the fresh plain lane/monitor value or unmodified manual parameter.
    pub fn write(&self, index: usize, lag: usize, at: i64, base: f32) -> Option<Write> {
        if at < 0 {
            return None;
        }
        let out = self.outputs.get(index)?;
        let mut offset = 0.;
        let mut live = false;
        for r in &out.routes {
            let s = &self.states[r.state];
            let Some(x) = s.get(lag).filter(|x| x.at == at) else {
                continue;
            };
            let v = f64::from(x.value);
            let y = match (s.tap.is_some(), r.bipolar) {
                (true, true) => 2. * v.clamp(0., 1.) - 1.,
                (true, false) => v.clamp(0., 1.),
                (false, true) => v.clamp(-1., 1.),
                (false, false) => (v.clamp(-1., 1.) + 1.) * 0.5,
            };
            live = true;
            offset += y * f64::from(r.depth);
        }
        live.then(|| out.dest.compose(base, offset))
    }
    /// Ordinary swap only. Focused followers own heap buffers; leave retired
    /// storage in `old`. Changed ring capacities preserve their shared suffix.
    pub fn transfer(&mut self, old: &mut Self) {
        if (self.owner, self.rate) != (old.owner, old.rate) {
            return;
        }
        for s in &mut self.states {
            let Some(prev) = old.states.iter_mut().find(|p| {
                s.slot == p.slot && s.config == p.config && s.tap.map(|t| t.1) == p.tap.map(|t| t.1)
            }) else {
                continue;
            };
            std::mem::swap(&mut s.follower, &mut prev.follower);
            if s.history.len() == prev.history.len() {
                std::mem::swap(&mut s.history, &mut prev.history);
                std::mem::swap(&mut s.cursor, &mut prev.cursor)
            } else {
                s.cursor = s.history.len() - 1;
                for (lag, sample) in s.history.iter_mut().rev().enumerate() {
                    *sample = prev.get(lag).unwrap_or(EMPTY)
                }
            }
        }
    }
    /// Off callback only: rebuild M1 focus buffers before silent seek replay.
    pub fn reset(&mut self) {
        for s in &mut self.states {
            s.history.fill(EMPTY);
            s.cursor = 0;
            s.follower = s.config.prepare(self.rate)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{BuiltinKind, DeviceSlot, Rgb};
    use serde_json::json;

    fn filter(id: u128) -> DeviceSlot {
        DeviceSlot::new(
            DeviceId::from_u128(id),
            DeviceKind::Builtin(BuiltinKind::Filter),
        )
    }
    fn track() -> Track {
        Track::new(TrackId::from_u128(1), "test", Rgb::new(0, 0, 0))
            .with_devices(vec![filter(7).into(), filter(8).into()])
    }
    fn target(id: u128) -> Value {
        json!({"device":DeviceId::from_u128(id),"param":"freq_hz","depth":1./3.,"polarity":"bipolar"})
    }
    fn steps() -> Value {
        json!({"type":"steps","sync":"1/8T","swing":0,"steps":[{"value":1,"glide":0,"probability":1},{"value":-1,"glide":0,"probability":1}]})
    }
    fn payload() -> Value {
        json!({"version":1,"modulators":[{"slot":3,"source":steps(),"targets":[target(7),target(8)]}]})
    }
    fn resolve(t: &Track, v: Value, keys: &[TrackId]) -> Resolved {
        let track = t
            .clone()
            .with_passthrough(Passthrough::from_json(json!({(KEY):v}).to_string()));
        Owner {
            track: &track,
            keys: &keys.iter().copied().collect(),
            forge: None,
        }
        .resolve()
    }
    fn plain(w: Option<Write>) -> f32 {
        match w {
            Some(Write::Plain(x)) => x,
            _ => panic!("missing plain write"),
        }
    }
    #[test]
    fn rounded_and_delayed() {
        let mut p = resolve(&track(), payload(), &[])
            .compile(48000, 140., 1, &[])
            .unwrap();
        crate::alloc_guard::assert_no_alloc(|| {
            p.push(-1, &[]);
            assert_eq!(p.write(0, 0, -1, 200.), None);
            p.push(6856, &[]);
            assert!((plain(p.write(0, 0, 6856, 200.)) - 2000.).abs() < 0.02);
            p.push(6857, &[]);
            assert!((plain(p.write(0, 0, 6857, 400.)) - 40.).abs() < 0.02);
            p.push(0, &[]);
            assert!((plain(p.write(1, 1, 6857, 400.)) - 40.).abs() < 0.02);
            assert_eq!(p.write(1, 1, 6856, 400.), None);
        });
    }
    #[test]
    fn key_order_and_transfer() {
        let [a, b] = [2, 3].map(TrackId::from_u128);
        let build = |paths: &[(TrackId, usize)]| {
            let mut v = payload();
            v["modulators"] = json!([{"slot":7,"source":follower(a),"targets":[target(7)]},{"slot":1,"source":follower(b),"targets":[target(8)]}]);
            resolve(&track(), v, &[a, b])
                .compile(48000, 120., 1, paths)
                .unwrap()
        };
        let mut p = build(&[(b, 0), (a, 64)]);
        let mut next = build(&[(a, 64), (b, 0)]);
        let mut changed = build(&[(a, 65), (b, 0)]);
        crate::alloc_guard::assert_no_alloc(|| {
            for t in 0..480 {
                p.push(t, &[[0.; 2], [0., 1.]])
            }
            assert!(plain(p.write(0, 0, 479, 200.)) > 1900.);
            assert!((plain(p.write(1, 0, 479, 200.)) - 20.).abs() < 0.02);
            next.transfer(&mut p);
            next.push(480, &[[0.; 2]; 2]);
            assert!(plain(next.write(0, 1, 479, 200.)) > 1900.);
            assert!(plain(next.write(0, 0, 480, 200.)) > 1900.);
            changed.transfer(&mut next);
            changed.push(481, &[[0.; 2]; 2]);
            assert!((plain(changed.write(0, 0, 481, 200.)) - 20.).abs() < 0.02);
        });
    }

    #[test]
    fn closed_codec() {
        let mut v = payload();
        assert!(decode(&v).is_ok());
        let m = v["modulators"][0].clone();
        v["modulators"] = json!([m, m]);
        assert!(decode(&v).err().unwrap().contains("[1].slot"));
        for (path, bad) in [
            ("/version", json!(2)),
            ("/modulators/0/slot", json!(8)),
            ("/modulators/0/targets/1", target(7)),
            ("/modulators/0/targets/1/depth", json!(1e-80)),
            ("/modulators/0/source/sync", json!("1/04")),
            ("/modulators/0/source/steps/0/value", json!(1.000000001)),
        ] {
            let mut v = payload();
            *v.pointer_mut(path).unwrap() = bad;
            assert!(decode(&v).is_err(), "{path}");
        }
        let mut v = payload();
        v["modulators"][0]["source"]["pattern"] = json!(null);
        assert!(decode(&v).is_err());
    }

    #[test]
    fn atomic_and_opaque() {
        let t =
            track().with_passthrough(Passthrough::from_json(json!({"sibling":[1]}).to_string()));
        let key = TrackId::from_u128(2);
        let keys = BTreeSet::from([key]);
        let owner = Owner {
            track: &t,
            keys: &keys,
            forge: None,
        };
        let edit = |v| owner.edit(v, &[(t.id(), key)], &[], |_| vec![t.id()]);
        let mut v = payload();
        v["modulators"][0]["targets"][1] = target(90);
        assert!(edit(v).err().unwrap().contains("targets[1]"));
        let mut v = payload();
        v["modulators"][0]["source"] = follower(key);
        assert!(edit(v).err().unwrap().contains("cycle"));
        let saved = t.clone().with_passthrough(edit(payload()).unwrap());
        assert_eq!(data(&saved).unwrap()["sibling"], json!([1]));
        assert!(read(&t).unwrap().is_none());
        let future = t.clone().with_passthrough(Passthrough::from_json(
            json!({(KEY):{"version":2}}).to_string(),
        ));
        let opaque = Owner {
            track: &future,
            ..owner
        };
        assert_eq!(opaque.resolve().active(), 0);
        assert!(opaque.edit(payload(), &[], &[], |_| vec![]).is_err());
    }
    fn follower(key: TrackId) -> Value {
        json!({"type":"follower","from":key,"attack_ms":1,"release_ms":100,"gain_db":0})
    }
    #[test]
    fn graph_union() {
        let [a, b, c, d, e] = [1, 2, 3, 4, 5].map(TrackId::from_u128);
        let mut edges = vec![
            ((a, 0), b, a),
            ((a, 0), b, d),
            ((c, 1), a, c),
            ((b, 2), c, b),
            ((e, 0), e, e),
            ((d, 1), a, d),
        ];
        for _ in 0..2 {
            let rejected = cycles(&[(a, b)], &edges);
            assert_eq!(
                rejected.into_iter().collect::<Vec<_>>(),
                [(a, 0), (b, 2), (c, 1), (e, 0)]
            );
            edges.reverse();
        }
    }
}
