//! Mix the three live parts created by `compose` for the `--session` scene.

use anyhow::{Context, Result, ensure};
use rizz_core::edit::DeviceTarget;
use rizz_core::time::TICKS_PER_BAR;
use rizz_core::{BuiltinKind, Rgb, TrackId};
use rizz_engine::automation::{Point, Shape};
use rizzdaw_rune::controller::Controller;
use rizzdaw_rune::mixer::{Action, ReturnKind, SendSlot};

/// Resolve each intent on the current revision, including successive sends.
fn route(ctl: &mut Controller, owner: TrackId, action: Action) -> Result<()> {
    let intent = ctl
        .mixer_strips()
        .into_iter()
        .find(|strip| strip.track == owner)
        .context("Session mixer channel is unavailable")?
        .intent(action)
        .context("Session routing intent rejected")?;
    ctl.apply_mixer_intent(intent)
}

pub(super) fn populate(ctl: &mut Controller) -> Result<()> {
    // Reject the wrong seed or repeated augmentation before touching the mix.
    let tracks = ctl.project().tracks();
    let [lead, bass, pulse] = tracks else {
        anyhow::bail!("Session requires the three composed instrument tracks");
    };
    ensure!(
        ctl.project().master().devices().is_empty(),
        "Expected an empty master chain"
    );
    for track in tracks {
        ensure!(
            track.native_instrument().is_some_and(|slot| slot.enabled)
                && track.devices().is_empty()
                && !ctl.track_locked(track.id())?,
            "Expected an editable live instrument with no inserts on {}",
            track.name()
        );
        let clip = track
            .clips()
            .first()
            .context("Missing session MIDI phrase")?;
        ensure!(
            !Controller::editable_midi_grid(track, clip)?
                .notes
                .is_empty(),
            "Empty MIDI phrase on {}",
            track.name()
        );
    }
    let (lead, bass, pulse) = (lead.id(), bass.id(), pulse.id());
    for (track, color, db, pan) in [
        (lead, Rgb::new(94, 206, 202), -6.0, -0.16),
        (bass, Rgb::new(242, 167, 93), -8.5, 0.0),
        (pulse, Rgb::new(236, 123, 163), -11.0, 0.38),
    ] {
        ctl.set_track_color(track, color)?;
        ctl.set_volume(track, db)?;
        ctl.set_pan(track, pan)?;
    }

    // Track 1 opens on the EQ. Leave the drive stage available for an A/B
    // comparison, and let the centered bass key a gentle dip in the lead.
    let chain = DeviceTarget::Track(lead);
    let eq = ctl.insert_builtin(chain, 0, BuiltinKind::Equalizer)?;
    for (key, value) in [
        ("band1_freq_hz", 90.),
        ("band1_gain_db", -4.),
        ("band3_gain_db", -2.5),
        ("band6_gain_db", 2.),
        ("band8_gain_db", 1.5),
    ] {
        ctl.set_builtin_param(chain, eq, key, value)?;
    }
    let compressor = ctl.insert_builtin(chain, 1, BuiltinKind::Compressor)?;
    ctl.set_builtin_param(chain, compressor, "threshold_db", -28.)?;
    ctl.set_builtin_param(chain, compressor, "ratio", 2.)?;
    ctl.set_builtin_param(chain, compressor, "mix", 45.)?;
    route(
        ctl,
        lead,
        Action::Key {
            device: compressor,
            source: Some(bass),
        },
    )?;
    let drive = ctl.insert_builtin(chain, 2, BuiltinKind::Saturation)?;
    ctl.set_builtin_enabled(chain, drive, false)?;
    let chorus = ctl.insert_builtin(chain, 3, BuiltinKind::Chorus)?;
    ctl.set_builtin_param(chain, chorus, "rate_hz", 0.35)?;
    ctl.set_builtin_param(chain, chorus, "mix", 15.)?;

    // Open the low-pass as the high offbeats enter, then close it to the
    // starting value at the end of the four-bar phrase. Values are plain Hz.
    let filter = ctl.insert_builtin(chain, 4, BuiltinKind::Filter)?;
    ctl.set_builtin_param(chain, filter, "freq_hz", 3200.)?;
    let points = [
        3200., 5200., 10400., 7200., 4600., 8300., 14500., 9600., 3200.,
    ]
    .into_iter()
    .enumerate()
    .map(|(half_bar, value)| Point {
        tick: half_bar as i64 * TICKS_PER_BAR / 2,
        value,
        shape: Shape::Curved,
    })
    .collect();
    let snapshot = ctl.project().clone();
    ctl.replace_automation_points(&snapshot, chain, filter, "freq_hz", points)?;

    let low = DeviceTarget::Track(bass);
    let warmth = ctl.insert_builtin(low, 0, BuiltinKind::Saturation)?;
    ctl.set_builtin_param(low, warmth, "drive_db", 3.)?;
    ctl.set_builtin_param(low, warmth, "mix", 25.)?;
    let high = DeviceTarget::Track(pulse);
    let cut = ctl.insert_builtin(high, 0, BuiltinKind::Filter)?;
    ctl.set_builtin_param(high, cut, "mode", 1.)?; // high-pass
    ctl.set_builtin_param(high, cut, "freq_hz", 360.)?;

    // Modern returns install their own fully wet inserts. Keep both paths
    // post-fader and the bass dry; no send feeds back into the detector.
    let room = ctl.add_return(ReturnKind::Reverb)?;
    let echo = ctl.add_return(ReturnKind::Delay)?;
    ctl.set_volume(room, -3.)?;
    ctl.set_volume(echo, -5.)?;
    for (owner, index, target, db) in [
        (lead, 0, room, -14.),
        (lead, 1, echo, -20.),
        (pulse, 0, room, -12.),
        (pulse, 1, echo, -9.),
    ] {
        route(
            ctl,
            owner,
            Action::Send {
                index,
                value: Some(SendSlot {
                    target,
                    db,
                    pre: false,
                }),
            },
        )?;
    }
    ctl.insert_builtin(DeviceTarget::Master, 0, BuiltinKind::Limiter)?;
    Ok(())
}
