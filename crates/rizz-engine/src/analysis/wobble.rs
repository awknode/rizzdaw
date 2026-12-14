//! Estimate modulation from one band's 200 Hz dB envelope at a time.

#[derive(Debug, serde::Serialize)]
pub struct Modulation {
    pub division: &'static str,
    pub rate_hz: Option<f64>,
    pub confidence_ratio: f64,
    pub depth_db: f64,
    pub peak_to_trough_db: f64,
}
