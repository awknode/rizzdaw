//! Compile-time selection keeps the default single-descriptor probes intact.
//! The extension is deliberately absent for `neutral`, `b4neutral`, `aux` and `multi`.
use super::*;
use clack_plugin::extensions::prelude::*;
use std::ffi::c_void;

pub const CASE: Option<&str> = option_env!("RIZZ_CLAP_LAYOUT");

pub fn b4() -> bool {
    matches!(CASE, Some("b4stereo" | "b4mono" | "b4neutral" | "b4refuse"))
}

// No cached Thread handle or TLS destructor in an unloadable fixture.
// Only creation and inactive configuration call this, never process().
fn thread_token() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    thread_local! {
        static TOKEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }
    TOKEN.with(|token| {
        if token.get() == 0 {
            token.set(NEXT.fetch_add(1, Ordering::Relaxed));
        }
        token.get()
    })
}

/// This extension isn't enabled in the fixture manifest; expose its two
/// standard C callbacks using clack's plugin-side extension mechanism.
#[derive(Clone, Copy)]
pub struct Activation;

#[repr(C)]
struct Callbacks {
    can_activate_while_processing: unsafe extern "C" fn(*const c_void) -> bool,
    set_active: unsafe extern "C" fn(*const c_void, bool, u32, bool, u32) -> bool,
}

// SAFETY: plugin-side marker, not used to call a host or another plugin.
unsafe impl Extension for Activation {
    type ExtensionSide = PluginExtensionSide;
    const IDENTIFIERS: &[&CStr] = &[
        c"clap.audio-ports-activation/2",
        c"clap.audio-ports-activation/draft-2",
    ];
    unsafe fn from_raw(_: RawExtension<Self::ExtensionSide>) -> Self {
        Self
    }
}

// SAFETY: static repr(C) table for the two declared CLAP IDs. Only the
// TestPlugin entry registers it. The first argument is its opaque plugin ptr.
unsafe impl ExtensionImplementation<TestPlugin> for Activation {
    const IMPLEMENTATION: RawExtensionImplementation =
        RawExtensionImplementation::new(&Callbacks {
            can_activate_while_processing: inactive_only,
            set_active,
        });
}

unsafe extern "C" fn inactive_only(_: *const c_void) -> bool {
    false
}

unsafe extern "C" fn set_active(
    plugin: *const c_void,
    input: bool,
    index: u32,
    active: bool,
    size: u32,
) -> bool {
    // SAFETY: the host returns the live TestPlugin instance to this callback.
    unsafe {
        PluginWrapper::<TestPlugin>::handle(plugin.cast(), |wrapper| {
            Ok(!wrapper.is_active() && wrapper.shared().ports.set(input, index, active, size))
        })
    }
    .unwrap_or(false)
}

#[derive(Default)]
pub struct Ports {
    creator: Option<u64>,
    key_enabled: AtomicBool,
    extra_disabled: AtomicBool,
    restored: AtomicBool,
    disabled: AtomicBool,
    failed_once: AtomicBool,
    requires_rollback: AtomicBool,
}

impl Ports {
    pub fn new() -> Self {
        Self {
            creator: b4().then(thread_token),
            ..Self::default()
        }
    }

    pub fn restore(&self, host: &HostMainThreadHandle) {
        use clack_extensions::audio_ports::{AudioPortRescanFlags, HostAudioPorts};
        if CASE != Some("change") || self.restored.swap(true, Ordering::Relaxed) {
            return;
        }
        self.disabled.store(false, Ordering::Relaxed);
        if let Some(ext) = host.get_extension::<HostAudioPorts>()
            && ext.is_rescan_flag_supported(host, AudioPortRescanFlags::LIST)
        {
            ext.rescan(host, AudioPortRescanFlags::LIST);
        }
    }

    pub fn count(&self, input: bool) -> u32 {
        if !input {
            return 1;
        }
        match CASE {
            Some("invalid") => u32::MAX,
            Some("b4stereo") => 3,
            Some("b4mono" | "b4neutral" | "b4refuse") => 2,
            Some("key" | "neutral" | "mandatory" | "fail" | "refuse") => 2,
            Some("change") if self.restored.load(Ordering::Relaxed) => 2,
            _ => 1,
        }
    }

