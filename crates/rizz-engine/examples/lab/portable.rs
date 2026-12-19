//! Inputs in sixteenths, MIDI-1 velocities. Integer ticks only. No pedal or
//! automation here: the older Studio score API does not accept live events.
pub const NOTES: [(u32, u32, u8, u8); 8] = [
    (0, 6, 38, 104),
    (6, 7, 38, 55),
    (8, 11, 45, 113),
    (10, 16, 50, 93),
    (11, 16, 53, 79),
    (12, 16, 57, 85),
    (17, 20, 48, 106),
    (19, 24, 38, 119),
];
pub const END: u32 = 40;

pub fn frame(hz: u32, step: u32) -> i64 {
    (i64::from(step) * i64::from(hz) + 4) / 8
}

pub fn schedule(hz: u32) -> String {
    let notes = NOTES
        .into_iter()
        .enumerate()
        .map(|(id, (on, off, pitch, v))| {
            serde_json::json!({
                "note_id":id,"on":frame(hz,on),"off":frame(hz,off),"tick":on*240,"pitch":pitch,
                "velocity_midi":v,"velocity":f32::from(v)/127.
            })
        })
        .collect::<Vec<_>>();
    serde_json::json!({"version":1,"fixture":"portable","hz":hz,"frames":frame(hz,END),
        "channel":0,"transport":[{"frame":0,"bpm":120,"ppq":0}],"notes":notes,
        "sustain":[],"linear_normalized":{}})
    .to_string()
}
