//! RizzDAW GUI application entrypoint (SPEC §2.3).

use rizzdaw::{AppOptions, AppPaths, RizzApp};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut options = AppOptions::default();
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("--null-audio") => options.null_audio = true,
            Some("--dev-gallery") => options.dev_gallery = true,
            Some("--help" | "-h") => {
                println!("rizzdaw [--null-audio] [--dev-gallery] [project.rizz]");
                return Ok(());
            }
            Some(s) if s.starts_with('-') => return Err(format!("Unknown option: {s}").into()),
            _ if options.project.is_none() => options.project = Some(arg.into()),
            _ => return Err("Please open one project at a time".into()),
        }
    }
    let paths = AppPaths::system()?;
    let dir = paths.local.join("logs");
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(move || {
                let now = rizz_persist::autosave::format_utc_compact(std::time::SystemTime::now());
                let name = format!("rizzdaw-{}.log", &now[..8]);
                match std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dir.join(name))
                {
                    Ok(file) => Box::new(file) as Box<dyn std::io::Write>,
                    Err(_) => Box::new(std::io::sink()),
                }
            })
            .try_init();
    }
    options.paths = Some(paths);
    let native = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440., 900.])
            .with_min_inner_size([1280., 720.]),
        ..Default::default()
    };
    eframe::run_native(
        "RizzDAW",
        native,
        Box::new(move |cc| {
            if let Some(rs) = &cc.wgpu_render_state {
                rizz_ui::widgets::waveform::install(rs);
                rizz_ui::views::visualizer::install(rs);
            }
            Ok(Box::new(RizzApp::new(&cc.egui_ctx, options)?))
        }),
    )?;
    Ok(())
}
