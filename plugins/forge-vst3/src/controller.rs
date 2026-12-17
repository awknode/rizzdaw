use super::*;

impl Plugin {
    pub(super) fn replace_patch(&self, patch: String, params: [f64; PARAM_COUNT]) -> bool {
        for (index, value) in params.into_iter().enumerate() {
            self.params[index].store(normalized(index, value).to_bits(), Relaxed);
        }
        self.reclaim_retired();
        let Ok(mut control) = self.control.lock() else {
            return false;
        };
        control.patch_json = patch;
        control.dirty = true;
        if control.sample_rate == 0 || control.maxblock == 0 {
            return true;
        }
        match control.prepare_render() {
            Ok(prepared) => {
                self.publish_render(prepared);
                true
            }
            Err(()) => false,
        }
    }

    /// Select a canonical factory preset for editor/program control. This is
    /// control-thread only and uses the same prepared render handoff as state
    /// restore; it never mutates audio-owned render state directly.
    #[allow(dead_code)] // Used by the editor harness now and IPlugView binding next.
    pub(super) fn select_factory_preset(&self, name: &str) -> bool {
        let Some(preset) = presets::find(name) else {
            return false;
        };
        let patch = preset.patch_json();
        let params = patch_parameters(&patch);
        self.replace_patch(patch, params)
    }

    pub(super) fn save(&self, stream: Option<ComRef<'_, IBStream>>) -> tresult {
        let Some(stream) = stream else {
            return kInvalidArgument;
        };
        let params = std::array::from_fn::<f64, PARAM_COUNT, _>(|i| self.value(i));
        let Ok(control) = self.control.lock() else {
            return kResultFalse;
        };
        let patch = control.patch_json.clone();
        drop(control);
        self.reclaim_retired();
        let state = serde_json::json!({
            "version": 1,
            "patch": patch,
            "params": params,
        })
        .to_string();
        let mut bytes = state.into_bytes();
        let mut written = 0;
        if unsafe { stream.write(bytes.as_mut_ptr().cast(), bytes.len() as i32, &mut written) }
            == kResultOk
            && written == bytes.len() as i32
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
        let mut bytes = Vec::new();
        loop {
            let mut chunk = [0u8; 4096];
            let mut size = 0;
            let result = unsafe { stream.read(chunk.as_mut_ptr().cast(), 4096, &mut size) };
            if result != kResultOk {
                // Steinberg streams report end-of-file as kResultFalse with a
                // zero byte count rather than as a successful short read.
                if size == 0 {
                    break;
                }
                return kResultFalse;
            }
            if size <= 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..size as usize]);
            if bytes.len() > 192 * 1024 {
                return kResultFalse;
            }
        }
        let Ok(state) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            return kResultFalse;
        };
        if state.get("version").and_then(|v| v.as_u64()) != Some(1) {
            return kResultFalse;
        }
        let Some(patch) = state
            .get("patch")
            .and_then(|v| v.as_str())
            .filter(|s| s.len() <= 128 * 1024)
        else {
            return kResultFalse;
        };
        let mut values = patch_parameters(patch);
        let Some(saved) = state.get("params").and_then(|v| v.as_array()) else {
            return kResultFalse;
        };
        if saved.len() > PARAM_COUNT {
            return kResultFalse;
        }
        for (index, value) in saved.iter().enumerate() {
            let Some(value) = value.as_f64().filter(|v| (0.0..=1.0).contains(v)) else {
                return kResultFalse;
            };
            values[index] = value;
        }
        // Validate through the canonical patch binder before changing any live state.
        let valid = self
            .control
            .lock()
            .map(|mut control| control.banks.bind(patch).is_ok())
            .unwrap_or(false);
        if !valid {
            return kResultFalse;
        }
        if self.replace_patch(patch.to_owned(), values) {
            kResultOk
        } else {
            kResultFalse
        }
    }
}

