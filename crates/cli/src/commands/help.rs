use super::{DESCRIPTION, NAME, title};
use crate::style;

/// Print usage information and the list of flags.
pub fn help() {
    println!(
        "\
{title}
{description}

{usage}
  {NAME} [flags]

{flags}
  -h, --help       Print this help message
  -v, --version    Print version information",
        title = title(),
        description = style::gray(DESCRIPTION),
        usage = style::bold("Usage:"),
        flags = style::bold("Flags:"),
    );
}
