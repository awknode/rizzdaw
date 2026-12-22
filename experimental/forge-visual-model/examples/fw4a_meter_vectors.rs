use rizz_forge_visual_model::{
    EQ8_RESPONSE_BINS, FW4A_SAMPLE_RATES, eq8_meter_frequency_hz, measure_dynamics_meter_vector,
    measure_eq8_meter_vector,
};

fn fnum(value: f32) -> String {
    format!("{value:?}")
}

fn array3(values: &[f32; 3]) -> String {
    format!(
        "[{},{},{}]",
        fnum(values[0]),
        fnum(values[1]),
        fnum(values[2])
    )
}

fn signs(values: &[i8; 3]) -> String {
    format!("[{},{},{}]", values[0], values[1], values[2])
}

fn eq_rows() -> String {
    let mut rows = Vec::new();
    for rate in FW4A_SAMPLE_RATES {
        let vector = measure_eq8_meter_vector(rate).expect("EQ8 vector");
        let meters = vector
            .meter_db
            .iter()
            .map(|value| fnum(*value))
            .collect::<Vec<_>>()
            .join(",");
        let frequencies = (0..EQ8_RESPONSE_BINS)
            .map(|band| fnum(eq8_meter_frequency_hz(band).expect("frequency")))
            .collect::<Vec<_>>()
            .join(",");
        rows.push(format!(
            "{{\"sampleRate\":{},\"binCount\":{},\"firstFrequencyHz\":{},\"lastFrequencyHz\":{},\"minLogRatio\":{},\"maxLogRatio\":{},\"allFinite\":{},\"meterAtBinCountUnavailable\":{},\"maxAbsDirectDelta\":{},\"frequencyHz\":[{}],\"meterDb\":[{}]}}",
            rate,
            EQ8_RESPONSE_BINS,
            fnum(vector.first_frequency_hz),
            fnum(vector.last_frequency_hz),
            fnum(vector.min_log_ratio),
            fnum(vector.max_log_ratio),
            vector.all_finite,
            vector.meter_at_bin_count_unavailable,
            fnum(vector.max_abs_direct_delta),
            frequencies,
            meters,
        ));
    }
    rows.join(",")
}

fn dynamics_rows() -> String {
    let mut rows = Vec::new();
    for rate in FW4A_SAMPLE_RATES {
        let vector = measure_dynamics_meter_vector(rate).expect("dynamics vector");
        rows.push(format!(
            "{{\"sampleRate\":{},\"quietDb\":{},\"loudDb\":{},\"quietSigns\":{},\"loudSigns\":{},\"quietMidPositive\":{},\"loudMidNegative\":{},\"meterBand3Unavailable\":{}}}",
            rate,
            array3(&vector.quiet_db),
            array3(&vector.loud_db),
            signs(&vector.quiet_signs),
            signs(&vector.loud_signs),
            vector.quiet_mid_positive,
            vector.loud_mid_negative,
            vector.meter_band3_unavailable,
        ));
    }
    rows.join(",")
}

fn main() {
    println!(
        "{{\"fixture\":\"fw4a-meter-vectors\",\"schema\":1,\"upstreamPin\":\"8c14b6a11244e1106467c0eccd4d72ed6c41aa02\",\"eq8\":{{\"scenario\":\"band1 low shelf enabled, frequency 150 Hz, gain +12 dB, q 1, output 0 dB, mix 1; reset smoothing to target\",\"frequencyMap\":\"20*1000^(band/63) Hz\",\"meterUnit\":\"dB\",\"rows\":[{}]}},\"multibandDynamics\":{{\"scenario\":\"1 kHz stereo sine, threshold -16 dB, downRatio 8, upDepth 0.85, attack 1 ms, release 50 ms, mix 1; quiet amplitude 0.008, loud amplitude 0.75, frames sampleRate/10\",\"meterUnit\":\"signed dB gain adjustment; upward positive, downward negative\",\"rows\":[{}]}}}}",
        eq_rows(),
        dynamics_rows(),
    );
}
