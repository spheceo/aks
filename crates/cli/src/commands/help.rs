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
  detect <video>               Find what can be removed (logos, subtitles, on-screen text)
  remove <video>               Remove it and save a clean copy

{flags}
  -h, --help                   Print this help message
  -v, --version                Print version information

{detect_flags}
  --json                       Print detections as JSON (for apps and scripts)

{remove_flags}
  --only <ids>                 Remove only these: ids, hashes or kinds (logo1, a3f9, logo)
  --keep <ids>                 Remove everything except these
  --method <mode>              auto (adapts by scene), texture, smooth, math, inpaint (default: auto)
  --use <sel:method>           Per-detection override (e.g. logo:math,subs:texture,text1:smooth)
  --range <[sel@]a-b=method>   Time-range override (e.g. 0:48-0:55=smooth, subs@1:00-end=texture)
  --model <name|path>          Neural model name (a1-lumen) or .aksin file path
  --smooth-expand <px>         Fill mask expansion at 540p ref (default: 3)
  --smooth-feather <px>        Fill edge feather width at 540p ref (default: 16)
  --smooth-border-blur <px>    Fill border pre-blur radius at 540p ref (default: 3)
  --smooth-temporal <frames>   Fill temporal radius, 0 = off (default: 2)
  --texture-radius <px>        Texture-transfer detail radius at 540p ref (default: 8)
  --texture-strength <0..100>  Texture-transfer strength percentage (default: 90)
  --threads <n>                Worker threads, 0 = auto (default: 0)
  -o, --output <file>          Where to save (default: <video>.clean.mp4)
  -y, --yes                    Overwrite the output if it exists",
        title = title(),
        description = style::gray(DESCRIPTION),
        usage = style::bold("Usage:"),
        commands = style::bold("Commands:"),
        flags = style::bold("Flags:"),
        detect_flags = style::bold("Detect flags:"),
        remove_flags = style::bold("Remove flags:"),
    );
}
