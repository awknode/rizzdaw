//! A1: absolute clip gain shared by the recipe and desktop command paths.

use rizz_core::{Clip, ClipId, Db, MediaId, Rgb, Ticks, Track, TrackId, edit::EditCommand};
use rizzdaw_cli::clip_gain::ClipGain;

#[test]
fn one_target_one_command_and_no_history_for_an_unchanged_gain() {
    let id = ClipId::new();
    let clip = Clip::new(id, MediaId::new(), Ticks(0), Ticks(960)).unwrap();
    let track = Track::new(TrackId::new(), "Voice", Rgb::new(2, 4, 6)).with_clip(clip.into());
    let change = ClipGain::plan(&track, id, Db::NEG_INF).unwrap();
    assert_eq!(change.before(), Db::UNITY);
    assert_eq!(change.after(), Db::NEG_INF);
    assert!(matches!(change.command(), Some(EditCommand::SetClipGain { clip, gain_db })
        if clip == id && gain_db == Db::NEG_INF));
    assert!(ClipGain::plan(&track, id, Db::UNITY).unwrap().command().is_none());
    assert!(ClipGain::plan(&track, ClipId::new(), Db::UNITY).is_err());
    for outside in [-120.125, 24.125] {
        assert!(ClipGain::plan(&track, id, Db::new(outside).unwrap()).is_err());
    }
}
