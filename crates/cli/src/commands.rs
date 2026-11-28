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

use aks_core::{Detection, Frame, Result};

use crate::style;

/// The command name users type. Comes from `[[bin]] name` in Cargo.toml.
pub const NAME: &str = env!("CARGO_BIN_NAME");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DESCRIPTION: &str = env!("CARGO_PKG_DESCRIPTION");

/// Exit code for a run stopped with Ctrl-C (the shell convention for SIGINT).
pub const CANCELLED_EXIT: u8 = 130;

/// The "aks v0.0.1" line: bold name, gray version.
fn title() -> String {
    format!("{} {}", style::bold(NAME), style::gray(&format!("v{VERSION}")))
}

/// Sample the video and find what can be removed. Same video, same results.
fn analyse(video: &Path) -> Result<(Vec<Frame>, Vec<Detection>)> {
    let analysis = aks::internal::analyse(video)?;
    if analysis.text_on_cpu {
        eprintln!("{}", style::gray("note: the Neural Engine didn't respond, so text detection ran on the CPU (slower)"));
    }
    Ok((analysis.frames, analysis.detections))
}

/// `6990.1` → `1:56:30`
fn clock(seconds: f64) -> String {
    let s = seconds.round() as u64;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}
