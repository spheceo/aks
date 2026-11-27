//! Terminal text styling using ANSI escape codes.
//!
//! Styling is skipped when output isn't a terminal (e.g. piped to a file)
//! or when the `NO_COLOR` environment variable is set (https://no-color.org).

use std::env;
use std::io::{self, IsTerminal};
use std::sync::OnceLock;

/// Make text bold.
pub fn bold(text: &str) -> String {
    paint(text, "1")
}

/// Make text gray.
pub fn gray(text: &str) -> String {
    paint(text, "90")
}

/// Wrap text in an ANSI style code, if styling is enabled.
fn paint(text: &str, code: &str) -> String {
    if enabled() {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

/// Whether to style output. Checked once, then remembered.
fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        let no_color = env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());
        !no_color && io::stdout().is_terminal()
    })
}