impl IComponentTrait for Plugin {
    unsafe fn getControllerClassId(&self, _: *mut TUID) -> tresult {
        kResultFalse
    }

    unsafe fn setIoMode(&self, _: IoMode) -> tresult {
        kResultOk
    }

    unsafe fn getBusCount(&self, media: MediaType, dir: BusDirection) -> i32 {
        match (media, dir) {
            (AUDIO, INPUT) => 0,
            (AUDIO, OUTPUT) => 1,
            (EVENT, INPUT) => 1,
            _ => 0,
        }
    }

    unsafe fn getBusInfo(
        &self,
        media: MediaType,
        dir: BusDirection,
        index: i32,
        info: *mut BusInfo,
    ) -> tresult {
        if info.is_null() || index != 0 {
            return kInvalidArgument;
        }
        let (name, channels) = match (media, dir) {
            (AUDIO, OUTPUT) => ("Stereo Out", 2),
            (EVENT, INPUT) => ("Notes", 16),
            _ => return kInvalidArgument,
        };
        unsafe {
            info.write(BusInfo {
                mediaType: media,
                direction: dir,
                channelCount: channels,
                name: wide(name),
                busType: BusTypes_::kMain as i32,
                flags: DEFAULT_ACTIVE,
            })
        };
        kResultOk
    }

    unsafe fn getRoutingInfo(&self, _: *mut RoutingInfo, _: *mut RoutingInfo) -> tresult {
        kNotImplemented
    }

    unsafe fn activateBus(
        &self,
        media: MediaType,
        dir: BusDirection,
        index: i32,
        state: TBool,
    ) -> tresult {
        if index != 0 || self.active.load(Relaxed) {
            return kInvalidArgument;
        }
        match (media, dir) {
            (AUDIO, OUTPUT) => self.audio_out.store(state != 0, Relaxed),
            (EVENT, INPUT) => self.events_in.store(state != 0, Relaxed),
            _ => return kInvalidArgument,
        }
        if state == 0 {
            self.request_live_reset();
        }
        kResultOk
    }

    unsafe fn setActive(&self, state: TBool) -> tresult {
        self.active.store(state != 0, Relaxed);
        if state == 0 {
            self.processing.store(false, Relaxed);
            self.request_live_reset();
        }
        kResultOk
    }

    unsafe fn setState(&self, stream: *mut IBStream) -> tresult {
        if self.active.load(Relaxed) {
            return kResultFalse;
        }
        self.restore(unsafe { ComRef::from_raw(stream) })
    }

    unsafe fn getState(&self, stream: *mut IBStream) -> tresult {
        self.save(unsafe { ComRef::from_raw(stream) })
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
        PARAM_COUNT as i32
    }

