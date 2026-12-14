//! Offline selection-local spectra on the absolute 200 Hz analysis grid.

#[derive(Debug, serde::Serialize)]
pub struct Frame {
    pub at_sample: u64,
    pub centroid_hz: Option<f64>,
    pub flux_ratio: f64,
    pub rolloff85_hz: Option<f64>,
    pub sub_dbfs: Option<f64>,
    pub low_mid_dbfs: f64,
    pub mid_dbfs: f64,
    pub presence_dbfs: f64,
    pub air_dbfs: f64,
    pub wobble_dbfs: f64,
    pub journey_dbfs: f64,
}