    fn set(&self, input: bool, index: u32, active: bool, size: u32) -> bool {
        if b4() && self.creator != Some(thread_token()) {
            return false;
        }
        if !matches!(size, 0 | 32) || index >= self.count(input) {
            return false;
        }
        if index == 0 {
            return active;
        }
        if b4() {
            if index == 2 {
                // Allow restoration of the default on rollback, but never
                // accept this additional input as live during processing.
                self.extra_disabled.store(!active, Ordering::Relaxed);
                return true;
            }
            let refused = active && CASE == Some("b4refuse");
            // A refusal invalidates even a previous successful disable. The
            // host must explicitly deactivate before its unkeyed retry.
            self.disabled.store(!active, Ordering::Relaxed);
            self.key_enabled
                .store(active && !refused, Ordering::Relaxed);
            return !refused;
        }
        if CASE == Some("refuse") && !active {
            return false;
        }
        if active {
            self.requires_rollback.store(false, Ordering::Relaxed);
        }
        self.disabled.store(!active, Ordering::Relaxed);
        true
    }

    pub fn activate(&self) -> Result<(), PluginError> {
        if b4() {
            if self.creator != Some(thread_token())
                || (CASE == Some("b4stereo") && !self.extra_disabled.load(Ordering::Relaxed))
                || (CASE != Some("b4neutral")
                    && !self.key_enabled.load(Ordering::Relaxed)
                    && !self.disabled.load(Ordering::Relaxed))
            {
                return Err(PluginError::Message(
                    "B4 activation requires creator and explicit port decisions",
                ));
            }
            return Ok(());
        }
        if self.count(true) > 2
            || CASE == Some("mandatory")
            || (matches!(CASE, Some("key" | "change" | "fail"))
                && self.count(true) == 2
                && !self.disabled.load(Ordering::Relaxed))
            || self.requires_rollback.load(Ordering::Relaxed)
        {
            return Err(PluginError::Message("layout activation refused"));
        }
        if CASE == Some("fail") && !self.failed_once.swap(true, Ordering::Relaxed) {
            self.requires_rollback.store(true, Ordering::Relaxed);
            return Err(PluginError::Message("layout activation refused"));
        }
        Ok(())
    }

    pub fn check(
        &self,
        audio: &mut Audio,
        scratch: &mut [Vec<f32>; 2],
    ) -> Result<bool, PluginError> {
        let count = self.count(true) as usize;
        if audio.input_port_count() != count || audio.output_port_count() != 1 {
            return Err(BAD);
        }
        check_port(audio, true, 0, 2, false, false)?;
        check_port(audio, false, 0, 2, false, false)?;
        if b4() {
            let width = if CASE == Some("b4mono") { 1 } else { 2 };
            let mask = audio.raw_buffers().0[1].constant_mask;
            // Without the extension only the host's mask distinguishes an
            // active input from its neutral, constant-zero representation.
            let enabled = if CASE == Some("b4neutral") {
                mask == 0
            } else {
                self.key_enabled.load(Ordering::Relaxed)
            };
            if mask != if enabled { 0 } else { (1u64 << width) - 1 } {
                return Err(BAD);
            }
            check_port(audio, true, 1, width, !enabled, !enabled)?;
            if count == 3 {
                check_port(audio, true, 2, 2, true, true)?;
                if audio.raw_buffers().0[2].constant_mask != 3 {
                    return Err(BAD);
                }
            }
            if enabled {
                let n = audio.frames_count() as usize;
                let inputs = audio.raw_buffers().0;
                for (ch, dst) in scratch.iter_mut().enumerate() {
                    let index = if width == 1 { 0 } else { ch };
                    // SAFETY: check_port validated the f32 table, width and
                    // pointers. Copy before borrowing any mutable main audio.
                    let src =
                        unsafe { std::slice::from_raw_parts(*inputs[1].data32.add(index), n) };
                    dst.get_mut(..n).ok_or(BAD)?.copy_from_slice(src);
                }
            }
            return Ok(enabled);
        }
        if count == 2 {
            check_port(
                audio,
                true,
                1,
                1,
                true,
                self.disabled.load(Ordering::Relaxed),
            )?;
        }
        Ok(false)
    }
}

const BAD: PluginError = PluginError::Message("unexpected CLAP layout, mask or samples");

pub fn aux(writer: &mut AudioPortInfoWriter, index: u32) {
    let stereo = index == 2 || matches!(CASE, Some("b4stereo" | "b4neutral" | "b4refuse"));
    writer.set(&AudioPortInfo {
        id: ClapId::new(91 - index),
        name: b"aux",
        channel_count: if stereo { 2 } else { 1 },
        flags: if CASE == Some("mandatory") {
            AudioPortFlags::IS_MAIN
        } else {
            AudioPortFlags::empty()
        },
        port_type: Some(if stereo {
            AudioPortType::STEREO
        } else {
            AudioPortType::MONO
        }),
        in_place_pair: None,
    });
}