    unsafe fn getParameterInfo(&self, index: i32, info: *mut ParameterInfo) -> tresult {
        let Some(index) = usize::try_from(index).ok().filter(|&i| i < PARAM_COUNT) else {
            return kInvalidArgument;
        };
        if info.is_null() {
            return kInvalidArgument;
        }
        let (title, units, steps, automate) = match index {
            0..=6 => {
                let d = &DESCRIPTORS[index];
                (d.key, d.unit, 0, true)
            }
            WHEEL => ("Mod Wheel", "", 0, true),
            PRESSURE => ("Channel Pressure", "", 0, true),
            BEND => ("Pitch Bend", "", 0, true),
            SUSTAIN => ("Sustain Pedal", "", 1, false),
            ALL_NOTES_OFF => ("All Notes Off", "", 1, false),
            PANIC => ("All Sound Off", "", 1, false),
            _ => unreachable!(),
        };
        let patch_default = if index <= 6 {
            self.control
                .lock()
                .map(|control| patch_parameters(&control.patch_json)[index])
                .unwrap_or_else(|_| default_normalized(index))
        } else {
            default_normalized(index)
        };
        unsafe {
            info.write(ParameterInfo {
                id: PARAM_IDS[index],
                title: wide(title),
                shortTitle: wide(title),
                units: wide(units),
                stepCount: steps,
                defaultNormalizedValue: patch_default,
                unitId: kRootUnitId,
                flags: if automate {
                    ParameterInfo_::ParameterFlags_::kCanAutomate
                } else {
                    0
                },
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
        let Some(index) = param_index(id).filter(|_| (0.0..=1.0).contains(&value)) else {
            return kInvalidArgument;
        };
        if text.is_null() {
            return kInvalidArgument;
        }
        let shown = match index {
            0..=6 => DESCRIPTORS[index]
                .denormalize(value)
                .map(|v| format!("{v:.3}"))
                .unwrap_or_else(|| value.to_string()),
            BEND => format!("{:+.1}%", (value * 2. - 1.) * 100.),
            SUSTAIN | ALL_NOTES_OFF | PANIC => if value >= 0.5 { "On" } else { "Off" }.to_owned(),
            _ => format!("{:.1}%", value * 100.),
        };
        unsafe { text.write(wide(&shown)) };
        kResultOk
    }

    unsafe fn getParamValueByString(
        &self,
        id: ParamID,
        text: *mut TChar,
        out: *mut f64,
    ) -> tresult {
        let Some(index) = param_index(id) else {
            return kInvalidArgument;
        };
        if text.is_null() || out.is_null() {
            return kInvalidArgument;
        }
        let mut len = 0;
        while len < 128 && unsafe { *text.add(len) } != 0 {
            len += 1;
        }
        let units = unsafe { std::slice::from_raw_parts(text, len) };
        let text = String::from_utf16_lossy(units);
        let cleaned = text.trim().trim_end_matches('%');
        let Ok(value) = cleaned.parse::<f64>() else {
            return kResultFalse;
        };
        let normalized = if index <= 6 {
            DESCRIPTORS[index]
                .normalize(value)
                .or(Some(value).filter(|v| (0.0..=1.0).contains(v)))
        } else if text.contains('%') {
            Some(value / 100.)
        } else {
            Some(value)
        };
        let Some(value) = normalized.filter(|v| (0.0..=1.0).contains(v)) else {
            return kResultFalse;
        };
        unsafe { out.write(value) };
        kResultOk
    }

    unsafe fn normalizedParamToPlain(&self, id: ParamID, value: f64) -> f64 {
        match param_index(id) {
            Some(index @ 0..=6) => DESCRIPTORS[index]
                .denormalize(value.clamp(0., 1.))
                .unwrap_or(0.),
            Some(_) => value.clamp(0., 1.),
            None => 0.,
        }
    }

    unsafe fn plainParamToNormalized(&self, id: ParamID, value: f64) -> f64 {
        match param_index(id) {
            Some(index @ 0..=6) => DESCRIPTORS[index].normalize(value).unwrap_or(0.),
            Some(_) => value.clamp(0., 1.),
            None => 0.,
        }
    }

    unsafe fn getParamNormalized(&self, id: ParamID) -> f64 {
        param_index(id).map_or(0., |index| self.value(index))
    }

    unsafe fn setParamNormalized(&self, id: ParamID, value: f64) -> tresult {
        let Some(index) = param_index(id) else {
            return kInvalidArgument;
        };
        if !(0.0..=1.0).contains(&value) {
            return kInvalidArgument;
        }
        self.params[index].store(value.to_bits(), Relaxed);
        kResultOk
    }

    unsafe fn setComponentHandler(&self, handler: *mut IComponentHandler) -> tresult {
        let handler = if handler.is_null() {
            None
        } else {
            unsafe { ComRef::from_raw(handler) }.map(|ptr| ptr.to_com_ptr())
        };
        *self.component_handler.lock().unwrap() = handler;
        kResultOk
    }

    unsafe fn createView(&self, _: FIDString) -> *mut IPlugView {
        null_mut()
    }
}
