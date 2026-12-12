//! R-PERF-01..05 measurements. See docs/evidence/T-31.md for the protocol.

mod fixture;
mod render;

use std::path::Path;

use anyhow::{Result, bail};

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [cmd, dir] if cmd == "generate" => fixture::generate(Path::new(dir)),
        [cmd, dir, cli] if cmd == "render" => render::run(Path::new(dir), Path::new(cli)),
        _ => bail!("usage: rizz-perf generate NEW_DIR | render DIR CLI"),
    }
}
