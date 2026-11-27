//! The things `aks` can do. Each command lives in its own file in `commands/`.

mod detect;
mod help;
mod remove;
mod version;

pub use detect::detect;
pub use help::help;
pub use remove::remove;
pub use version::version;

use std::path::Path;

use aks_core::{Detection, Frame, Gray, Result};

use crate::style;

/// The command name users type. Comes from `[[bin]] name` in Cargo.toml.
pub const NAME: &str = env!("CARGO_BIN_NAME");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DESCRIPTION: &str = env!("CARGO_PKG_DESCRIPTION");

/// Exit code for a run stopped with Ctrl-C (the shell convention for SIGINT).
pub const CANCELLED_EXIT: u8 = 130;

/// Keyframes sampled across the video to detect and learn from.
const SAMPLES: usize = 200;
/// Scan every this-many frames for text that comes and goes (5 a second at 30 fps).
const SCAN_EVERY: usize = 6;

/// The "aks v0.0.1" line: bold name, gray version.
fn title() -> String {
    format!("{} {}", style::bold(NAME), style::gray(&format!("v{VERSION}")))
}

/// Sample the video and find what can be removed. Same video, same results.
fn analyse(video: &Path) -> Result<(Vec<Frame>, Vec<Detection>)> {
    let frames = aks_apple::sample_keyframes(video, SAMPLES)?;
    if frames.is_empty() {
        return Err("couldn't decode any keyframes from the video".into());
    }
    let mut found = aks_core::detect(&frames, aks_apple::find_text)?;

    let mut scans = vec![];
    aks_apple::scan(video, SCAN_EVERY, |f| {
        let luma = Gray { w: f.w, h: f.h, px: f.y.clone() };
        scans.push((f.pts.seconds(), aks_apple::find_text_boxes(&luma)?));
        Ok(())
    })?;
    let step = scans.windows(2).map(|p| p[1].0 - p[0].0).fold(0.0, f64::max).min(1.0);
    let frame = frames.first().map_or((0, 0), |f| (f.w, f.h));
    let text = aks_core::detect_text(&scans, step, frame, &found);
    found.extend(text);
    if aks_apple::text_on_cpu() {
        eprintln!("{}", style::gray("note: the Neural Engine didn't respond, so text detection ran on the CPU (slower)"));
    }
    Ok((frames, found))
}

/// `6990.1` → `1:56:30`
fn clock(seconds: f64) -> String {
    let s = seconds.round() as u64;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}
