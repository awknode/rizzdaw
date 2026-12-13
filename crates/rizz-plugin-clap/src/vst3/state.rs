//! Bounded, seekable IBStream for main-thread state calls only. Keep the
//! component and controller chunks separate, including absent vs empty.
use std::{ffi::c_void, ptr, sync::Mutex};

use rizz_core::plugin_api::PluginError;
use vst3::{
    Class, ComRef, ComWrapper,
    Steinberg::{
        IBStream, IBStreamTrait, ISizeableStream, ISizeableStreamTrait,
        Vst::{IComponent, IComponentTrait, IEditController, IEditControllerTrait},
        kInvalidArgument, kNotImplemented, kOutOfMemory, kResultFalse, kResultOk, tresult,
    },
};

const MAGIC: &[u8; 8] = b"RZV3ST\0\x01";
const MAX: usize = crate::MAX_INSTRUMENT_STATE_BYTES;
const ABSENT: u32 = u32::MAX;

struct Stream(Mutex<Buffer>);

struct Buffer {
    bytes: Vec<u8>,
    pos: usize,
    writable: bool,
    failed: bool,
}

impl Buffer {
    fn resize(&mut self, size: usize) -> bool {
        if !self.writable
            || size > MAX
            || self
                .bytes
                .try_reserve(size.saturating_sub(self.bytes.len()))
                .is_err()
        {
            self.failed = true;
            return false;
        }
        self.bytes.resize(size, 0);
        true
    }
}

impl Class for Stream {
    type Interfaces = (IBStream, ISizeableStream);
}

impl Stream {
    fn make(input: Option<&[u8]>) -> ComWrapper<Self> {
        ComWrapper::new(Self(Mutex::new(Buffer {
            bytes: input.unwrap_or_default().to_vec(),
            pos: 0,
            writable: input.is_none(),
            failed: false,
        })))
    }

    fn buffer(&self) -> std::sync::MutexGuard<'_, Buffer> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

// The caller supplies valid buffers of the requested length and writable
// result pointers (optional for transfers and seeks), per IBStream.
impl IBStreamTrait for Stream {
    unsafe fn read(&self, dst: *mut c_void, len: i32, got: *mut i32) -> tresult {
        let mut b = self.buffer();
        if len < 0 || (dst.is_null() && len != 0) {
            b.failed = true;
            return kInvalidArgument;
        }
        let n = (len as usize).min(b.bytes.len().saturating_sub(b.pos));
        if n > 0 {
            // SAFETY: n is bounded by both the input extent and remaining bytes.
            unsafe { ptr::copy_nonoverlapping(b.bytes.as_ptr().add(b.pos), dst.cast(), n) };
            b.pos += n;
        }
        if !got.is_null() {
            unsafe { got.write(n as i32) };
        }
        if n == 0 && len != 0 {
            kResultFalse
        } else {
            kResultOk
        }
    }

    unsafe fn write(&self, src: *mut c_void, len: i32, written: *mut i32) -> tresult {
        let mut b = self.buffer();
        if !written.is_null() {
            unsafe { written.write(0) };
        }
        if !b.writable || len < 0 || (src.is_null() && len != 0) {
            b.failed = true;
            return kInvalidArgument;
        }
        if len == 0 {
            return kResultOk;
        }
        let end = b.pos.saturating_add(len as usize);
        if end > b.bytes.len() && !b.resize(end) {
            return kOutOfMemory;
        }
        // SAFETY: the plugin has no access to the private Vec; space was
        // reserved above, including any gap after a forward seek.
        unsafe {
            ptr::copy_nonoverlapping(src.cast(), b.bytes.as_mut_ptr().add(b.pos), len as usize)
        };
        b.pos = end;
        if !written.is_null() {
            unsafe { written.write(len) };
        }
        kResultOk
    }

    unsafe fn seek(&self, offset: i64, mode: i32, result: *mut i64) -> tresult {
        let mut b = self.buffer();
        let base = match mode {
            0 => 0,
            1 => b.pos,
            2 => b.bytes.len(),
            _ => return kInvalidArgument,
        };
        let limit = if b.writable { MAX } else { b.bytes.len() };
        let pos = (base as i64).saturating_add(offset);
        if !(0..=limit as i64).contains(&pos) {
            b.failed = true;
            return kInvalidArgument;
        }
        b.pos = pos as usize;
        if !result.is_null() {
            unsafe { result.write(pos) };
        }
        kResultOk
    }

    unsafe fn tell(&self, pos: *mut i64) -> tresult {
        if pos.is_null() {
            return kInvalidArgument;
        }
        unsafe { pos.write(self.buffer().pos as i64) };
        kResultOk
    }
}

impl ISizeableStreamTrait for Stream {
    unsafe fn getStreamSize(&self, size: *mut i64) -> tresult {
        if size.is_null() {
            return kInvalidArgument;
        }
        unsafe { size.write(self.buffer().bytes.len() as i64) };
        kResultOk
    }

