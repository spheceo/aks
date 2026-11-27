use super::{DESCRIPTION, NAME, title};
use crate::style;

/// Print usage information, commands and flags.
pub fn help() {
    println!(
        "\
{title}
{description}

{usage}
  {NAME} [flags]
  {NAME} <command> [...flags] [...args]

{commands}
  detect <video>         Find what can be removed (logos, subtitles, on-screen text)
  remove <video>         Remove it and save a clean copy

{flags}
  -h, --help             Print this help message
  -v, --version          Print version information

{remove_flags}
  --only <ids>           Remove only these: ids, hashes or kinds (logo1, a3f9, logo)
  --keep <ids>           Remove everything except these
  -o, --output <file>    Where to save (default: <video>.clean.mp4)
  -y, --yes              Overwrite the output if it exists",
        title = title(),
        description = style::gray(DESCRIPTION),
        usage = style::bold("Usage:"),
        commands = style::bold("Commands:"),
        flags = style::bold("Flags:"),
        remove_flags = style::bold("Remove flags:"),
    );
}
