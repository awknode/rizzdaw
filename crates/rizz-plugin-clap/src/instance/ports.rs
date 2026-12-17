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
    /// True only after successful activation of physical input 1.
    pub keyed: bool,
    pub effective: AudioPortLayout,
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
        let policy =
            if std::env::var_os("RIZZ_MAIN_ONLY").as_deref() != Some(std::ffi::OsStr::new("1")) {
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
        let effective = AudioPortLayout {
            inputs: main(Input),
            outputs: main(Output),
        };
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

    pub fn activate<H>(
        &mut self,
        instance: &mut PluginInstance<H>,
        flags: &HostFlags,
        config: PluginAudioConfiguration,
        request_key: bool,
    ) -> Result<(StoppedPluginAudioProcessor<H>, Option<PluginError>), PluginError>
    where
        H: for<'a> HostHandlers<AudioProcessor<'a> = ()>,
    {
        // A verified effect has exactly one main at physical index zero.
        // Never substitute a later bus if the first auxiliary is unusable.
        self.keyed = false;
        let mut refusal = None;
        if request_key
            && (self.kind != Kind::Effect
                || self.policy == Policy::Strict
                || !matches!(
                    self.side(Input).get(1),
                    Some(Port {
                        role: Role::Auxiliary,
                        channels: 1 | 2,
                        ..
                    })
                ))
        {
            refusal = Some(PluginError::Unsupported(
                "CLAP input 1 is not an available mono or stereo auxiliary".into(),
            ));
        }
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
                        let key = request_key && refusal.is_none() && dir == Input && index == 1;
                        if key && let Err(reason) = set(instance, dir, index, true) {
                            // A refused activation does not establish the current
                            // state. Require a successful explicit deactivation.
                            if flags.ports_invalid.load(Ordering::Acquire) {
                                return Err(changed());
                            }
                            refusal = Some(reason);
                        }
                        if !key || refusal.is_some() {
                            let active = action == Disposition::Main;
                            set(instance, dir, index, active)?;
                            if !active {
                                disabled.push((dir, index));
                            }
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
            let audio = match instance.activate(|_, _| (), config) {
                Ok(audio) => audio,
                Err(e) if self.disabled() && request_key && refusal.is_none() => {
                    // Some plugins accept set_active but reject the layout at
                    // activation. Only input 1 differs from the ordinary layout.
                    // Require explicit deactivation before the single retry.
                    if flags.ports_invalid.load(Ordering::Acquire) {
                        return Err(changed());
                    }
                    refusal = Some(PluginError::ActivateFailed(e.to_string()));
                    set(instance, Input, 1, false)?;
                    disabled.push((Input, 1));
                    if flags.ports_invalid.load(Ordering::Acquire) {
                        return Err(changed());
                    }
                    instance
                        .activate(|_, _| (), config)
                        .map_err(|err| PluginError::ActivateFailed(err.to_string()))?
                }
                Err(e) => return Err(PluginError::ActivateFailed(e.to_string())),
            };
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
        let audio = result?;
        // Without the activation extension the neutral policy already has
        // valid active buffers for every physical port.
        self.keyed = request_key && refusal.is_none();
        Ok((audio, refusal))
    }
}

fn changed() -> PluginError {
    PluginError::ActivateFailed("CLAP ports changed during activation".into())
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
