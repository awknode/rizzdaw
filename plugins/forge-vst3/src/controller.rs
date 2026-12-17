use super::*;

fn recipe_identity_json(name: &str) -> Option<serde_json::Value> {
    let identity = recipes::identity(name)?;
    Some(serde_json::json!({
        "name": identity.name,
        "revision": identity.revision,
        "catalog_version": identity.catalog_version,
    }))
}

fn recipe_identities_json(patch: &str) -> Option<serde_json::Value> {
    let [osc1, osc2] = table_references(patch).ok()?;
    Some(serde_json::json!({
        "osc1": recipe_identity_json(&osc1)?,
        "osc2": recipe_identity_json(&osc2)?,
    }))
}

fn validate_recipe_identities(
    state: &serde_json::Value,
    patch: &str,
) -> Result<RecipeStateClass, ()> {
    let actual = table_references(patch).map_err(|_| ())?;
    let Some(recipes_field) = state.get("recipes") else {
        // Older v1 envelopes predate portable recipe identity. They are not
        // malformed, but they are compatibility/legacy state rather than proof
        // of exact recipe-revision parity.
        return Ok(RecipeStateClass::Legacy);
    };
    let entries = recipes_field.as_object().ok_or(())?;
    if entries.len() != 2 {
        return Err(());
    }
    for (slot, actual_name) in [("osc1", &actual[0]), ("osc2", &actual[1])] {
        let entry = entries.get(slot).and_then(|v| v.as_object()).ok_or(())?;
        if entry.len() != 3 {
            return Err(());
        }
        let name = entry.get("name").and_then(|v| v.as_str()).ok_or(())?;
        let revision = entry
            .get("revision")
            .and_then(|v| v.as_u64())
            .and_then(|v| u32::try_from(v).ok())
            .ok_or(())?;
        let catalog_version = entry
            .get("catalog_version")
            .and_then(|v| v.as_u64())
            .and_then(|v| u32::try_from(v).ok())
            .ok_or(())?;
        if name != actual_name {
            return Err(());
        }
        let identity = recipes::identity(name).ok_or(())?;
        // Only exact current semantic revisions are canonical restores. There
        // is no owner-approved migration mapping yet, so unknown or differing
        // revisions are rejected instead of silently claiming parity.
        if revision != identity.revision || catalog_version != CATALOG_VERSION {
            return Err(());
        }
    }
    Ok(RecipeStateClass::Exact)
}

impl Plugin {
    pub(super) fn replace_patch(&self, patch: String, params: [f64; PARAM_COUNT]) -> bool {
        let values = std::array::from_fn(|index| normalized(index, params[index]));
        let Ok(mut control) = self.control.lock() else {
            return false;
        };
        self.reclaim_retired();
        match control.prepare_generation(&patch, values) {
            Ok(prepared) => {
                // Only a fully validated/prepared replacement may become the
                // current patch. Failed preparation leaves the existing patch,
                // bank and render generation untouched.
                control.patch_json = patch;
                control.dirty = true;
                control.recipe_state = RecipeStateClass::Exact;
                // Publish the render and parameter bank as one generation. Until
                // audio reaches the next block boundary it keeps writing automation
                // only to the outgoing bank captured with the outgoing render.
                self.publish_generation(&mut control, prepared);
                true
            }
            Err(()) => false,
        }
    }

    /// Select a canonical factory preset for editor/program control. This is
    /// control-thread only and uses the same prepared render handoff as state
    /// restore; it never mutates audio-owned render state directly.
    pub(super) fn select_factory_preset(&self, name: &str) -> bool {
        let Some((program, preset)) = presets::ALL
            .iter()
            .enumerate()
            .find(|(_, preset)| preset.name == name)
        else {
            return false;
        };
        let patch = preset.patch_json();
        let mut params = patch_parameters(&patch);
        params[PROGRAM] = normalized_program(program);
        self.replace_patch(patch, params)
    }

