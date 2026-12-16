//! Off-callback process diagnostics shared by the soak and WASAPI probes.
//! No device, COM apartment or stream is opened by these queries.
use std::{ffi::c_void, io};

// WinNT.h: HANDLE is a pointer, DWORD is unsigned 32-bit and BOOL is i32.
type Handle = *mut c_void;

// psapi.h PROCESS_MEMORY_COUNTERS_EX: two DWORDs then nine SIZE_Ts.
#[repr(C)]
#[derive(Default)]
struct Counters {
    size: u32,
    page_faults: u32,
    working_set_and_quotas: [usize; 8],
    private_usage: usize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> Handle;
    fn GetProcessHandleCount(process: Handle, count: *mut u32) -> i32;
    fn K32GetProcessMemoryInfo(process: Handle, out: *mut Counters, size: u32) -> i32;
}

/// Raw, process-wide count. The current process pseudo-handle needs no close.
pub fn handle_count() -> io::Result<u32> {
    let mut count = 0;
    // SAFETY: the pseudo-handle is valid and the DWORD is exclusively writable.
    if unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(count)
}

/// Private committed memory (PrivateUsage), in bytes, not the working set.
pub fn private_bytes() -> io::Result<u64> {
    let size = size_of::<Counters>() as u32;
    let mut counters = Counters {
        size,
        ..Default::default()
    };
    // SAFETY: the process pseudo-handle is valid and `size` describes the
    // entire writable C-layout EX buffer. Windows retains neither argument.
    if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(counters.private_usage as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_process_metrics_without_an_audio_endpoint() {
        assert_eq!(size_of::<Counters>(), 8 + 9 * size_of::<usize>());
        assert_eq!(
            std::mem::offset_of!(Counters, private_usage),
            8 + size_of::<[usize; 8]>()
        );
        assert!(private_bytes().unwrap() > 0);
        assert!(handle_count().unwrap() > 0);
    }
}
