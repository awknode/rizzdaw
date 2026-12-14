//! Narrow Win32 bindings (mmdeviceapi.h, audioclient.h). No stream or
//! service interfaces are taken from CPAL or passed across threads.

use std::ffi::c_void;
use std::ptr::null_mut;

use super::{SharedPeriods, Unavailable, WaveFormat};

// GUID in memory: first three fields little-endian, final eight in order.
#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

const fn guid(value: u128) -> Guid {
    Guid(
        (value >> 96) as u32,
        (value >> 80) as u16,
        (value >> 64) as u16,
        (value as u64).to_be_bytes(),
    )
}

const ENUMERATOR: Guid = guid(0xbcde0395_e52f_467c_8e3d_c4579291692e);
const IID_ENUMERATOR: Guid = guid(0xa95664d2_9614_4f35_a746_de8db63617e6);
const IID_CLIENT: Guid = guid(0x1cb9ad4c_dbfa_4c32_b178_c2f568a703b2);
const IID_CLIENT3: Guid = guid(0x7ed4ee07_8e67_4cd4_8c1a_2b7a5987ad42);
const CLSCTX_ALL: u32 = 23;
type Raw = *mut c_void;

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoCreateInstance(
        class: &Guid,
        outer: Raw,
        context: u32,
        iid: &Guid,
        result: *mut Raw,
    ) -> i32;
    fn CoTaskMemFree(memory: Raw);
}

// Only the prefix through the last method used. Uncalled entries occupy
// pointer-sized slots in the COM ABI on both Win32 and Win64.
#[repr(C)]
struct Unknown {
    query_interface: unsafe extern "system" fn(Raw, &Guid, *mut Raw) -> i32,
    add_ref: usize,
    release: unsafe extern "system" fn(Raw) -> u32,
}

#[repr(C)]
struct Enumerator {
    base: Unknown,
    enum_and_default: [usize; 2],
    get_device: unsafe extern "system" fn(Raw, *const u16, *mut Raw) -> i32,
}

#[repr(C)]
struct Device {
    base: Unknown,
    activate: unsafe extern "system" fn(Raw, &Guid, u32, Raw, *mut Raw) -> i32,
}

#[repr(C)]
struct Client3 {
    base: Unknown,
    initialize_through_padding: [usize; 4],
    is_format_supported: unsafe extern "system" fn(Raw, i32, &WaveFormat, *mut Raw) -> i32,
    mix_format_through_service: [usize; 7],
    client2: [usize; 3],
    get_shared_mode_engine_period:
        unsafe extern "system" fn(Raw, &WaveFormat, *mut u32, *mut u32, *mut u32, *mut u32) -> i32,
}

struct Owned(Raw);

impl Owned {
    // SAFETY: caller must return one owned interface on S_OK.
    unsafe fn acquire(
        operation: &'static str,
        call: impl FnOnce(*mut Raw) -> i32,
    ) -> Result<Self, Unavailable> {
        let mut raw = null_mut();
        let hresult = call(&mut raw);
        if hresult != 0 || raw.is_null() {
            return Err(Unavailable::Windows { operation, hresult });
        }
        Ok(Self(raw))
    }

    // SAFETY: T must be the vtable prefix matching the acquired IID.
    unsafe fn table<T>(&self) -> &T {
        unsafe { &**self.0.cast::<*const T>() }
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: each acquired reference owns one Release; all interfaces
        // start with IUnknown, and releases stay on the acquiring thread.
        unsafe { (self.table::<Unknown>().release)(self.0) };
    }
}

pub(super) fn query(id: &str, wave: &WaveFormat) -> Result<SharedPeriods, Unavailable> {
    let id = id
        .parse::<cpal::DeviceId>()
        .map_err(|_| Unavailable::NotWasapi)?;
    if id.host() != cpal::HostId::Wasapi || id.id().contains('\0') {
        return Err(Unavailable::NotWasapi);
    }
    let wide: Vec<_> = id.id().encode_utf16().chain([0]).collect();
    // SAFETY: CPAL initialized COM on this control thread during the
    // immediately preceding default_output_config call. Reacquire by stable
    // endpoint ID, never the possibly changed default. Each vtable matches
    // its IID; all inputs and distinct out slots outlive the synchronous calls.
    unsafe {
        let devices = Owned::acquire("CoCreateInstance", |out| {
            CoCreateInstance(&ENUMERATOR, null_mut(), CLSCTX_ALL, &IID_ENUMERATOR, out)
        })?;
        let device = Owned::acquire("GetDevice", |out| {
            (devices.table::<Enumerator>().get_device)(devices.0, wide.as_ptr(), out)
        })?;
        let client = Owned::acquire("Activate", |out| {
            (device.table::<Device>().activate)(device.0, &IID_CLIENT, CLSCTX_ALL, null_mut(), out)
        })?;
        let client3 = Owned::acquire("QueryInterface(IAudioClient3)", |out| {
            (client.table::<Unknown>().query_interface)(client.0, &IID_CLIENT3, out)
        })?;
        let api = client3.table::<Client3>();
        let mut closest = null_mut();
        let hr = (api.is_format_supported)(client3.0, 0, wave, &mut closest);
        if !closest.is_null() {
            CoTaskMemFree(closest);
        }
        if hr == 1 {
            return Err(Unavailable::ClosestMatchOnly);
        }
        if hr != 0 {
            return Err(Unavailable::Windows {
                operation: "IsFormatSupported",
                hresult: hr,
            });
        }
        let (mut default, mut step, mut min, mut max) = (0, 0, 0, 0);
        let hr = (api.get_shared_mode_engine_period)(
            client3.0,
            wave,
            &mut default,
            &mut step,
            &mut min,
            &mut max,
        );
        if hr != 0 {
            return Err(Unavailable::Windows {
                operation: "GetSharedModeEnginePeriod",
                hresult: hr,
            });
        }
        SharedPeriods::new(default, step, min, max).ok_or(Unavailable::InvalidBounds)
    }
}
