//! Interactive arrangement explorer, using the real document and native Rune shapes.
#![forbid(unsafe_code)]

#[path = "../studio/art.rs"]
mod art;
#[path = "../studio/score.rs"]
mod score;
use art::*;
use rizzdaw_rune::controller::Controller;
use rune::{AppSpec, Cx, El, Live, LiveText, Tx, el};
use score::Score;
use std::cell::Cell;
use std::path::PathBuf;

pub struct Studio {
    song: Score,
    style: Style,
    track: usize,
    clip: usize,
    first: usize,
    zoom: usize,
    detail: bool,
    cursor: Live<[f32; 2]>,
    readout: LiveText,
    viewport: Cell<(f32, f32, f32)>,
    playing: bool,
    position: i64,
    null: bool,
    pending: u8,
    notice: String,
}

impl Studio {
    fn new(mut song: Score) -> Self {
        let null = song.ctl.telemetry().null_audio;
        let clip = usize::from(
            song.doc()
                .tracks()
                .first()
                .is_some_and(|t| t.clips().len() > 1),
        );
        Self {
            song,
            style: Style::Precision,
            track: 0,
            clip,
            first: 0,
            zoom: 1,
            detail: true,
            cursor: Live::new([0., 0.]),
            readout: LiveText::new("001.1    /    – dB"),
            viewport: Cell::default(),
            playing: false,
            position: 0,
            null,
            pending: 0,
            notice: String::new(),
        }
    }

    fn run(&mut self, cmd: impl FnOnce(&mut Controller) -> anyhow::Result<()>) {
        self.notice = cmd(&mut self.song.ctl)
            .err()
            .map_or_else(String::new, |e| e.to_string());
        self.pending = 6;
    }

    fn seek(&mut self, tick: i64) {
        self.run(|ctl| ctl.seek(tick));
    }

    fn save(&mut self) {
        self.notice = match self.song.ctl.save_copy() {
            Ok(path) => format!(
                "Saved  {}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ),
            Err(e) => e.to_string(),
        };
    }

    fn cursor_position(&self) {
        let (left, ppt, width) = self.viewport.get();
        let x = (self.position as f32 - left) * ppt;
        self.cursor
            .set([if x >= 0. && x < width { x } else { -10000. }, 0.]);
    }
}

fn poll(s: &mut Studio, _: f64, tx: &mut Tx) -> bool {
    if !s.playing && s.pending == 0 {
        return false;
    }
    let info = s.song.ctl.telemetry();
    let was = s.playing;
    s.playing = info.status.playing;
    s.position = info.position_ticks;
    s.cursor_position();
    let beat = s.position / rizz_core::PPQ;
    let peak = info.master.map_or(0., |m| m.peak_l.max(m.peak_r));
    let level = if peak > 0.00001 {
        format!("{:.1}", 20. * peak.log10())
    } else {
        "–".to_string()
    };
    s.readout.set(format!(
        "{:03}.{}    /    {} dB",
        beat / 4 + 1,
        beat % 4 + 1,
        level
    ));
    s.pending = s.pending.saturating_sub(1);
    if s.playing || s.pending > 0 {
        tx.wake_after(std::time::Duration::from_millis(24));
    }
    was != s.playing
}

fn view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    let (w, h) = cx.window_size();
    let palette = Palette::new(s.style, w, h);
    let scale = palette.scale;
    let top = 88.0 * scale;
    let footer = 27.0 * scale;
    let bottom = if !s.detail {
        0.0
    } else {
        h * match s.style {
            Style::Precision => 0.265,
            Style::Instrument => 0.33,
            Style::Minimal => 0.19,
        }
    };
    let song = &s.song;
    let mut tree = el().key("studio").w_full().h_full().fill(palette.bg);
    tree = tree.child(palette.header(s, w));
    tree = tree.child(
        palette
            .arrangement(s, w, (h - top - bottom - footer).max(1.0))
            .absolute(0.0, top),
    );
    if s.detail {
        tree = tree.child(
            palette
                .detail(s, w, bottom)
                .absolute(0.0, h - bottom - footer),
        );
    }
    let footer_text = if !s.notice.is_empty() {
        s.notice.chars().take(82).collect()
    } else {
        format!(
            "{} tracks    /    {} clips    /    {:.1} kHz    /    {} verified waveforms",
            song.doc().tracks().len(),
            song.clips,
            song.doc().sample_rate_hint() as f32 / 1000.0,
            song.peaks.len()
        )
    };
    tree.child(
        el().absolute(0.0, h - footer)
            .size(w, footer)
            .fill(palette.panel)
            .child(
                palette
                    .label(footer_text, 11., 500., palette.dim)
                    .absolute(16. * scale, 6. * scale),
            )
            .child(
                palette
                    .label(
                        if s.null {
                            "NULL AUDIO    /    LINK OFFLINE"
                        } else {
                            "DEVICE    /    LINK OFFLINE"
                        },
                        10.,
                        650.,
                        palette.accent,
                    )
                    .absolute(w - 205. * scale, 7. * scale),
            ),
    )
}

fn main() -> anyhow::Result<()> {
    let path = std::env::var_os("RIZZ_PROJECT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../examples/night-market/Night Market.rizz.json")
        });
    let state = Studio::new(Score::open(&path)?);
    AppSpec {
        min_size: Some((1100., 620.)),
        poll: Some(poll),
        scenes: &[
            ("precision", |s: &mut Studio| s.style = Style::Precision),
            ("instrument", |s| s.style = Style::Instrument),
            ("minimal", |s| s.style = Style::Minimal),
        ],
        ..AppSpec::without_init("RizzDAW  /  Rune", (1440., 900.), view)
    }
    .with_state(state)
    .run();
    Ok(())
}
