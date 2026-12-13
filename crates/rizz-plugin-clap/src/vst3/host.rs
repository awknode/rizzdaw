//! VST3 UI-thread host context and private controller/component messages.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_void};
use std::ptr;

use vst3::Steinberg::{Vst::*, *};
use vst3::{Class, ComPtr, ComWrapper};

pub(super) struct Host;

impl Class for Host {
    type Interfaces = (IHostApplication,);
}

impl IHostApplicationTrait for Host {
    unsafe fn getName(&self, name: *mut String128) -> tresult {
        if name.is_null() {
            return kInvalidArgument;
        }
        let mut out = [0; 128];
        for (dest, unit) in out.iter_mut().zip("RizzDAW".encode_utf16()) {
            *dest = unit;
        }
        // SAFETY: VST3 supplies a writable String128.
        unsafe { name.write(out) };
        kResultOk
    }

    unsafe fn createInstance(
        &self,
        cid: *mut TUID,
        iid: *mut TUID,
        obj: *mut *mut c_void,
    ) -> tresult {
        if obj.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: host callback supplies two 16-byte IDs and a writable out
        // pointer. Only return owned COM references of the requested type.
        unsafe { obj.write(ptr::null_mut()) };
        if cid.is_null() || iid.is_null() {
            return kInvalidArgument;
        }
        let (class, interface) = unsafe { (*cid, *iid) };
        if class != interface {
            return kNoInterface;
        }
        let object = if class == IMessage_iid {
            ComWrapper::new(Message::default())
                .to_com_ptr::<IMessage>()
                .map(|p| p.into_raw().cast())
        } else if class == IAttributeList_iid {
            attributes().map(|p| p.into_raw().cast())
        } else {
            None
        };
        let Some(object) = object else {
            return kNoInterface;
        };
        unsafe { obj.write(object) };
        kResultOk
    }
}

fn attributes() -> Option<ComPtr<IAttributeList>> {
    ComWrapper::new(Attributes::default()).to_com_ptr()
}

struct Message {
    id: RefCell<CString>,
    attrs: Option<ComPtr<IAttributeList>>,
}

impl Default for Message {
    fn default() -> Self {
        Self {
            id: RefCell::default(),
            attrs: attributes(),
        }
    }
}

impl Class for Message {
    type Interfaces = (IMessage,);
}

impl IMessageTrait for Message {
    unsafe fn getMessageID(&self) -> FIDString {
        self.id.try_borrow().map_or(ptr::null(), |id| id.as_ptr())
    }

    unsafe fn setMessageID(&self, id: FIDString) {
        if !id.is_null()
            && let Ok(mut dest) = self.id.try_borrow_mut()
        {
            // SAFETY: SDK FIDString is NUL terminated. Copy before replacing.
            *dest = unsafe { CStr::from_ptr(id) }.to_owned();
        }
    }

    unsafe fn getAttributes(&self) -> *mut IAttributeList {
        // Borrowed for the lifetime of this message, no addRef.
        self.attrs.as_ref().map_or(ptr::null_mut(), ComPtr::as_ptr)
    }
}

enum Value {
    Int(i64),
    Float(f64),
    Text(Vec<u16>),
    Bytes(Vec<u8>),
}

#[derive(Default)]
struct Attributes(RefCell<HashMap<CString, Value>>);

impl Class for Attributes {
    type Interfaces = (IAttributeList,);
}

impl Attributes {
    unsafe fn put(&self, id: FIDString, value: Value) -> tresult {
        if id.is_null() {
            return kInvalidArgument;
        }
        let Ok(mut attrs) = self.0.try_borrow_mut() else {
            return kResultFalse;
        };
        // SAFETY: COM callers supply a NUL-terminated attribute ID.
        attrs.insert(unsafe { CStr::from_ptr(id) }.to_owned(), value);
        kResultOk
    }

    unsafe fn get(&self, id: FIDString, read: impl FnOnce(&Value) -> bool) -> tresult {
        if id.is_null() {
            return kInvalidArgument;
        }
        let Ok(attrs) = self.0.try_borrow() else {
            return kResultFalse;
        };
        // SAFETY: same ID contract as put.
        if attrs.get(unsafe { CStr::from_ptr(id) }).is_some_and(read) {
            kResultOk
        } else {
            kResultFalse
        }
    }
}

