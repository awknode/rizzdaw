//! Direct sustained notes: hold only the voice bookkeeping, never the signal.
use super::*;

#[cfg(test)]
mod tests;

// Only the direct path can look ahead: no gates, hooks or moving oscillator
// inputs. Feed the raw mixes back through VoiceMix at their original times.
struct Ready(Stereo);

impl Hooks for Ready {
    #[inline]
    fn oscillators(&mut self, _: VoiceFrame<'_>) -> Stereo {
        self.0
    }
}

fn four(patch: &Patch, slot: &mut Slot) -> [Stereo; 4] {
    let mut mix = [[0.; 2]; 4];
    for (i, osc) in slot.osc.iter_mut().enumerate() {
        let mut params = patch.oscillators[i];
        params.pos = slot.values[i + 2];
        let level = slot.values[i + 4];
        let bank = &patch.tables[i];
        if level == 0. {
            for _ in 0..4 {
                osc.advance_silent(bank, slot.cycles, params);
            }
            continue;
        }
        let raw = osc.next_four(bank, slot.cycles, params);
        for (sum, sample) in mix.iter_mut().zip(raw) {
            sum[0] += level * sample[0];
            sum[1] += level * sample[1];
        }
    }
    mix
}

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
        let mut tiles = [[[0.; 2]; 4]; SLOTS];
        let tiled = positions.len() / 4 * 4;
        for (index, ((&at, l), r)) in positions.iter().zip(left).zip(right).enumerate() {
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
            for ((slot, &(id, amp)), tile) in state.slots[..state.used]
                .iter_mut()
                .zip(gains)
                .zip(&mut tiles)
            {
                if changed | slot.pending != 0
                    && let Some(target) = state.last_targets[0]
                {
                    let dest = &self.targets[0];
                    slot.values[0] = slot.matrix[0].smooth(dest, target) as f32;
                    slot.pending = u32::from(!slot.matrix[0].settled(dest));
                }
                let audio = if index < tiled {
                    let offset = index % 4;
                    if offset == 0 {
                        *tile = four(&self.patch, slot);
                    }
                    mix.render(slot, id, amp, &mut Ready(tile[offset]))
                } else {
                    mix.render(slot, id, amp, &mut ())
                };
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
