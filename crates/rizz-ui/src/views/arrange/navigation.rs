//! Arrangement selection follows visible lane order, independent of zoom, playback
//! and which clips happen to have widgets in this frame.

use super::{ArrangeView, CommandId, ModelAction, Selection, UiModel};
use crate::model::DocView;

impl ArrangeView {
    pub(crate) fn request_reveal(&mut self) {
        self.reveal = true;
    }

    /// Resolve after dispatch and layout: the track or clip may have moved
    /// and the previous frame's viewport may no longer fit the dock.
    pub(super) fn reveal_selection(
        &mut self,
        ui: &egui::Ui,
        model: &dyn UiModel,
        lanes: egui::Rect,
        rows: &super::folders::Rows<'_>,
    ) {
        if !self.reveal && self.keyboard_selection.is_none() {
            return;
        }
        let selection = model.selection();
        if !self.reveal
            && (self.keyboard_selection.as_ref() != Some(&selection)
                || ui.input(|i| i.pointer.any_pressed())
                || ui.ctx().egui_wants_keyboard_input())
        {
            self.keyboard_selection = None;
            return;
        }
        if !lanes.is_positive() {
            return;
        }
        let doc = model.doc();
        let clip = selection.clips.last().and_then(|c| doc.find_clip(*c));
        let Some(t) = clip
            .map(|(t, _)| t)
            .or_else(|| selection.track.and_then(|t| doc.track_index(t)))
        else {
            self.reveal = false;
            self.keyboard_selection = None;
            return;
        };
        let track = &doc.tracks[t];
        if std::mem::take(&mut self.reveal) {
            let top = rows.take_row(t) as f32 * self.track_height;
            let spare = (lanes.height() - self.track_height).max(0.);
            self.scroll_y = self.scroll_y.clamp(top - spare, top);
            self.scroll_y_target = self.scroll_y;
            self.fling.y = 0.;
            if let Some((_, c)) = clip {
                let clip = &track.clips[c];
                // Stop any old zoom anchor or fling from undoing the jump.
                self.anchor = None;
                self.zoom_log = self.zoom_target;
                self.fling.x = 0.;
                let span = f64::from(lanes.width()) / self.px_per_tick();
                let start = clip.start as f64;
                let end = clip.end() as f64;
                let margin = (span * 0.05).min((span - (end - start)).max(0.) * 0.5);
                self.scroll_x = self
                    .scroll_x
                    .max(end + margin - span)
                    .min(start - margin)
                    .max(0.);
                self.scroll_x_target = self.scroll_x;
            }
            self.keyboard_selection = Some(selection);
        }
        // A live status announces even subpixel and identically named clips
        // without moving widget focus (which would swallow Space and nudges).
        let status = ui.interact(
            egui::Rect::from_min_size(lanes.min, egui::Vec2::ZERO),
            ui.scope_id().with("arrangement-navigation"),
            egui::Sense::hover(),
        );
        status.widget_info(|| {
            let mut label = format!("Track {} of {}: {}", t + 1, doc.tracks.len(), track.name);
            if let Some((_, c)) = clip {
                let item = &track.clips[c];
                label.push_str(&format!(
                    ", clip {} of {}: {}, tick {}",
                    c + 1,
                    track.clips.len(),
                    item.name,
                    item.start
                ));
            }
            egui::WidgetInfo::labeled(egui::Role::Status, true, label)
        });
        ui.ctx().accesskit_node_builder(status.id, |node| {
            node.set_live(egui::accesskit::Live::Polite)
        });
    }
}

pub(super) fn destination(
    id: CommandId,
    model: &dyn UiModel,
) -> Result<Option<Vec<ModelAction>>, &'static str> {
    let selection = navigate(id, model.doc(), &model.selection())?;
    Ok(Some(vec![ModelAction::Select(selection)]))
}

fn navigate(id: CommandId, doc: &DocView, sel: &Selection) -> Result<Selection, &'static str> {
    use CommandId::*;
    let rows = super::folders::Rows::new(doc);
    let visible = || (0..rows.0.len()).filter_map(|i| rows.track(i));
    let first = visible().next().ok_or("No visible tracks to select.")?;
    let last = visible().next_back().unwrap_or(first);
    // The last selected clip is the anchor, even after a vertical nudge or
    // undo leaves the paste target on a different track.
    let anchor = sel.clips.last().and_then(|c| doc.find_clip(*c));
    let lane = anchor
        .map(|(t, _)| t)
        .or_else(|| sel.track.and_then(|t| doc.track_index(t)))
        .filter(|&t| rows.row(t).is_some());
    let row = |i: usize| Selection {
        track: Some(doc.tracks[i].id),
        clips: vec![],
    };
    let clip = |t: usize, c: usize| {
        let track = &doc.tracks[t];
        Selection::single(track.clips[c].id, track.id)
    };
    match id {
        FirstTrack => Ok(row(first)),
        LastTrack => Ok(row(last)),
        PreviousTrack => match lane {
            None => Ok(row(last)),
            Some(t) => rows
                .adjacent(t, -1)
                .map(row)
                .ok_or("Already on the first track."),
        },
        NextTrack => match lane {
            None => Ok(row(first)),
            Some(t) => rows
                .adjacent(t, 1)
                .map(row)
                .ok_or("Already on the last track."),
        },
        FirstClip | LastClip => {
            let t = lane.ok_or("Select a track first.")?;
            let end = doc.tracks[t]
                .clips
                .len()
                .checked_sub(1)
                .ok_or("This track has no clips.")?;
            Ok(clip(t, if id == FirstClip { 0 } else { end }))
        }
        NextClip => {
            for t in visible().skip_while(|&t| t != lane.unwrap_or(first)) {
                let c = anchor.filter(|a| a.0 == t).map_or(0, |a| a.1 + 1);
                if c < doc.tracks[t].clips.len() {
                    return Ok(clip(t, c));
                }
            }
            Err("No next clip.")
        }
        PreviousClip => {
            for t in visible().rev().skip_while(|&t| t != lane.unwrap_or(last)) {
                let end = anchor
                    .filter(|a| a.0 == t)
                    .map_or(doc.tracks[t].clips.len(), |a| a.1);
                if end > 0 {
                    return Ok(clip(t, end - 1));
                }
            }
            Err("No previous clip.")
        }
        _ => Err("Not a navigation command."),
    }
}
