//! Inactive CLAP probe and port activation, shared by playback and print.
use std::{ffi::c_void, sync::atomic::Ordering};

use clack_extensions::audio_ports::{
    AudioPortFlags, AudioPortInfoBuffer, AudioPortType, PluginAudioPorts,
};
use clack_extensions::note_ports::{NoteDialect, NotePortInfoBuffer, PluginNotePorts};
use clack_host::prelude::*;
use rizz_core::plugin_api::{AudioPortLayout, PluginError};
use rizz_plugin::layout::{
    CaptureError,
    Direction::{self, Input, Output},
    Disposition, Inventory, Kind, Policy, Port, Precision, Role, Unsupported, checked_count,
};

use crate::host::HostFlags;

fn unsupported(reason: Unsupported) -> PluginError {
    PluginError::Unsupported(format!("CLAP layout: {reason:?}"))
}

// The pinned extensions build doesn't enable audio-ports-activation. Both
// supported identifiers have the same two-function C ABI (ext/audio-ports-activation.h).
type SetActive = unsafe extern "C" fn(*const c_void, bool, u32, bool, u32) -> bool;
#[repr(C)]
struct Activation {
    can_activate_while_processing: Option<unsafe extern "C" fn(*const c_void) -> bool>,
    set_active: Option<SetActive>,
}

