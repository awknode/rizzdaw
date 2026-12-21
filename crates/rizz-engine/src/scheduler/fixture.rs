//! Test-only bridge. There is deliberately no safe mutable accessor into a
//! compiled plan. Build a *separate* native runtime for the test documents;
//! never claim, share or touch the plan's interior state. Check the result
//! against a fresh OfflineRenderer (including its actual compiler-built state).

use crate::mix::{Graph, Role, dsp::Channel, v2::Tap};
use crate::plan::{
    DeviceInfo, DeviceProc, DeviceRt, DeviceSig, Input, InsertKey, MasterRt, RtState, TrackRt,
    volume_to_linear,
};
use crate::rt::{LinearSmoother, MeterAcc, PositionHistory, StereoDelay};
use crate::{MIX_PAN_SLOT, MIX_VOLUME_SLOT, RenderPlan, TRACK_MIX_PARAMS};
use rizz_core::{Document, processor::ParamBlock};

pub(super) fn runtime(doc: &Document, plan: &RenderPlan) -> Result<RtState, &'static str> {
    build(doc, plan, false)
}

/// Only the serial source-cut trial keeps ownership of both halves of
/// each track plane for every block, including the final partial block.
pub(super) fn drain_runtime(doc: &Document, plan: &RenderPlan) -> Result<RtState, &'static str> {
    build(doc, plan, true)
}

