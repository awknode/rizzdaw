use super::params::ParamId;

#[derive(Clone, Copy)]
pub enum Source {
    Lfo(u8),
    Env(u8),
    Velocity,
    Key,
    Random,
    Wheel,
    Bend,
    Pressure,
    Macro(u8),
    Constant,
}
#[derive(Clone, Copy)]
pub struct Route {
    pub source: Source,
    pub via: Option<Source>,
    pub dest: ParamId,
    pub depth: f32,
}
pub trait ModMatrix: Send {
    /// Normalized inputs and output; clamp once after summing all slots.
    fn evaluate(
        &mut self,
        slots: &[Option<Route>; 16],
        read: impl Fn(Source) -> f32,
        values: &mut [f32],
    );
}
#[derive(Default)]
pub struct Matrix;
impl ModMatrix for Matrix {
    fn evaluate(&mut self, _: &[Option<Route>; 16], _: impl Fn(Source) -> f32, _: &mut [f32]) {}
}

#[test]
fn v5_all_slots_scale_cutoff_via_wheel() {
    let cutoff = ParamId(0);
    let slots = [Some(Route {
        source: Source::Lfo(1),
        via: Some(Source::Wheel),
        dest: cutoff,
        depth: 0.125,
    }); 16];
    let mut values = [0.75];
    <Matrix as Default>::default().evaluate(
        &slots,
        |s| match s {
            Source::Lfo(1) => -0.5,
            Source::Wheel => 0.25,
            _ => 0.,
        },
        &mut values,
    );
    assert_eq!(values, [0.5]);
}