    unsafe fn setStreamSize(&self, size: i64) -> tresult {
        let mut b = self.buffer();
        if !b.resize(usize::try_from(size).unwrap_or(usize::MAX)) {
            return kInvalidArgument;
        }
        b.pos = b.pos.min(size as usize);
        kResultOk
    }
}

fn error(reason: &str) -> PluginError {
    PluginError::State(format!("VST3: {reason}"))
}

fn transfer(
    input: Option<&[u8]>,
    optional: bool,
    f: impl FnOnce(*mut IBStream) -> tresult,
) -> Result<Option<Vec<u8>>, PluginError> {
    let stream = Stream::make(input);
    let ptr = stream
        .to_com_ptr::<IBStream>()
        .ok_or_else(|| error("missing IBStream"))?;
    let result = f(ptr.as_ptr());
    let mut buffer = stream.buffer();
    if buffer.failed {
        return Err(error("invalid stream access or size limit exceeded"));
    }
    if optional && result == kNotImplemented {
        return Ok(None);
    }
    if result != kResultOk {
        return Err(error(&format!("state transfer failed ({result})")));
    }
    Ok(Some(std::mem::take(&mut buffer.bytes)))
}

fn encode(component: &[u8], editor: Option<&[u8]>) -> Result<Vec<u8>, PluginError> {
    let size = 16 + component.len() + editor.map_or(0, <[u8]>::len);
    if size > MAX {
        return Err(error("combined state exceeds 8 MiB"));
    }
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(component.len() as u32).to_le_bytes());
    out.extend_from_slice(&editor.map_or(ABSENT, |e| e.len() as u32).to_le_bytes());
    out.extend_from_slice(component);
    out.extend_from_slice(editor.unwrap_or_default());
    Ok(out)
}

fn decode(bytes: &[u8]) -> Option<(&[u8], Option<&[u8]>)> {
    if bytes.len() > MAX {
        return None;
    }
    let data = bytes.strip_prefix(MAGIC)?;
    let a = u32::from_le_bytes(data.get(..4)?.try_into().ok()?) as usize;
    let b = u32::from_le_bytes(data.get(4..8)?.try_into().ok()?);
    let (component, editor) = data.get(8..)?.split_at_checked(a)?;
    match b {
        ABSENT if editor.is_empty() => Some((component, None)),
        len if len as usize == editor.len() => Some((component, Some(editor))),
        _ => None,
    }
}

fn borrowed<T: vst3::Interface>(object: &T) -> ComRef<'_, T> {
    // SAFETY: the host owns the live interface for this borrow.
    unsafe { ComRef::from_raw_unchecked(ptr::from_ref(object).cast_mut()) }
}

pub(super) fn save(
    component: &IComponent,
    controller: Option<&IEditController>,
) -> Result<Vec<u8>, PluginError> {
    // SAFETY: synchronous main-thread calls with a fresh, retained IBStream.
    let data = transfer(None, false, |s| unsafe { borrowed(component).getState(s) })?
        .ok_or_else(|| error("missing component state"))?;
    let editor = match controller {
        Some(c) => transfer(None, true, |s| unsafe { borrowed(c).getState(s) })?,
        None => None,
    };
    encode(&data, editor.as_deref())
}

pub(super) fn sync_controller(
    component: &IComponent,
    controller: &IEditController,
) -> Result<(), PluginError> {
    // SAFETY: main-thread initialization. The component owns its defaults;
    // the second stream starts at zero for the controller's independent read.
    if let Some(data) = transfer(None, true, |s| unsafe { borrowed(component).getState(s) })? {
        transfer(Some(&data), true, |s| unsafe {
            borrowed(controller).setComponentState(s)
        })?;
    }
    Ok(())
}

pub(super) fn load(
    component: &IComponent,
    controller: Option<&IEditController>,
    bytes: &[u8],
) -> Result<(), PluginError> {
    let (data, editor) = decode(bytes).ok_or_else(|| error("invalid state envelope"))?;
    if editor.is_some() && controller.is_none() {
        return Err(error("missing controller"));
    }
    // SAFETY: deactivated instance; each reader starts at offset zero. Restore
    // processor state first, mirror it to the controller, then restore UI state.
    transfer(Some(data), false, |s| unsafe {
        borrowed(component).setState(s)
    })?;
    if let Some(c) = controller {
        transfer(Some(data), true, |s| unsafe {
            borrowed(c).setComponentState(s)
        })?;
        if let Some(bytes) = editor {
            transfer(Some(bytes), false, |s| unsafe { borrowed(c).setState(s) })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chunks_are_unambiguous_and_truncation_fails() {
        for ui in [None, Some(&b""[..]), Some(&b"ui"[..])] {
            let mut bytes = encode(b"audio", ui).unwrap();
            assert_eq!(decode(&bytes), Some((&b"audio"[..], ui)));
            for n in 0..bytes.len() {
                assert!(decode(&bytes[..n]).is_none());
            }
            bytes.push(0);
            assert!(decode(&bytes).is_none());
        }
    }
    #[test]
    fn stream_rewinds_and_rejects_ignored_write_errors() {
        let result = transfer(None, false, |p| unsafe {
            let s = ComRef::from_raw_unchecked(p);
            let mut payload = [1u8, 2, 3];
            assert_eq!(
                s.write(payload.as_mut_ptr().cast(), 3, ptr::null_mut()),
                kResultOk
            );
            assert_eq!(s.seek(-2, 2, ptr::null_mut()), kResultOk);
            s.write(payload.as_mut_ptr().cast(), 1, ptr::null_mut())
        })
        .unwrap();
        assert_eq!(result, Some(vec![1, 1, 3]));
        assert!(
            transfer(None, false, |p| unsafe {
                let s = ComRef::from_raw_unchecked(p);
                s.seek(i64::MAX, 1, ptr::null_mut());
                kResultOk
            })
            .is_err()
        );
    }
}
