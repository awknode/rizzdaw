//! Compact D overview. The same virtual columns own both faces; entering an
//! editing row immediately restores the regular controls at the same pitch.
use super::*;
use crate::workspace_ui::strip_meter::{
    self, NarrowStripAction, NarrowStripHost, NarrowStripModel,
};

const WIDTH: f32 = 96.;
const NAME_H: f32 = 24.;
// 60 pt stereo pair, three possible caption rows (state, tap, reset).
const BODY_H: f32 = 108.;
const MIN_HEIGHT: f32 = NAME_H + BODY_H + 6.;

pub(in crate::mix) fn overview(s: &Studio, detail: bool, height: f32) -> bool {
    let visible = detail
        && (MIN_HEIGHT..240.).contains(&height)
        && matches!(
            s.mix.control_row,
            MixerControlRow::Select | MixerControlRow::Peak
        )
        && s.mix.entry.is_none()
        && s.mix.routing_entry.is_none()
        && s.mix.popup.is_none();
    // Cx belongs to Rune. Keep a distinct host for each mounted virtual
    // column, releasing regions that left the overscan window.
    s.mix
        .detail
        .pairs
        .borrow_mut()
        .retain(|_, region| visible && region.key().is_some());
    visible
}

impl NarrowStripHost for Studio {
    fn narrow_strip_intent(&mut self, action: NarrowStripAction) {
        let NarrowStripAction::ResetClip { key, revision } = action;
        let Some(MixerStrip::Track(id)) =
            resolve_mixer_cursor(self, &bank::Projection::for_view(self).order)
        else {
            return;
        };
        // The same document generation may receive newer meter drains. Reset
        // to the *current* baseline; never transfer a press to another owner.
        if !self.mix.detail.pairs.borrow().contains_key(&id) {
            return;
        }
        if strip::model(self, id).is_some_and(|m| {
            m.key == key
                && m.revision == revision
                && m.enabled
                && m.overload_latched.contains(&true)
        }) {
            reset_meter(self, MixerStrip::Track(id));
        }
    }
}

fn meter(s: &Studio, cx: &mut rune::Cx<Studio>, t: Tokens, id: TrackId, active: bool) -> El {
    let Some(m) = strip::model(s, id) else {
        return el();
    };
    strip::expire(s, cx, &m.levels);
    // render::mix_track pushes MeterTarget::Track after volume, audibility
    // and pan/bus balance. A send's tap says nothing about this measurement.
    let measured = !matches!(
        m.levels,
        crate::workspace_ui::cue_meter::CueLevels::Unavailable
    );
    let model = NarrowStripModel {
        key: m.key,
        label: m.label,
        levels: m.levels,
        held_peaks: m.held_peaks,
        clipped: m.overload_latched,
        tap_label: measured.then(|| "Post-fader".into()),
        source_summary: None,
        mono_phase_caveat: false,
        folded_return: None,
        gain_db: m.gain_db,
        pan: m.pan,
        enabled: active && m.enabled,
        revision: m.revision,
    };
    strip_meter::narrow(s, cx, t, &model, WIDTH)
        .focusable(false)
        .preserve_focus_on_press(true)
        .focus_return("mix-bank")
        .on_key_preview(|_: &mut Studio, event, tx| {
            if event.key != Key::Escape {
                return false;
            }
            tx.focus("mix-bank", false);
            tx.instant();
            true
        })
}

pub(in crate::mix) fn pair(
    s: &Studio,
    track: &Track,
    index: usize,
    roving: &StripRoving,
    g: Geometry,
    height: f32,
    t: Tokens,
) -> El {
    let id = track.id();
    let active = roving.strip == roving.active_strip;
    let item = MixerControlItem::Select(id);
    let name = track.name();
    let inset = if roving.group { 24. } else { 4. };
    let title = el()
        .key(item.key())
        .role("button")
        .label(group::select_label(s, track))
        .size(g.width - inset - 38., NAME_H)
        .checked(index == s.track)
        .help(format!("{name} · D to return to faders"))
        .child(
            text(name)
                .font(LABEL)
                .color(if active { t.accent } else { t.text })
                .w(g.width - inset - 42.)
                .truncate_fade()
                .absolute(2., 4.),
        );
    let select = t
        .interactive_roving(title)
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            if s.song.doc().track(id).is_some() {
                move_mixer_cursor(s, MixerStrip::Track(id), tx);
                tx.focus("mix-bank", false);
            }
        });
    let mut body = el()
        .key(format!("mix-strip-{id}"))
        .role("group")
        .label(format!("{name} stereo peaks"))
        .size(g.width, height)
        .min_w(g.width)
        .fill(if active { t.raised } else { t.panel })
        .child(group::mark(s, track, index, t).absolute(g.width - 36., 4.))
        .child(
            roving_item(s, select, MixerControlRow::Select, item, roving, t).absolute(inset, 2.),
        );
    if roving.group {
        let folded = s.mix.folded_groups.contains(&id);
        let fold = MixerControlItem::GroupFold(id);
        let button = route_text_button(
            fold.key(),
            format!("Toggle {name} group"),
            if folded { "+" } else { "−" },
            folded,
            [18., 18.],
            "Fold or expand group".into(),
            t,
        )
        .on_press(move |s: &mut Studio| set_group_fold(s, id, !folded));
        body = body.child(
            roving_item(s, button, MixerControlRow::Select, fold, roving, t).absolute(3., 4.),
        );
    }
    let peak = MixerControlItem::Peak { bus: Some(id) };
    let focused = roving.is_active(s, MixerControlRow::Peak, peak);
    let mut host = s
        .mix
        .detail
        .pairs
        .borrow_mut()
        .entry(id)
        .or_default()
        .view(peak.key(), move |s: &Studio, cx| {
            meter(s, cx, t, id, active)
        })
        .size(WIDTH, BODY_H)
        .focusable(false)
        .focus_selected(focused);
    if focused {
        host = host.focus_ring_for("mix-bank", 2., 1., t.accent);
    }
    body.child(host.absolute((g.width - WIDTH) * 0.5, NAME_H + 4.))
}