    pub(super) fn save(&self, stream: Option<ComRef<'_, IBStream>>) -> tresult {
        let Some(stream) = stream else {
            return kInvalidArgument;
        };
        let Ok(control) = self.control.lock() else {
            return kResultFalse;
        };
        let params = std::array::from_fn::<f64, PARAM_COUNT, _>(|i| {
            f64::from_bits(control.current_params.values[i].load(Relaxed))
        });
        let patch = control.patch_json.clone();
        let recipe_state = control.recipe_state;
        self.reclaim_retired();
        drop(control);
        let recipes = if recipe_state == RecipeStateClass::Exact {
            let Some(recipes) = recipe_identities_json(&patch) else {
                return kResultFalse;
            };
            Some(recipes)
        } else {
            None
        };
        let mut state = serde_json::Map::new();
        state.insert("version".into(), serde_json::json!(1));
        state.insert("patch".into(), serde_json::json!(patch));
        state.insert("params".into(), serde_json::json!(params));
        if let Some(recipes) = recipes {
            state.insert("recipes".into(), recipes);
        }
        let state = serde_json::Value::Object(state).to_string();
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
        // Validate exact portable recipe identity before canonical patch
        // preparation and before any live state can be replaced. Whole-field
        // absence is legacy compatibility state, not proof of exact parity.
        let Ok(recipe_state) = validate_recipe_identities(&state, patch) else {
            return kResultFalse;
        };
        // replace_patch validates and prepares through the canonical binder
        // before changing any live state.
        if self.replace_patch(patch.to_owned(), values) {
            if let Ok(mut control) = self.control.lock() {
                control.recipe_state = recipe_state;
            }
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
        use ParameterInfo_::ParameterFlags_ as ParameterFlags;
        let (title, units, steps, flags) = match index {
            0..=6 => {
                let d = &DESCRIPTORS[index];
                (d.key, d.unit, 0, ParameterFlags::kCanAutomate)
            }
            WHEEL => ("Mod Wheel", "", 0, ParameterFlags::kCanAutomate),
            PRESSURE => ("Channel Pressure", "", 0, ParameterFlags::kCanAutomate),
            BEND => ("Pitch Bend", "", 0, ParameterFlags::kCanAutomate),
            SUSTAIN => ("Sustain Pedal", "", 1, 0),
            ALL_NOTES_OFF => ("All Notes Off", "", 1, 0),
            PANIC => ("All Sound Off", "", 1, 0),
            PROGRAM => (
                "Factory Program",
                "",
                program_steps(),
                ParameterFlags::kIsList | ParameterFlags::kIsProgramChange,
            ),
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
                flags,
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
            PROGRAM => presets::ALL[program_index_for_normalized(value)]
                .name
                .to_owned(),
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
        if index == PROGRAM
            && let Some(program) = presets::ALL
                .iter()
                .position(|preset| preset.name == text.trim())
        {
            unsafe { out.write(normalized_program(program)) };
            return kResultOk;
        }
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
            Some(PROGRAM) => program_index_for_normalized(value) as f64,
            Some(_) => value.clamp(0., 1.),
            None => 0.,
        }
    }

    unsafe fn plainParamToNormalized(&self, id: ParamID, value: f64) -> f64 {
        match param_index(id) {
            Some(index @ 0..=6) => DESCRIPTORS[index].normalize(value).unwrap_or(0.),
            Some(PROGRAM) => {
                normalized_program((value.round() as usize).min(program_count().saturating_sub(1)))
            }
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
        if index == PROGRAM {
            let program = program_index_for_normalized(value);
            return if self.select_factory_preset(presets::ALL[program].name) {
                kResultOk
            } else {
                kResultFalse
            };
        }
        let Ok(control) = self.control.lock() else {
            return kResultFalse;
        };
        control.current_params.values[index].store(value.to_bits(), Relaxed);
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

unsafe fn same_c_string(
    left: vst3::Steinberg::Vst::CString,
    right: vst3::Steinberg::Vst::CString,
) -> bool {
    if left.is_null() || right.is_null() {
        return false;
    }
    let mut index = 0;
    loop {
        let a = unsafe { *left.add(index) };
        let b = unsafe { *right.add(index) };
        if a != b {
            return false;
        }
        if a == 0 {
            return true;
        }
        index += 1;
        if index >= 4096 {
            return false;
        }
    }
}

fn valid_program(list_id: ProgramListID, program_index: i32) -> bool {
    list_id == PROGRAM_LIST_ID && (0..program_count() as i32).contains(&program_index)
}

impl IUnitInfoTrait for Plugin {
    unsafe fn getUnitCount(&self) -> i32 {
        1
    }

    unsafe fn getUnitInfo(&self, unit_index: i32, info: *mut UnitInfo) -> tresult {
        if unit_index != 0 || info.is_null() {
            return kInvalidArgument;
        }
        unsafe {
            info.write(UnitInfo {
                id: kRootUnitId,
                parentUnitId: kNoParentUnitId,
                name: wide("Forge"),
                programListId: PROGRAM_LIST_ID,
            })
        };
        kResultOk
    }

    unsafe fn getProgramListCount(&self) -> i32 {
        1
    }

    unsafe fn getProgramListInfo(&self, list_index: i32, info: *mut ProgramListInfo) -> tresult {
        if list_index != 0 || info.is_null() {
            return kInvalidArgument;
        }
        unsafe {
            info.write(ProgramListInfo {
                id: PROGRAM_LIST_ID,
                name: wide("Factory Presets"),
                programCount: program_count() as i32,
            })
        };
        kResultOk
    }

    unsafe fn getProgramName(
        &self,
        list_id: ProgramListID,
        program_index: i32,
        name: *mut String128,
    ) -> tresult {
        if !valid_program(list_id, program_index) || name.is_null() {
            return kInvalidArgument;
        }
        unsafe { name.write(wide(presets::ALL[program_index as usize].name)) };
        kResultOk
    }

    unsafe fn getProgramInfo(
        &self,
        list_id: ProgramListID,
        program_index: i32,
        attribute_id: vst3::Steinberg::Vst::CString,
        attribute_value: *mut String128,
    ) -> tresult {
        if !valid_program(list_id, program_index) || attribute_value.is_null() {
            return kInvalidArgument;
        }
        let preset = &presets::ALL[program_index as usize];
        let value = if unsafe { same_c_string(attribute_id, PresetAttributes::kName) } {
            preset.name
        } else if unsafe { same_c_string(attribute_id, PresetAttributes::kInstrument) } {
            "Synth"
        } else if unsafe { same_c_string(attribute_id, PresetAttributes::kStyle) } {
            preset.genre
        } else if unsafe { same_c_string(attribute_id, PresetAttributes::kCharacter) } {
            preset.character
        } else {
            return kResultFalse;
        };
        unsafe { attribute_value.write(wide(value)) };
        kResultOk
    }

    unsafe fn hasProgramPitchNames(&self, list_id: ProgramListID, program_index: i32) -> tresult {
        if !valid_program(list_id, program_index) {
            return kInvalidArgument;
        }
        kResultFalse
    }

    unsafe fn getProgramPitchName(
        &self,
        list_id: ProgramListID,
        program_index: i32,
        _: i16,
        _: *mut String128,
    ) -> tresult {
        if !valid_program(list_id, program_index) {
            return kInvalidArgument;
        }
        kResultFalse
    }

    unsafe fn getSelectedUnit(&self) -> UnitID {
        kRootUnitId
    }

    unsafe fn selectUnit(&self, unit_id: UnitID) -> tresult {
        if unit_id == kRootUnitId {
            kResultOk
        } else {
            kInvalidArgument
        }
    }

    unsafe fn getUnitByBus(
        &self,
        media: MediaType,
        dir: BusDirection,
        bus_index: i32,
        _: i32,
        unit_id: *mut UnitID,
    ) -> tresult {
        if unit_id.is_null() {
            return kInvalidArgument;
        }
        let valid = bus_index == 0
            && ((media == AUDIO && dir == OUTPUT) || (media == EVENT && dir == INPUT));
        if !valid {
            return kResultFalse;
        }
        unsafe { unit_id.write(kRootUnitId) };
        kResultOk
    }

    unsafe fn setUnitProgramData(&self, _: i32, _: i32, _: *mut IBStream) -> tresult {
        // The program list is an immutable factory preset pool. Modified
        // patches live in component/session state, not in factory list items.
        kResultFalse
    }
}
