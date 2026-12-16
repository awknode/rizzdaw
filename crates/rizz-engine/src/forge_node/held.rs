//! Direct sustained notes: hold only the voice bookkeeping, never the signal.
use super::*;

#[cfg(test)]
mod tests;

impl ForgeNode {
    fn held_gains(&self) -> Option<[(VoiceId, f32); SLOTS]> {
        let state = &self.state;
        let mut gains = [(state.slots.first()?.id?, 0.); SLOTS];
        for (dst, slot) in gains.iter_mut().zip(&state.slots[..state.used]) {
            let id = slot.id?;
            if slot.released || slot.pending & !1 != 0 || !slot.env[0].sustaining() {
                return None;
            }
            let velocity = state.voices.settled_velocity(id)?;
            *dst = (id, 0.16 * velocity * slot.sources.env[0]);
        }
        Some(gains)
    }

    pub(super) fn render_held(
        &mut self,
        positions: &[i64],
        left: &mut [f32],
        right: &mut [f32],
    ) -> bool {
        if positions.len() < 16
            || positions.len() != left.len()
            || positions.len() != right.len()
            || !self.automation.is_empty()
            || self.dependencies.low.is_none()
            || self.dependencies.routed & !1 != 0
            || self.dependencies.local[0]
            || self.state.used == 0
        {
            return false;
        }
        let first = positions[0];
        let last = positions[positions.len() - 1];
        if first < 0
            || self.state.next != Some(first)
            || self
                .edges
                .get(self.state.cursor)
                .is_some_and(|e| e.at <= last)
            || !positions
                .iter()
                .enumerate()
                .all(|(i, &at)| first.checked_add(i as i64) == Some(at))
        {
            return false;
        }

        // Refresh even static bases after a host block or a compatible swap.
        [left[0], right[0]] = self.sample(first, &mut (), ALL_TARGETS);
        self.state.next = first.checked_add(1);
        let Some(gains) = self.held_gains() else {
            self.render_block(
                &positions[1..],
                &mut left[1..],
                &mut right[1..],
                &mut (),
                self.dependencies.routed,
            );
            return true;
        };
        self.sustain(&positions[1..], &mut left[1..], &mut right[1..], &gains);
        self.state.next = last.checked_add(1);
        true
    }

    // The first ordinary frame already wrote feedback for each sustained
    // voice. No edge can read it until the next block. Keep individual ramp
    // states, oscillator phases, filter histories and both fades live.
    fn sustain(
        &mut self,
        positions: &[i64],
        left: &mut [f32],
        right: &mut [f32],
        gains: &[(VoiceId, f32); SLOTS],
    ) {
        let refresh = self.dependencies.routed;
        #[cfg(test)]
        {
            self.state.sustained_frames += positions.len();
        }
        for ((&at, l), r) in positions.iter().zip(left).zip(right) {
            let changed = if refresh == 0 {
                0
            } else {
                let frame = self.controls(at, &mut ());
                self.refresh_targets(&frame, refresh)
            };
            let state = &mut *self.state;
            let mut mix = VoiceMix {
                patch: &self.patch,
                low: self.dependencies.low.as_ref().map(PreparedLow::frame),
                warp: [Prewarp::default(), Prewarp::default()],
                invalid: &mut state.invalid,
            };
            let mut sum = [0.; 2];
            for (slot, &(id, amp)) in state.slots[..state.used].iter_mut().zip(gains) {
                if changed | slot.pending != 0
                    && let Some(target) = state.last_targets[0]
                {
                    let dest = &self.targets[0];
                    slot.values[0] = slot.matrix[0].smooth(dest, target) as f32;
                    slot.pending = u32::from(!slot.matrix[0].settled(dest));
                }
                let audio = mix.render(slot, id, amp, &mut ());
                slot.last = slot.fade.mix(audio);
                for (out, value) in sum.iter_mut().zip(slot.last) {
                    *out += value;
                }
            }
            // Unit hooks are the identity. A second clean of already clean
            // audio cannot affect the bits or count another invalid sample.
            let inserted = clean(sum, &mut state.invalid);
            state.last = clean(state.transition.mix(inserted), &mut state.invalid);
            [*l, *r] = state.last;
        }
    }
}
