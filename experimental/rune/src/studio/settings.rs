use super::{Palette, Studio};
use rizz_audio_io::{AudioBackend, AudioSettings, CpalBackend, DeviceInfo};
use rizzdaw_rune::design::tooltip;
use rune::{Color, El, Key, ScrollSpec, el, text};

#[derive(Default)]
pub struct State {
    devices: Vec<DeviceInfo>,
    selected: usize,
    rate: usize,
    buffer: usize,
    pub reduced: bool,
    pub hide_overview: bool,
    /// Open output-device picker. The picker only edits `selected`; hardware
    //  application stays behind the Apply button exactly as before.
    picker: bool,
    /// Roving keyboard row inside the picker.
    hot: usize,
}

const RATES: &[u32] = &[0, 44100, 48000, 88200, 96000, 176400, 192000];
const BUFFERS: &[u32] = &[0, 64, 128, 256, 512, 1024, 2048];

fn list(s: &mut Studio) {
    match CpalBackend::new().and_then(|backend| backend.output_devices()) {
        Ok(devices) => {
            s.notice = format!("Found {} audio outputs", devices.len());
            s.settings.devices = devices;
            s.settings.selected = 0;
        }
        Err(e) => s.notice = e.to_string(),
    }
}

fn apply(s: &mut Studio, silent: bool) {
    if s.playing || s.record.active() || s.output.busy() {
        s.notice = "Stop playback and finish any recording or export first".into();
        return;
    }
    let state = &s.settings;
    let device = state
        .selected
        .checked_sub(1)
        .and_then(|ix| state.devices.get(ix));
    let request = (!silent).then(|| AudioSettings {
        device_id: device.map(|d| d.id.clone()),
        device_name: device.map(|d| d.name.clone()),
        sample_rate: (state.rate != 0).then_some(RATES[state.rate]),
        buffer_size: (state.buffer != 0).then_some(BUFFERS[state.buffer]),
    });
    if let Err(e) = s.song.ctl.configure_output(request) {
        s.notice = format!("Output unchanged: {e:#}");
        return;
    }
    s.lost = false;
    s.frame = None;
    s.null = s.song.ctl.telemetry().null_audio;
    s.seek(s.position);
    if s.notice.is_empty() {
        s.notice = format!(
            "Output: {}  /  {} Hz",
            s.song.ctl.output_name(),
            s.song.ctl.render_rate()
        );
    }
}

pub fn motion(s: &mut Studio) {
    s.settings.reduced = !s.settings.reduced;
    s.notice = if s.settings.reduced {
        "Reduced motion"
    } else {
        "Follow system motion preference"
    }
    .into();
}

pub fn overview(s: &mut Studio) {
    s.settings.hide_overview = !s.settings.hide_overview;
    s.notice = if s.settings.hide_overview {
        "Song overview hidden"
    } else {
        "Song overview enabled when zoomed in"
    }
    .into();
}

const PICK_ROW: f32 = 24.0;
const PICK_PAD: f32 = 5.0;
const PICK_W: f32 = 390.0;
const PICK_MAX_H: f32 = 308.0;

fn rows(s: &Studio) -> usize {
    1 + s.settings.devices.len()
}

fn pick(s: &mut Studio, tx: &mut rune::Tx, index: usize) {
    s.settings.selected = index;
    s.settings.picker = false;
    tx.focus("output-device", true);
    tx.instant();
}

fn cancel_picker(s: &mut Studio, tx: &mut rune::Tx) {
    if s.settings.picker {
        s.settings.picker = false;
        tx.focus("output-device", true);
        tx.instant();
    }
}

fn open_picker(s: &mut Studio, tx: &mut rune::Tx) {
    s.settings.picker = true;
    s.settings.hot = s.settings.selected.min(rows(s) - 1);
    let hot = s.settings.hot;
    tx.focus(format!("output-pick-{hot}"), true);
    tx.instant();
}

fn rove_picker(s: &mut Studio, tx: &mut rune::Tx, delta: isize) {
    let len = rows(s) as isize;
    if len == 0 {
        return;
    }
    let next = (s.settings.hot as isize + delta).rem_euclid(len) as usize;
    s.settings.hot = next;
    tx.focus(format!("output-pick-{next}"), true);
    tx.instant();
}