fn build(doc: &Document, plan: &RenderPlan, drain: bool) -> Result<RtState, &'static str> {
    if plan.has_paged_media() {
        return Err("worker fixtures require resident media");
    }
    let sr = plan.config.sample_rate;
    let n = plan.config.max_block;
    let audio = || vec![0.; n].into_boxed_slice();
    let smoother = |value, ms| LinearSmoother::new(value, LinearSmoother::ramp_samples(ms, sr));
    let volume = |mix: &ParamBlock| {
        smoother(
            volume_to_linear(mix.get(MIX_VOLUME_SLOT)),
            TRACK_MIX_PARAMS[0].smoothing_ms,
        )
    };
    let device = |d: &DeviceInfo| {
        let DeviceSig::Builtin(kind) = d.sig else {
            return Err("hosted device");
        };
        let mut p = rizz_dsp::create_builtin(kind)?;
        p.set_sample_rate(sr, n);
        if !d.has_instance || d.score.is_some() || p.latency_samples() != d.latency {
            return Err("unsupported device");
        }
        Ok(DeviceRt {
            key: None,
            automation: ParamBlock::new(d.descs.len()),
            proc: Some(DeviceProc::Builtin(p)),
            bypass: rizz_dsp::BypassState::new(d.latency),
            in_l: Box::default(),
            in_r: Box::default(),
        })
    };
    let routes = Graph::build(doc).map_err(|_| "bad routes")?.routes;
    if routes.len() != plan.tracks.len() || plan.loop_enabled {
        return Err("only linear, unexpanded fixtures");
    }
    let max_delay = plan.tracks.iter().map(|t| t.departure).max().unwrap_or(0);
    let mut tracks = Vec::new();
    let mut arrivals = vec![0; routes.len()];
    for (i, (route, t)) in routes.iter().zip(&plan.tracks).enumerate() {
        // Reserve exchanges a single block per plane. A pre-fader tap
        // requires a second, persistent half even after a successful swap.
        if t.pre && !drain {
            return Err("worker fixtures require post-fader sends");
        }
        let detector = route
            .side
            .map(|j| (doc.tracks()[routes[j].document_index].id(), route.duck));
        if detector != t.compiled_duck {
            return Err("compiled channel detector mismatch");
        }
        if let Some(j) = route.side
            && (route.duck.key_tap != t.side_tap
                || (t.side_tap == Tap::PreFader && !plan.tracks[j].pre))
        {
            return Err("sidechain tap mismatch");
        }
        if t.forge.is_some() {
            return Err("native instruments require serial voice state");
        }
        if t.devices.iter().any(|d| !d.modulation.is_empty()) {
            return Err("modulated devices require serial source history");
        }
        if !drain && !route.keys.is_empty() {
            return Err("worker fixtures require unkeyed inserts");
        }
        if t.id != doc.tracks()[route.document_index].id() {
            return Err("expanded graph");
        }
        for j in route.destinations() {
            arrivals[j] = arrivals[j].max(t.departure);
        }
        let patch = &route.patch;
        let channel = matches!(patch.role, Role::Echo | Role::Room)
            || route.side.is_some()
            || !patch.volume.is_empty()
            || !patch.pan.is_empty()
            || !patch.cutoff.is_empty();
        let frames = if t.pre {
            n.checked_mul(2).ok_or("pre plane too large")?
        } else {
            n
        };
        let mut devices = t
            .devices
            .iter()
            .map(device)
            .collect::<Result<Vec<_>, _>>()?;
        // Insert keys align *before* the keyed device. A late key shifts
        // every subsequent insert; do not charge that wait a second time
        // at the channel detector after the chain.
        let mut signal = arrivals[i];
        let mut connected = 0;
        for (info, state) in t.devices.iter().zip(&mut devices) {
            if let Some(&(source, key)) = route.keys.iter().find(|(_, k)| k.device == info.id) {
                if source >= i
                    || !matches!(
                        info.sig,
                        DeviceSig::Builtin(rizz_core::BuiltinKind::Compressor)
                    )
                {
                    return Err("expected predecessor and native compressor");
                }
                let predecessor = &plan.tracks[source];
                let key_at = predecessor.departure;
                if key.source != predecessor.id
                    || info.key_peak.as_ref().map(|peak| peak.read().0) != Some(key.source)
                    || info.compiled_key_tap != Some(key.tap)
                    || (key.tap == Tap::PreFader && !predecessor.pre)
                    || info.arrival != signal.max(key_at)
                {
                    return Err("compiled insert key mismatch");
                }
                state.key = Some(Box::new(InsertKey {
                    tap: key.tap,
                    input: Input {
                        source,
                        gain: 1.,
                        delay: StereoDelay::new(info.arrival - key_at),
                    },
                    main_delay: StereoDelay::new(info.arrival - signal),
                }));
                connected += 1;
            } else if info.key_peak.is_some() || info.arrival != signal {
                return Err("unaccounted insert dependency");
            }
            signal = info.arrival + info.latency as usize;
        }
        let side_at = route.side.map_or(0, |j| plan.tracks[j].departure);
        if connected != route.keys.len() || signal.max(side_at) != t.departure {
            return Err("compiled channel arrival mismatch");
        }
        tracks.push(TrackRt {
            modulation: None,
            forge: None,
            devices,
            l: vec![0.; frames].into_boxed_slice(),
            r: vec![0.; frames].into_boxed_slice(),
            vol: volume(&t.mix),
            pan: smoother(t.mix.get(MIX_PAN_SLOT), TRACK_MIX_PARAMS[1].smoothing_ms),
            audible: smoother(if t.audible { 1. } else { 0. }, 5.),
            pdc: StereoDelay::new(if route.output.is_none() {
                t.pdc_delay
            } else {
                0
            }),
            inputs: vec![],
            // Like Compiler::connect, do not retain a delay for an absent
            // source: process_graph skips that line until clips return.
            clip_delay: StereoDelay::new(if t.clips.is_empty() { 0 } else { arrivals[i] }),
            signal_delay: StereoDelay::new(t.departure - signal),
            side: route.side.map(|source| Input {
                source,
                gain: 1.,
                delay: StereoDelay::new(t.departure - plan.tracks[source].departure),
            }),
            channel: channel
                .then(|| Box::new(Channel::with_duck(patch, plan.time_map(), route.duck))),
            meter: MeterAcc::new(sr),
        });
    }
    for (i, route) in routes.iter().enumerate() {
        // Preserve the compiled input order, including the distinction
        // between the unity output and each individual send gain.
        let direct = route.output.into_iter().map(|j| (j, 1., None));
        let sends = route
            .sends
            .iter()
            .map(|&(j, s)| (j, volume_to_linear(s.db), Some(s.tap)));
        for (j, gain, tap) in direct.chain(sends) {
            if route.through || routes[j].needed {
                let ordinal = tracks[j].inputs.len();
                if plan.tracks[j].sends.get(ordinal) != Some(&tap)
                    || (tap == Some(Tap::PreFader) && !plan.tracks[i].pre)
                {
                    return Err("compiled send tap mismatch");
                }
                tracks[j].inputs.push(Input {
                    source: i,
                    gain,
                    delay: StereoDelay::new(arrivals[j] - plan.tracks[i].departure),
                });
            }
        }
    }
    if tracks
        .iter()
        .zip(&plan.tracks)
        .any(|(t, p)| t.inputs.len() != p.sends.len())
    {
        return Err("compiled input count mismatch");
    }
    Ok(RtState {
        stream: None,
        tracks,
        master: MasterRt {
            devices: plan
                .master
                .devices
                .iter()
                .map(device)
                .collect::<Result<_, _>>()?,
            l: audio(),
            r: audio(),
            vol: volume(&plan.master.mix),
            meter: MeterAcc::new(sr),
        },
        positions: vec![-1; n].into_boxed_slice(),
        history: PositionHistory::new(
            max_delay.max(
                plan.master
                    .devices
                    .iter()
                    .filter(|d| !d.curves.is_empty())
                    .map(|d| d.arrival)
                    .max()
                    .unwrap_or(0),
            ),
        ),
    })
}
