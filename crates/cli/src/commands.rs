//! The things `aks` can do. Each command lives in its own file in `commands/`.

mod help;
mod version;

pub use help::help;
pub use version::version;

use crate::style;

/// The command name users type. Comes from `[[bin]] name` in Cargo.toml.
pub const NAME: &str = env!("CARGO_BIN_NAME");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DESCRIPTION: &str = env!("CARGO_PKG_DESCRIPTION");

/// The "aks v0.0.1" line: bold name, gray version.
fn title() -> String {
    format!("{} {}", style::bold(NAME), style::gray(&format!("v{VERSION}")))
}
