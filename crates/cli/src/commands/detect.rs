use std::path::Path;

use aks_core::{Detection, Result};

use super::analyse;
use crate::style;

/// List everything in the video that can be removed.
pub fn detect(video: &Path) -> Result<()> {
    let input = video.canonicalize().map_err(|_| format!("no such file: {}", video.display()))?;
    let (_, found) = analyse(&input)?;
    if found.is_empty() {
        println!("nothing found");
        return Ok(());
    }
    println!("{}", style::bold(&format!("  {:<7}{:<6}{:<22}{:<13}{}", "id", "hash", "where", "when", "text")));
    for d in &found {
        println!(
            "  {:<7}{:<6}{:<22}{:<13}{}",
            d.id,
            style::gray(&d.hash),
            place(d),
            when(d),
            if d.text.is_empty() { String::new() } else { style::gray(&format!("\"{}\"", d.text)) },
        );
    }
    Ok(())
}

/// When a detection is on screen, e.g. `whole video` or `312 times`.
fn when(d: &Detection) -> String {
    match d.spans.len() {
        0 => "whole video".into(),
        1 => "once".into(),
        n => format!("{n} times"),
    }
}

/// Where a detection sits, e.g. `middle, 72% wide`.
fn place(d: &Detection) -> String {
    let (x0, y0, x1, y1) = d.bbox;
    let (w, h) = d.frame;
    let third = |centre: usize, size: usize, names: [&'static str; 3]| names[(centre * 3 / size).min(2)];
    let row = third((y0 + y1) / 2, h, ["top", "middle", "bottom"]);
    let col = third((x0 + x1) / 2, w, ["left", "", "right"]);
    let at = if col.is_empty() { row.to_string() } else { format!("{row}-{col}") };
    format!("{at}, {}% wide", (x1 - x0) * 100 / w)
}
