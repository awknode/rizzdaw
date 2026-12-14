use super::*;

impl Plugin {
    // Main-thread callbacks only, never accessed by the processor.
    pub(super) fn invalidate(&self) {
        if let Some(handler) = self.layout.handler.borrow().as_ref() {
            unsafe { handler.restartComponent(RestartFlags_::kIoChanged) };
        }
    }

    // Component and controller intentionally speak the same 12-byte format.
    pub(super) fn save(&self, stream: Option<ComRef<'_, IBStream>>) -> tresult {
        let Some(stream) = stream else {
            return kInvalidArgument;
        };
        let mut bytes = [0u8; 12];
        bytes[..4].copy_from_slice(&self.class.tag);
        bytes[4..].copy_from_slice(&self.value().to_le_bytes());
        let mut size = 0;
        if unsafe { stream.write(bytes.as_mut_ptr().cast(), 12, &mut size) } == kResultOk
            && size == 12
        {
            kResultOk
        } else {
            kResultFalse
        }
    }

    pub(super) fn restore(&self, stream: Option<ComRef<'_, IBStream>>) -> tresult {
        let Some(stream) = stream else {
            return kInvalidArgument;
        };
        let mut bytes = [0u8; 12];
        let mut size = 0;
        if unsafe { stream.read(bytes.as_mut_ptr().cast(), 12, &mut size) } != kResultOk
            || size != 12
            || bytes[..4] != self.class.tag
        {
            return kResultFalse;
        }
        let mut value = [0; 8];
        value.copy_from_slice(&bytes[4..]);
        self.set_value(self.class.id, f64::from_le_bytes(value))
    }

    fn set_value(&self, id: ParamID, value: f64) -> tresult {
        if id != self.class.id || !(0.0..=1.0).contains(&value) {
            return kInvalidArgument;
        }
        self.param.store(value.to_bits(), Relaxed);
        kResultOk
    }
}

impl IEditControllerTrait for Plugin {
    unsafe fn setComponentState(&self, stream: *mut IBStream) -> tresult {
        self.restore(unsafe { ComRef::from_raw(stream) })
    }

    unsafe fn setState(&self, stream: *mut IBStream) -> tresult {
        self.restore(unsafe { ComRef::from_raw(stream) })
    }

    unsafe fn getState(&self, stream: *mut IBStream) -> tresult {
        self.save(unsafe { ComRef::from_raw(stream) })
    }

    unsafe fn getParameterCount(&self) -> i32 {
        1
    }

    unsafe fn getParameterInfo(&self, index: i32, info: *mut ParameterInfo) -> tresult {
        if index != 0 || info.is_null() {
            return kInvalidArgument;
        }
        unsafe {
            info.write(ParameterInfo {
                id: if self.class.case == Case::Remap && self.layout.switched.load(Relaxed) {
                    42
                } else {
                    self.class.id
                },
                title: wide(self.class.title),
                shortTitle: wide(self.class.title),
                units: wide(""),
                stepCount: 0,
                defaultNormalizedValue: DEFAULT,
                unitId: kRootUnitId,
                flags: ParameterInfo_::ParameterFlags_::kCanAutomate,
            })
        };
        kResultOk
    }

    unsafe fn getParamStringByValue(
        &self,
        id: ParamID,
        value: f64,
        text: *mut String128,
    ) -> tresult {
        if id != self.class.id || text.is_null() || !(0.0..=1.0).contains(&value) {
            return kInvalidArgument;
        }
        unsafe { text.write(wide(&value.to_string())) };
        kResultOk
    }

    unsafe fn getParamValueByString(
        &self,
        id: ParamID,
        text: *mut TChar,
        out: *mut f64,
    ) -> tresult {
        if id != self.class.id || text.is_null() || out.is_null() {
            return kInvalidArgument;
        }
        // The input may be shorter than String128; stop at the first NUL.
        let mut len = 0;
        while len < 128 && unsafe { *text.add(len) } != 0 {
            len += 1;
        }
        let units = unsafe { std::slice::from_raw_parts(text, len) };
        let Ok(value) = String::from_utf16_lossy(units).parse::<f64>() else {
            return kResultFalse;
        };
        if !(0.0..=1.0).contains(&value) {
            return kResultFalse;
        }
        unsafe { out.write(value) };
        kResultOk
    }

    unsafe fn normalizedParamToPlain(&self, id: ParamID, value: f64) -> f64 {
        if id == self.class.id && value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
    unsafe fn plainParamToNormalized(&self, id: ParamID, value: f64) -> f64 {
        unsafe { self.normalizedParamToPlain(id, value) }
    }
    unsafe fn getParamNormalized(&self, id: ParamID) -> f64 {
        if id == self.class.id {
            self.value()
        } else {
            0.0
        }
    }
    unsafe fn setParamNormalized(&self, id: ParamID, value: f64) -> tresult {
        let result = self.set_value(id, value);
        if result == kResultOk && self.class.case == Case::Remap {
            self.layout.switched.store(true, Relaxed);
            if let Some(handler) = self.layout.handler.borrow().as_ref() {
                unsafe { handler.restartComponent(RestartFlags_::kParamIDMappingChanged) };
            }
        }
        if result == kResultOk
            && self.class.case == Case::Restart
            && self.layout.active.load(Relaxed)
        {
            self.invalidate();
        }
        result
    }

    unsafe fn setComponentHandler(&self, callback: *mut IComponentHandler) -> tresult {
        if matches!(self.class.case, Case::Restart | Case::Remap) {
            self.layout
                .handler
                .replace(unsafe { ComRef::from_raw(callback) }.map(|h| h.to_com_ptr()));
        }
        kResultOk
    }
    unsafe fn createView(&self, _: FIDString) -> *mut IPlugView {
        null_mut()
    }
}
