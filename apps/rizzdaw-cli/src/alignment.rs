use std::ffi::OsString;
use std::path::Path;

use rizz_engine::alignment::align_wavs;
use serde_json::json;

pub(crate) fn run(args: &[OsString]) -> u8 {
    let [reference, recorded] = args else {
        println!(
            "{}",
            json!({"ok":false,"error":{
                "code":"usage", "message":"Usage: rizzdaw-cli align <reference.wav> <recorded.wav>"
            }})
        );
        return crate::EXIT_USAGE;
    };
    match align_wavs(Path::new(reference), Path::new(recorded)) {
        Ok(found) => {
            println!(
                "{}",
                json!({
                    "ok":true,
                    "lag_frames":found.lag_frames,
                    "sample_rate":found.sample_rate,
                    "lag_ms":found.lag_ms(),
                    "correction_ms":found.correction_ms(),
                    "confidence":found.confidence,
                    "inverted":found.inverted,
                })
            );
            crate::EXIT_OK
        }
        Err(error) => {
            println!(
                "{}",
                json!({"ok":false,"error":{
                    "code":error, "message":error.to_string()
                }})
            );
            crate::EXIT_IO_ERROR
        }
    }
}