// SAFETY for all methods: the SDK supplies valid IDs and correctly typed
// pointers for the specified lengths. All calls are synchronous on the UI
// thread. Copy inputs, and only lend owned binary data until replacement.
impl IAttributeListTrait for Attributes {
    unsafe fn setInt(&self, id: FIDString, value: i64) -> tresult {
        unsafe { self.put(id, Value::Int(value)) }
    }

    unsafe fn getInt(&self, id: FIDString, value: *mut i64) -> tresult {
        if value.is_null() {
            return kInvalidArgument;
        }
        unsafe {
            self.get(id, |v| {
                let Value::Int(n) = v else {
                    return false;
                };
                value.write(*n);
                true
            })
        }
    }

    unsafe fn setFloat(&self, id: FIDString, value: f64) -> tresult {
        unsafe { self.put(id, Value::Float(value)) }
    }

    unsafe fn getFloat(&self, id: FIDString, value: *mut f64) -> tresult {
        if value.is_null() {
            return kInvalidArgument;
        }
        unsafe {
            self.get(id, |v| {
                let Value::Float(n) = v else {
                    return false;
                };
                value.write(*n);
                true
            })
        }
    }

    unsafe fn setString(&self, id: FIDString, text: *const TChar) -> tresult {
        if text.is_null() {
            return kInvalidArgument;
        }
        unsafe {
            for len in 0..65536 {
                if *text.add(len) == 0 {
                    return self.put(
                        id,
                        Value::Text(std::slice::from_raw_parts(text, len).to_vec()),
                    );
                }
            }
        }
        kResultFalse
    }

    unsafe fn getString(&self, id: FIDString, text: *mut TChar, size: u32) -> tresult {
        if text.is_null() || size < 2 {
            return kInvalidArgument;
        }
        unsafe {
            self.get(id, |v| {
                let Value::Text(s) = v else {
                    return false;
                };
                let len = s.len().min(size as usize / 2 - 1);
                ptr::copy_nonoverlapping(s.as_ptr(), text, len);
                text.add(len).write(0);
                true
            })
        }
    }

    unsafe fn setBinary(&self, id: FIDString, data: *const c_void, size: u32) -> tresult {
        if data.is_null() || size > 64 * 1024 * 1024 {
            return kInvalidArgument;
        }
        unsafe {
            let bytes = std::slice::from_raw_parts(data.cast::<u8>(), size as usize);
            self.put(id, Value::Bytes(bytes.to_vec()))
        }
    }

    unsafe fn getBinary(&self, id: FIDString, data: *mut *const c_void, size: *mut u32) -> tresult {
        if data.is_null() || size.is_null() {
            return kInvalidArgument;
        }
        unsafe {
            self.get(id, |v| {
                let Value::Bytes(bytes) = v else {
                    return false;
                };
                data.write(bytes.as_ptr().cast());
                size.write(bytes.len() as u32);
                true
            })
        }
    }
}

#[cfg(test)]
#[test]
fn messages_own_attributes_and_respect_byte_counts() {
    let mut object = ptr::null_mut();
    // SAFETY: all SDK input buffers are terminated and outputs valid.
    unsafe {
        let mut iid = IMessage_iid;
        let mut cid = iid;
        assert_eq!(
            Host.createInstance(&mut cid, &mut iid, &mut object),
            kResultOk
        );
        let message = ComPtr::<IMessage>::from_raw(object.cast()).unwrap();
        let attrs = vst3::ComRef::from_raw(message.getAttributes())
            .unwrap()
            .to_com_ptr();
        drop(message);
        let key = c"name".as_ptr();
        assert_eq!(attrs.setString(key, [65, 66, 0].as_ptr()), kResultOk);
        let mut out = [9; 3];
        assert_eq!(attrs.getString(key, out.as_mut_ptr(), 4), kResultOk);
        assert_eq!(out, [65, 0, 9]);
        assert_ne!(attrs.getInt(key, &mut 0), kResultOk);
    }
}