/// The named endpoint picker: every output the refresh found, by name, plus
/// the system default — replacing the old click-to-cycle button, which hid
/// the list and forced one blind step per click. The overlay is a light-
/// dismiss popup in the board menu's shape: click or Enter picks, Escape
/// and outside presses cancel, and either way the choice only edits the
/// requested device — hardware application still waits for Apply.
fn picker_overlay(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    if !s.settings.picker {
        return el();
    }
    let u = p.scale;
    let row_count = rows(s);
    let width = PICK_W * u;
    let content_h = row_count as f32 * PICK_ROW * u + 2.0 * PICK_PAD * u;
    let height = content_h.min(PICK_MAX_H * u);
    let x = 140.0 * u;
    let y = (146.0 * u + 34.0 * u).min((h - height - 8.0).max(8.0));
    let selected = s.settings.selected;
    let hot = s.settings.hot;

    let scrim = el()
        .key("output-picker-scrim")
        .role("none")
        .absolute(0.0, 0.0)
        .size(w, h)
        .hover_passes_below()
        .press_on_down()
        .on_press(|s: &mut Studio, tx: &mut rune::Tx| cancel_picker(s, tx))
        .on_wheel(|s: &mut Studio, _, tx: &mut rune::Tx| {
            cancel_picker(s, tx);
            true
        });

    let mut list = el().size(width - 2.0 * PICK_PAD * u, content_h);
    for i in 0..row_count {
        let name = if i == 0 {
            "System default".to_owned()
        } else {
            s.settings
                .devices
                .get(i - 1)
                .map(|d| d.name.clone())
                .unwrap_or_default()
        };
        let current = i == selected;
        let is_hot = i == hot;
        list = list.child(
            el().key(format!("output-pick-{i}"))
                .role("menuitem")
                .label(if current {
                    format!("{name}, current output request")
                } else {
                    name.clone()
                })
                .size(width - 2.0 * PICK_PAD * u, PICK_ROW * u)
                .absolute(0.0, i as f32 * PICK_ROW * u)
                .radius(5.0 * u)
                .fill(if is_hot {
                    p.grid.mix(p.ink, 0.18)
                } else if current {
                    p.grid.mix(p.accent, 0.25)
                } else {
                    Color::BLACK.alpha(0.0)
                })
                .hover_fill(p.grid.mix(p.ink, 0.18))
                .focusable(true)
                .focus_ring(2.0, 1.0, p.accent)
                .on_press(move |s: &mut Studio, tx: &mut rune::Tx| pick(s, tx, i))
                .child(
                    text(name)
                        .font(rizzdaw_rune::design::CAPTION)
                        .color(if current { p.accent } else { p.ink })
                        .max_lines(1)
                        .absolute(10.0 * u, 6.0 * u),
                ),
        );
    }

    let popup = el()
        .key("output-picker-popup")
        .role("menu")
        .label("Output device picker")
        .absolute(x, y)
        .size(width, height)
        .fill(p.panel)
        .radius(8.0 * u)
        .border(1.0, p.grid)
        .clip_rounded(8.0 * u)
        .shadow(7.0, 20.0, Color::BLACK.alpha(0.48))
        .on_press(|_: &mut Studio, _: &mut rune::Tx| {})
        .on_escape(|s: &mut Studio, tx: &mut rune::Tx| cancel_picker(s, tx))
        .key_layer(|s: &mut Studio, ev, tx: &mut rune::Tx| {
            if ev.mods.cmd || ev.mods.alt {
                return false;
            }
            match ev.key {
                Key::Down => {
                    rove_picker(s, tx, 1);
                    true
                }
                Key::Up => {
                    rove_picker(s, tx, -1);
                    true
                }
                Key::Enter => {
                    if s.settings.picker {
                        let hot = s.settings.hot;
                        pick(s, tx, hot);
                    }
                    true
                }
                _ => false,
            }
        })
        .child(
            el().absolute(PICK_PAD * u, PICK_PAD * u)
                .size(width - 2.0 * PICK_PAD * u, height - 2.0 * PICK_PAD * u)
                .scroll(ScrollSpec::default())
                .child(list),
        );

    el().key("output-picker-overlay")
        .size(w, h)
        .absolute(0.0, 0.0)
        .child(scrim)
        .child(popup)
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let state = &s.settings;
    let name = state
        .selected
        .checked_sub(1)
        .and_then(|ix| state.devices.get(ix))
        .map_or("System default", |d| d.name.as_str());
    let name: String = name.chars().take(45).collect();
    let live_rate = s.song.ctl.render_rate().max(1) as f32;
    let buffer = if state.buffer == 0 {
        "Default buffer".into()
    } else {
        // Musicians think in milliseconds of latency, not samples — show both.
        let ms = BUFFERS[state.buffer] as f32 / live_rate * 1000.;
        format!("{} samples · {:.1} ms", BUFFERS[state.buffer], ms)
    };
    let rate = if state.rate == 0 {
        "Default rate".into()
    } else {
        format!("{} Hz", RATES[state.rate])
    };
    let live = if s.lost {
        "Audio output offline".into()
    } else if s.null {
        "Silent driver — no sound will play".into()
    } else {
        format!(
            "{}    /    {} Hz",
            s.song
                .ctl
                .output_name()
                .chars()
                .take(42)
                .collect::<String>(),
            s.song.ctl.render_rate()
        )
    };
    let mut panel = el()
        .key("studio-settings")
        .size(w, h)
        .fill(p.panel)
        .child(
            p.label("Output & display", 22., 700., p.accent)
                .absolute(30. * u, 24. * u),
        )
        .child(p.label(live, 15., 600., p.dim).absolute(30. * u, 66. * u))
        .child(
            p.label("REQUESTED OUTPUT", 12., 700., p.accent)
                .absolute(30. * u, 118. * u),
        )
        .child(
            p.control("output-list", "Refresh", 100., false, list)
                .absolute(30. * u, 146. * u),
        )
        .child(
            p.control_tx("output-device", &name, 390., false, |s, tx| {
                if s.settings.picker {
                    cancel_picker(s, tx);
                } else {
                    open_picker(s, tx);
                }
            })
            .absolute(140. * u, 146. * u),
        )
        .child(
            p.control("output-rate", &rate, 185., false, |s| {
                s.settings.rate = (s.settings.rate + 1) % RATES.len()
            })
            .absolute(30. * u, 188. * u),
        )
        .child(
            p.control("output-buffer", &buffer, 185., false, |s| {
                s.settings.buffer = (s.settings.buffer + 1) % BUFFERS.len()
            })
            .absolute(225. * u, 188. * u),
        )
        .child(
            p.control("output-apply", "Apply hardware output", 215., true, |s| {
                apply(s, false)
            })
            .absolute(30. * u, 246. * u),
        )
        .child(
            p.control("output-silent", "Use silent driver", 170., false, |s| {
                apply(s, true)
            })
            .absolute(255. * u, 246. * u),
        )
        .child(
            tooltip(
                p.control("output-retry", "Retry output", 140., false, |s| apply(s, false)),
                "Try the audio device again — useful after plugging headphones back in or closing another audio app",
            )
            .absolute(435. * u, 246. * u),
        )
        .child(
            p.label(
                "Pick the output, rate and buffer, then Apply. Playback must be stopped.",
                13.,
                500.,
                p.dim,
            )
            .absolute(30. * u, 296. * u),
        )
        .child(
            p.label(
                if s.lost || s.null {
                    "No sound? Check that the right device is selected, that it is not in use by another app, then press Retry output. Editing and WAV export keep working even while audio is offline."
                } else {
                    "Crackling or glitches usually mean the buffer is too small — try 512 samples or more."
                },
                13.,
                500.,
                p.dim,
            )
            .absolute(30. * u, 320. * u),
        )
        .child(
            p.label("DISPLAY", 12., 700., p.accent)
                .absolute(600. * u, 118. * u),
        )
        .child(
            p.control(
                "reduce-motion",
                "Reduce motion",
                155.,
                state.reduced,
                motion,
            )
            .absolute(600. * u, 146. * u),
        )
        .child(
            p.control(
                "overview-pref",
                "Song overview",
                155.,
                !state.hide_overview,
                overview,
            )
            .absolute(765. * u, 146. * u),
        )
        .child(
            p.label("ABOUT   /   RizzDAW · Rune preview", 15., 650., p.accent)
                .absolute(600. * u, 230. * u),
        )
        .child(
            p.label(
                "Experimental frontend   ·   MIT or Apache-2.0",
                13.,
                500.,
                p.dim,
            )
            .absolute(600. * u, 263. * u),
        )
        .child(
            p.label("Ctrl+K   Search tools and shortcuts", 13., 500., p.dim)
                .absolute(600. * u, 291. * u),
        );
    if let Some(info) = &s.frame {
        let stat = &info.status;
        panel = panel.child(
            p.label(
                format!(
                    "{} samples   /   {:.1}% callback load   /   {} xruns",
                    stat.block_size, stat.callback_load_pct_avg, stat.xrun_count
                ),
                13.,
                500.,
                p.dim,
            )
            .absolute(600. * u, 66. * u),
        );
    }
    panel.child(picker_overlay(s, p, w, h))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::score::Score;
    use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

    fn mock_endpoints(n: usize) -> Vec<DeviceInfo> {
        (1..=n)
            .map(|i| DeviceInfo {
                id: format!("mock-{i}"),
                name: format!("Mock endpoint {i:02}"),
                is_default: i == 1,
                sample_rates: vec![44100, 48000],
                default_rate: 48000,
                buffer_range: Some((64, 2048)),
                channels: 2,
            })
            .collect()
    }

    fn settings_runtime() -> anyhow::Result<Runtime<Studio>> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let score = Score::load(&path, true)?;
        let mut rt = Runtime::new(
            Studio::new(score),
            crate::view,
            (1280., 720.),
            Env::new(true, 1.),
        );
        rt.frame(0.016);
        rt.update(|s, _| {
            s.switch(crate::Page::Settings);
            s.settings.devices = mock_endpoints(11);
        });
        rt.frame(0.016);
        Ok(rt)
    }

    fn key_tap(rt: &mut Runtime<Studio>, key: Key) {
        let ev = KeyEvent {
            key,
            mods: Mods::default(),
        };
        rt.key(ev.clone());
        rt.key_up(ev);
        rt.frame(0.016);
    }

    fn a11y_name(rt: &Runtime<Studio>, key: &str) -> Option<String> {
        fn find<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
            if node["key"].as_str() == Some(key) {
                return Some(node);
            }
            node["children"]
                .as_array()?
                .iter()
                .find_map(|child| find(child, key))
        }
        let tree = rt.accessibility_json();
        find(&tree, key).and_then(|node| node["name"].as_str().map(str::to_owned))
    }

    fn rect(rt: &Runtime<Studio>, key: &str) -> Option<[f32; 4]> {
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key))
            .map(|element| element.rect)
    }

    #[test]
    fn picker_lists_all_eleven_mock_endpoints_by_name() -> anyhow::Result<()> {
        let mut rt = settings_runtime()?;
        rt.click("output-device");
        rt.frame(0.016);
        assert!(rect(&rt, "output-picker-popup").is_some(), "picker opens");
        assert!(
            rect(&rt, "output-pick-0").is_some(),
            "system default row present"
        );
        for i in 1..=11 {
            assert!(
                rect(&rt, &format!("output-pick-{i}")).is_some(),
                "endpoint row {i} present in the picker"
            );
        }
        Ok(())
    }

    #[test]
    fn picker_click_selects_and_closes_returning_focus() -> anyhow::Result<()> {
        let mut rt = settings_runtime()?;
        rt.click("output-device");
        rt.frame(0.016);
        rt.click("output-pick-7");
        rt.frame(0.016);
        assert_eq!(rt.state.settings.selected, 7, "click picks that endpoint");
        assert!(
            rect(&rt, "output-picker-popup").is_none(),
            "picking closes the popup"
        );
        assert!(
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("output-device"))
                .is_some_and(|e| e.focused),
            "focus returns to the device button"
        );
        Ok(())
    }

    #[test]
    fn picker_escape_and_outside_press_cancel_without_changing() -> anyhow::Result<()> {
        let mut rt = settings_runtime()?;
        rt.update(|s, _| s.settings.selected = 4);
        rt.frame(0.016);
        rt.click("output-device");
        rt.frame(0.016);
        key_tap(&mut rt, Key::Down);
        key_tap(&mut rt, Key::Escape);
        rt.frame(0.016);
        assert_eq!(rt.state.settings.selected, 4, "escape cancels the rove");
        assert!(rect(&rt, "output-picker-popup").is_none());
        // Outside press: same cancellation.
        rt.click("output-device");
        rt.frame(0.016);
        key_tap(&mut rt, Key::Down);
        rt.pointer_down(30.0, 600.0);
        rt.pointer_up(30.0, 600.0);
        rt.frame(0.016);
        assert_eq!(rt.state.settings.selected, 4, "outside press cancels");
        assert!(rect(&rt, "output-picker-popup").is_none());
        Ok(())
    }

    #[test]
    fn picker_keyboard_roves_and_enter_picks() -> anyhow::Result<()> {
        let mut rt = settings_runtime()?;
        rt.click("output-device");
        rt.frame(0.016);
        key_tap(&mut rt, Key::Down);
        key_tap(&mut rt, Key::Down);
        key_tap(&mut rt, Key::Enter);
        rt.frame(0.016);
        // Roving starts on the current selection (system default, 0): two
        // downs land on endpoint index 2.
        assert_eq!(rt.state.settings.selected, 2, "enter picks the roved row");
        assert!(rect(&rt, "output-picker-popup").is_none());
        Ok(())
    }

    #[test]
    fn missing_device_selection_falls_back_to_system_default() -> anyhow::Result<()> {
        let mut rt = settings_runtime()?;
        rt.update(|s, _| s.settings.selected = 9);
        rt.frame(0.016);
        // A refresh that no longer contains the requested endpoint must not
        // point at a different device: the request falls back to default.
        rt.update(|s, _| s.settings.devices = mock_endpoints(3));
        rt.frame(0.016);
        let label = a11y_name(&rt, "output-device");
        assert_eq!(
            label.as_deref(),
            Some("System default"),
            "stale index never names a surviving endpoint, got {label:?}"
        );
        Ok(())
    }

    #[test]
    fn apply_is_refused_while_playing() -> anyhow::Result<()> {
        let mut rt = settings_runtime()?;
        rt.update(|s, _| s.playing = true);
        rt.frame(0.016);
        rt.click("output-apply");
        rt.frame(0.016);
        assert!(
            rt.state.notice.contains("Stop playback"),
            "stopped-apply guard preserved, got: {}",
            rt.state.notice
        );
        Ok(())
    }
}