fn activation(h: &PluginMainThreadHandle<'_>) -> Result<Option<SetActive>, PluginError> {
    let Some(get) = h.as_raw().get_extension else {
        return Ok(None);
    };
    for id in [
        c"clap.audio-ports-activation/2",
        c"clap.audio-ports-activation/draft-2",
    ] {
        // SAFETY: live main-thread handle and static nul-terminated ID. A
        // conforming plugin returns null or the matching table for its lifetime.
        let ptr = unsafe { get(h.as_raw(), id.as_ptr()) };
        if let Some(ext) = unsafe { ptr.cast::<Activation>().as_ref() } {
            return ext
                .set_active
                .map(Some)
                .ok_or_else(|| PluginError::LoadFailed("Missing CLAP set_active callback".into()));
        }
    }
    Ok(None)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Ports {
    // Physical order. Inventory retains IDs, roles and widths; keep the
    // native flags too, including optional 64-bit preferences.
    inventory: Inventory,
    flags: Vec<AudioPortFlags>,
    pub kind: Kind,
    policy: Policy,
    keyed: bool,
    pub effective: AudioPortLayout,
}

// Separate from the main-only adapter: neither an explicit strict policy
// nor main-only may accidentally authorize a physical sidechain.
pub(crate) fn key_policy() -> bool {
    std::env::var_os("RIZZ_MAIN_ONLY").is_none()
        && std::env::var_os("RIZZ_CLAP_KEY").as_deref() == Some(std::ffi::OsStr::new("1"))
}

fn key_candidate(inventory: &Inventory, kind: Kind, typed_aux: bool) -> Option<u32> {
    let [main, aux] = inventory.ports(Input) else {
        return None;
    };
    let [out] = inventory.ports(Output) else {
        return None;
    };
    (kind == Kind::Effect
        && typed_aux
        && main.role == Role::Main
        && main.channels == 2
        && out.role == Role::Main
        && out.channels == 2
        && aux.role == Role::Auxiliary
        && matches!(aux.channels, 1 | 2))
    .then_some(aux.channels as u32)
}

impl Ports {
    pub fn probe(
        h: &PluginMainThreadHandle<'_>,
        flags: &HostFlags,
        kind: Kind,
        frames: usize,
    ) -> Result<Self, PluginError> {
        Self::capture(h, flags, kind, frames, false)
    }

    pub fn print(
        h: &PluginMainThreadHandle<'_>,
        flags: &HostFlags,
        frames: usize,
    ) -> Result<Self, PluginError> {
        Self::capture(h, flags, Kind::Instrument, frames, true)
    }

    fn capture(
        h: &PluginMainThreadHandle<'_>,
        flags: &HostFlags,
        kind: Kind,
        frames: usize,
        standalone_print: bool,
    ) -> Result<Self, PluginError> {
        flags.ports_invalid.store(false, Ordering::Release);
        let audio = h
            .get_extension::<PluginAudioPorts>()
            .ok_or_else(|| PluginError::Unsupported("No CLAP audio ports".into()))?;
        let mut notes = false;
        if let Some(ext) = h.get_extension::<PluginNotePorts>() {
            let inputs = checked_count(Input, ext.count(h, true).into()).map_err(unsupported)?;
            checked_count(Output, ext.count(h, false).into()).map_err(unsupported)?;
            if inputs > 0 {
                let mut buf = NotePortInfoBuffer::new();
                notes = ext
                    .get(h, 0, true, &mut buf)
                    .ok_or_else(|| {
                        PluginError::LoadFailed("CLAP note input 0 query failed".into())
                    })?
                    .supported_dialects
                    .supports(NoteDialect::Clap);
            }
        }
        let mut native_flags = Vec::new();
        let mut buf = AudioPortInfoBuffer::new();
        let mut bad_type = false;
        let mut typed_aux = false;
        let mut mono = false;
        let inventory = Inventory::capture(
            audio.count(h, true).into(),
            audio.count(h, false).into(),
            notes,
            Precision::F32,
            |dir, index| {
                let info = audio.get(h, index, dir == Input, &mut buf).ok_or(())?;
                native_flags.push(info.flags);
                let main = info.flags.contains(AudioPortFlags::IS_MAIN);
                if dir == Input && index == 1 && !main {
                    typed_aux = (info.channel_count == 1
                        && info.port_type == Some(AudioPortType::MONO))
                        || (info.channel_count == 2
                            && info.port_type == Some(AudioPortType::STEREO));
                }
                mono |=
                    main && info.channel_count == 1 && info.port_type == Some(AudioPortType::MONO);
                bad_type |= main && info.port_type != Some(AudioPortType::STEREO);
                Ok(Port {
                    id: Some(info.id.get()),
                    role: if main { Role::Main } else { Role::Auxiliary },
                    channels: info.channel_count.into(),
                    default_active: true,
                })
            },
        )
        .map_err(|e| match e {
            CaptureError::Probe(dir, index, ()) => {
                PluginError::LoadFailed(format!("CLAP {dir:?} {index} query failed"))
            }
            CaptureError::Unsupported(reason) => unsupported(reason),
        })?;
        // Legacy standalone print also accepts a lone mono main duplicated
        // to stereo. Never advertise this exception to the live mixer, or
        // use it to admit extras. Its fixed 512-frame block fits CR-012.
        if standalone_print
            && mono
            && notes
            && inventory.ports(Input).is_empty()
            && inventory.ports(Output).len() == 1
            && (1..=512).contains(&frames)
            && !flags.ports_invalid.load(Ordering::Acquire)
        {
            return Ok(Self {
                inventory,
                flags: native_flags,
                kind,
                policy: Policy::Strict,
                keyed: false,
                effective: AudioPortLayout {
                    inputs: vec![],
                    outputs: vec![1],
                },
            });
        }
        let key = key_candidate(&inventory, kind, typed_aux).filter(|_| key_policy());
        let policy = if key.is_none()
            && std::env::var_os("RIZZ_MAIN_ONLY").as_deref() != Some(std::ffi::OsStr::new("1"))
        {
            Policy::Strict
        } else if activation(h)?.is_some() {
            Policy::Deactivate
        } else {
            Policy::Neutral
        };
        let plan = inventory.plan(kind, policy, frames).map_err(unsupported)?;
        if bad_type {
            return Err(PluginError::Unsupported(
                "Expected CLAP stereo main type".into(),
            ));
        }
        if flags.ports_invalid.load(Ordering::Acquire) {
            return Err(PluginError::LoadFailed(
                "CLAP ports changed during probe".into(),
            ));
        }
        let main = |dir| {
            plan.main(dir)
                .map(|p| p.channels as u32)
                .into_iter()
                .collect()
        };
        let mut effective = AudioPortLayout {
            inputs: main(Input),
            outputs: main(Output),
        };
        effective.inputs.extend(key);
        Ok(Self {
            inventory,
            flags: native_flags,
            kind,
            policy,
            keyed: false,
            effective,
        })
    }

    pub fn main_only(&self) -> bool {
        self.flags.len() > self.effective.inputs.len() + self.effective.outputs.len()
    }

    pub fn side(&self, dir: Direction) -> &[Port] {
        self.inventory.ports(dir)
    }

    pub fn disabled(&self) -> bool {
        self.policy == Policy::Deactivate
    }

    pub fn key_width(&self) -> Option<usize> {
        self.effective.inputs.get(1).map(|width| *width as usize)
    }

    pub fn keyed(&self) -> bool {
        self.keyed
    }

    pub fn configure_key(&mut self, keyed: bool) -> Result<(), PluginError> {
        if keyed && self.key_width().is_none() {
            return Err(PluginError::Unsupported(
                "No verified CLAP auxiliary input".into(),
            ));
        }
        self.keyed = keyed;
        Ok(())
    }

    // Never silently bind a replacement physical port after state load or
    // between discovery and activation. Preserve the requested checkout mode.
    pub fn refresh(&mut self, mut next: Self) -> Result<(), PluginError> {
        next.configure_key(self.keyed)?;
        if (self.key_width().is_some() || next.key_width().is_some()) && *self != next {
            return Err(PluginError::Unsupported(
                "CLAP key layout changed; rescan plugins".into(),
            ));
        }
        *self = next;
        Ok(())
    }

    pub fn activate<H>(
        &self,
        instance: &mut PluginInstance<H>,
        flags: &HostFlags,
        config: PluginAudioConfiguration,
    ) -> Result<StoppedPluginAudioProcessor<H>, PluginError>
    where
        H: for<'a> HostHandlers<AudioProcessor<'a> = ()>,
    {
        let mut disabled = Vec::new();
        let result = (|| {
            if flags.ports_invalid.load(Ordering::Acquire) {
                return Err(changed());
            }
            if self.disabled() {
                let plan = self
                    .inventory
                    .plan(self.kind, self.policy, config.max_frames_count as usize)
                    .map_err(unsupported)?;
                for dir in [Input, Output] {
                    for (index, _, action) in plan.ports(dir) {
                        let active = action == Disposition::Main
                            || (self.keyed && dir == Input && index == 1);
                        set(instance, dir, index, active)?;
                        if !active {
                            disabled.push((dir, index));
                        }
                        if flags.ports_invalid.load(Ordering::Acquire) {
                            return Err(changed());
                        }
                    }
                }
            }
            if flags.ports_invalid.load(Ordering::Acquire) {
                return Err(changed());
            }
            let audio = instance
                .activate(|_, _| (), config)
                .map_err(|e| PluginError::ActivateFailed(e.to_string()))?;
            if flags.ports_invalid.load(Ordering::Acquire) {
                instance.deactivate(audio);
                return Err(changed());
            }
            Ok(audio)
        })();
        if result.is_err() {
            // A LIST rescan invalidates the old indices and activation state.
            // Otherwise undo even when the plugin's own activate failed.
            let mut failed = false;
            for (dir, index) in disabled.into_iter().rev() {
                if flags.ports_invalid.load(Ordering::Acquire) {
                    break;
                }
                failed |= set(instance, dir, index, true).is_err();
            }
            if failed {
                return Err(PluginError::ActivateFailed(
                    "CLAP port rollback refused".into(),
                ));
            }
        }
        result
    }
}

fn changed() -> PluginError {
    PluginError::ActivateFailed("CLAP ports changed during activation".into())
}

fn set<H: HostHandlers>(
    instance: &mut PluginInstance<H>,
    dir: Direction,
    index: u32,
    active: bool,
) -> Result<(), PluginError> {
    let h = instance
        .inactive_plugin_handle()
        .ok_or(PluginError::AlreadyActivated)?;
    let callback = activation(&h)?.ok_or_else(changed)?;
    // SAFETY: callback queried on this same inactive instance. Physical
    // index from the bounded probe; buffers use 32-bit samples exclusively.
    if unsafe { callback(h.as_raw_ptr().cast(), dir == Input, index, active, 32) } {
        Ok(())
    } else {
        Err(PluginError::ActivateFailed(format!(
            "CLAP {dir:?} {index} refused active={active}"
        )))
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;
    use crate::processor::PortBuffers;

    fn layout(width: u32, aux_id: u32) -> Ports {
        let inventory = Inventory::capture(2, 1, false, Precision::F32, |_, index| {
            Ok::<_, ()>(Port {
                id: Some(if index == 0 { 42 } else { aux_id }),
                channels: if index == 0 { 2 } else { width.into() },
                role: if index == 0 {
                    Role::Main
                } else {
                    Role::Auxiliary
                },
                default_active: true,
            })
        })
        .unwrap();
        let mut inputs = vec![2];
        inputs.extend(key_candidate(&inventory, Kind::Effect, true));
        Ports {
            inventory,
            flags: vec![AudioPortFlags::empty(); 3],
            policy: Policy::Deactivate,
            keyed: false,
            kind: Kind::Effect,
            effective: AudioPortLayout {
                inputs,
                outputs: vec![2],
            },
        }
    }

    #[test]
    fn key_reprobe_rejects_replaced_id_and_changed_width() {
        let mut ports = layout(1, 7);
        assert_eq!(key_candidate(&ports.inventory, Kind::Effect, false), None);
        assert_eq!(
            key_candidate(&ports.inventory, Kind::Instrument, true),
            None
        );
        assert!(layout(3, 7).configure_key(true).is_err());
        ports.configure_key(true).unwrap();
        assert!(ports.refresh(layout(1, 8)).is_err());
        assert!(ports.refresh(layout(2, 7)).is_err());
        ports.refresh(layout(1, 7)).unwrap();
        assert!(ports.keyed());
    }

    #[test]
    fn key_planes_are_private_chunked_and_cleared_without_allocation() {
        for width in [1, 2] {
            let mut layout = layout(width, 7);
            let mut neutral = PortBuffers::new(&layout, Input, 8);
            layout.configure_key(true).unwrap();
            let mut keyed = PortBuffers::new(&layout, Input, 8);
            let left = [0., 0., 0.75, -0.25, 0.5, 0., 0., 0.];
            let right = [0., 0., -0.25, 0.5, 0., 0., 0., 0.];
            let pair: [&[f32]; 4] = [&[1.; 8], &[-1.; 8], &left, &right];
            crate::instrument::common::alloc_guard::assert_no_alloc(|| {
                let check =
                    |buffers: &mut PortBuffers, src: &[&[f32]], active: bool, signal: bool| {
                        let audio = buffers.input(3, src, 2);
                        let raw = audio.as_raw_buffers();
                        assert_eq!(raw.len(), 2);
                        assert_eq!(raw[1].channel_count, width);
                        assert_eq!(
                            raw[1].constant_mask,
                            if active { 0 } else { (1 << width) - 1 }
                        );
                        for ch in 0..width as usize {
                            // SAFETY: the clack view borrows three initialized frames
                            // in every allocated channel for this call.
                            let data =
                                unsafe { std::slice::from_raw_parts(*raw[1].data32.add(ch), 3) };
                            assert_ne!(data.as_ptr(), pair[2 + ch][2..].as_ptr());
                            let expected = if !signal {
                                [0.; 3]
                            } else if width == 1 {
                                [0.25, 0.125, 0.25]
                            } else if ch == 0 {
                                [0.75, -0.25, 0.5]
                            } else {
                                [-0.25, 0.5, 0.]
                            };
                            assert_eq!(data, expected);
                        }
                    };
                check(&mut neutral, &pair, false, false);
                check(&mut keyed, &pair, true, true);
                check(&mut keyed, &pair[..3], true, false);
                check(&mut keyed, &pair, true, true);
                check(
                    &mut keyed,
                    &[pair[0], pair[1], pair[2], &right[..4]],
                    true,
                    false,
                );
            });
        }
    }
}

#[cfg(test)]
#[test]
fn disabled_buffers_cover_every_channel_and_survive_poison() {
    use crate::processor::PortBuffers;
    let inventory = Inventory::capture(3, 3, false, Precision::F32, |_, i| {
        Ok::<_, ()>(Port {
            id: Some(50 - i),
            channels: [2, 1, 64][i as usize],
            role: if i == 0 { Role::Main } else { Role::Auxiliary },
            default_active: true,
        })
    })
    .unwrap();
    inventory
        .plan(Kind::Effect, Policy::Deactivate, 64)
        .unwrap();
    let ports = Ports {
        inventory,
        flags: vec![AudioPortFlags::empty(); 6],
        policy: Policy::Deactivate,
        keyed: false,
        kind: Kind::Effect,
        effective: AudioPortLayout {
            inputs: vec![2],
            outputs: vec![2],
        },
    };
    let mut ins = PortBuffers::new(&ports, Input, 64);
    let mut outs = PortBuffers::new(&ports, Output, 64);
    crate::instrument::common::alloc_guard::assert_no_alloc(|| {
        for n in [64, 1, 21, 64] {
            let input = ins.input(n, &[&[1.; 64], &[2.; 64], &[3.; 64]], 0);
            let mut output = outs.output(n);
            let raw = output.as_raw_buffers();
            for (i, (&mask, width)) in [0, 1, u64::MAX].iter().zip([2, 1, 64]).enumerate() {
                let src = &input.as_raw_buffers()[i];
                let dst = &mut raw[i];
                assert_eq!((src.constant_mask, dst.constant_mask), (mask, mask));
                assert_eq!((src.channel_count, dst.channel_count), (width, width));
                dst.constant_mask = !mask;
                for ch in 0..width as usize {
                    // SAFETY: valid arrays of width pointers, n frames per
                    // channel; output channels are individually owned.
                    unsafe {
                        let a = std::slice::from_raw_parts(*src.data32.add(ch), n);
                        let b = std::slice::from_raw_parts_mut(*dst.data32.add(ch), n);
                        let expected = if i == 0 { (ch + 1) as f32 } else { 0. };
                        assert!(a.iter().all(|&s| s == expected));
                        assert!(b.iter().all(|&s| s == 0.));
                        b.fill(f32::NAN);
                    }
                }
            }
        }
    });
}