fn check_port(
    audio: &mut Audio,
    input: bool,
    index: usize,
    width: u32,
    neutral: bool,
    disabled: bool,
) -> Result<(), PluginError> {
    let frames = audio.frames_count() as usize;
    let (ins, outs) = audio.raw_buffers();
    let port = if input {
        ins.get(index)
    } else {
        outs.get(index)
    }
    .ok_or(BAD)?;
    let mask = (1u64 << width) - 1;
    if port.channel_count != width
        || port.data32.is_null()
        || !port.data64.is_null()
        || (disabled && port.constant_mask & mask != mask)
    {
        return Err(BAD);
    }
    // SAFETY: CLAP guarantees width pointers and frames initialized samples
    // per input (and per neutral output in these opt-in host tests).
    for channel in 0..width as usize {
        let ptr = unsafe { *port.data32.add(channel) };
        if ptr.is_null()
            || (neutral
                && unsafe { std::slice::from_raw_parts(ptr, frames) }
                    .iter()
                    .any(|&s| s != 0.))
        {
            return Err(BAD);
        }
    }
    Ok(())
}

#[cfg(feature = "instrument")]
pub fn synth(audio: &mut Audio) -> Result<(), PluginError> {
    let inputs = usize::from(CASE == Some("aux"));
    let outputs = if CASE == Some("multi") { 3 } else { 1 };
    if audio.input_port_count() != inputs || audio.output_port_count() != outputs {
        return Err(BAD);
    }
    if inputs == 1 {
        check_port(audio, true, 0, 1, true, false)?;
    }
    check_port(audio, false, 0, 2, false, false)?;
    for i in 1..outputs {
        check_port(audio, false, i, i as u32, true, false)?;
        let mut port = audio.output_port(i).ok_or(BAD)?;
        let mut channels = port.channels()?.into_f32().ok_or(BAD)?;
        for (ch, b) in channels.iter_mut().enumerate() {
            b.fill(if ch == 0 { i as f32 * 0.125 } else { -0.25 });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_refusal_rollback_and_reactivation() {
        let ports = Ports::new();
        match CASE {
            Some("b4neutral") => {
                assert_eq!(ports.count(true), 2);
                assert!(ports.activate().is_ok());
            }
            Some("b4stereo" | "b4mono" | "b4refuse") => {
                assert!(ports.activate().is_err());
                assert!(ports.set(true, 1, false, 32));
                if CASE == Some("b4stereo") {
                    assert!(ports.activate().is_err());
                    assert!(ports.set(true, 2, false, 32));
                }
                assert!(ports.activate().is_ok());
                let accepted = CASE != Some("b4refuse");
                assert_eq!(ports.set(true, 1, true, 32), accepted);
                assert_eq!(ports.activate().is_ok(), accepted);
                assert!(ports.set(true, 1, false, 32));
                assert!(ports.activate().is_ok());
                std::thread::scope(|s| {
                    s.spawn(|| {
                        assert!(!ports.set(true, 1, false, 32));
                        assert!(ports.activate().is_err());
                    });
                });
            }
            Some("invalid") => {
                assert_eq!(ports.count(true), u32::MAX);
                assert!(ports.activate().is_err());
            }
            Some("mandatory") => assert!(ports.activate().is_err()),
            Some("refuse") => {
                assert!(!ports.set(true, 1, false, 32));
                assert!(ports.activate().is_ok());
            }
            Some("neutral") => {
                assert_eq!(ports.count(true), 2);
                assert!(ports.activate().is_ok());
            }
            Some("key" | "fail") => {
                assert!(!ports.set(true, 2, false, 32));
                assert!(!ports.set(false, 1, false, 32));
                assert!(!ports.set(true, 1, false, 64));
                assert!(ports.set(true, 1, false, 32));
                assert_eq!(ports.activate().is_err(), CASE == Some("fail"));
                if CASE == Some("fail") {
                    assert!(ports.activate().is_err(), "retry without rollback");
                    assert!(ports.set(true, 1, false, 32));
                    assert!(
                        ports.activate().is_err(),
                        "repeated disable is not rollback"
                    );
                }
                assert!(ports.set(true, 1, true, 32));
                assert!(ports.activate().is_err());
                assert!(ports.set(true, 1, false, 32));
                assert!(ports.activate().is_ok());
            }
            _ => assert_eq!(ports.count(true), 1),
        }
    }

    #[test]
    fn b4_auxiliary_masks_silence_and_channel_order() {
        if !b4() {
            return;
        }
        let ports = Ports::new();
        let mono = CASE == Some("b4mono");
        let count = ports.count(true) as usize;
        if count == 3 {
            assert!(ports.set(true, 2, false, 32));
        }
        if CASE != Some("b4neutral") {
            assert!(ports.set(true, 1, false, 32));
        }
        // Each port has its own pointer table and disjoint two-frame planes.
        let mut planes = [[0f32; 2]; 8];
        let check = |planes: &mut [[f32; 2]; 8], mask, extra| {
            let mut pointers = planes.each_mut().map(|p| p.as_mut_ptr());
            // All-zero raw descriptors contain only integers and null pointers.
            let mut inputs = unsafe { [std::mem::zeroed(); 3] };
            let mut outputs = unsafe { [std::mem::zeroed(); 1] };
            let wrap = |inputs: &[_], outputs: &mut [_]| {
                let mut audio = unsafe { Audio::from_raw_buffers(inputs, outputs, 2) };
                let mut scratch = [vec![0.; 2], vec![0.; 2]];
                ports
                    .check(&mut audio, &mut scratch)
                    .map(|enabled| (enabled, scratch))
            };
            assert!(wrap(&inputs[..0], &mut outputs[..0]).is_err());
            for (i, port) in inputs.iter_mut().chain(&mut outputs).enumerate() {
                port.channel_count = if i == 1 && mono { 1 } else { 2 };
                port.data32 = pointers.as_mut_ptr().wrapping_add(2 * i);
            }
            inputs[1].constant_mask = mask;
            inputs[2].constant_mask = extra;
            wrap(&inputs[..count], &mut outputs)
        };
        let silent = if mono { 1 } else { 3 };
        assert!(!check(&mut planes, silent, 3).unwrap().0);
        if count == 3 {
            assert!(check(&mut planes, silent, 1).is_err());
            planes[5][1] = 0.5;
            assert!(check(&mut planes, silent, 3).is_err());
            planes[5][1] = 0.;
        }
        planes[2] = [0.25, -0.5];
        planes[3] = [-1., 0.75];
        assert!(check(&mut planes, silent, 3).is_err());
        if CASE == Some("b4refuse") {
            assert!(check(&mut planes, 0, 3).is_err());
            return;
        }
        if CASE != Some("b4neutral") {
            assert!(ports.set(true, 1, true, 32));
        }
        let (enabled, [l, r]) = check(&mut planes, 0, 3).unwrap();
        assert!(enabled);
        assert_eq!(l, planes[2]);
        assert_eq!(r, planes[if mono { 2 } else { 3 }]);
        assert!(check(&mut planes, 1, 3).is_err());
    }

    #[test]
    fn inactive_channels_still_need_buffers_silence_and_mask() {
        // All-zero CLAP buffer descriptors contain only integers and null
        // pointers; provide valid channel storage before constructing Audio.
        let mut inputs = unsafe { [std::mem::zeroed(); 1] };
        let mut key = [0.0f32; 3];
        let mut ptr = key.as_mut_ptr();
        let check = |inputs: &[_]| {
            let mut audio = unsafe { Audio::from_raw_buffers(inputs, &mut [], 2) };
            check_port(&mut audio, true, 0, 1, true, true)
        };
        assert!(check(&inputs[..0]).is_err());
        inputs[0].channel_count = 1;
        inputs[0].data32 = &mut ptr;
        assert!(check(&inputs).is_err());
        inputs[0].constant_mask = 1;
        assert!(check(&inputs).is_ok());
        key[1] = 0.5;
        assert!(check(&inputs).is_err());
        key[1] = 0.;
        key[2] = 1.;
        assert!(check(&inputs).is_ok());
        assert_eq!(key, [0., 0., 1.]);
    }

    #[cfg(feature = "instrument")]
    #[test]
    fn extra_outputs_are_distinct_and_must_be_cleared() {
        if CASE != Some("multi") {
            return;
        }
        let mut outputs = unsafe { [std::mem::zeroed(); 3] };
        let render = |outputs: &mut [_]| {
            let mut audio = unsafe { Audio::from_raw_buffers(&[], outputs, 2) };
            synth(&mut audio)
        };
        let mut samples = [[0.0f32; 2]; 5];
        assert!(render(&mut outputs[..0]).is_err());
        let mut pointers = samples.each_mut().map(|s| s.as_mut_ptr());
        for (i, (width, offset)) in [(2, 0), (1, 2), (2, 3)].into_iter().enumerate() {
            outputs[i].channel_count = width;
            outputs[i].data32 = unsafe { pointers.as_mut_ptr().add(offset) };
        }
        assert!(render(&mut outputs).is_ok());
        assert!(render(&mut outputs).is_err());
        assert_eq!(
            samples,
            [[0.; 2], [0.; 2], [0.125; 2], [0.25; 2], [-0.25; 2]]
        );
    }
}
