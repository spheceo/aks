use std::path::Path;

use aks_core::{Detection, Result};

use super::analyse;
use crate::style;

/// List everything in the video that can be removed (human table or `--json`).
pub fn detect(video: &Path, json: bool) -> Result<()> {
    let input = video.canonicalize().map_err(|_| format!("no such file: {}", video.display()))?;
    let (_, found) = analyse(&input)?;
    if json {
        println!("{}", format_json(&found));
        return Ok(());
    }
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

/// Minimal dependency-free JSON serializer for `aks detect --json`.
fn format_json(found: &[Detection]) -> String {
    let mut out = String::from("[\n");
    for (i, d) in found.iter().enumerate() {
        let sep = if i + 1 == found.len() { "" } else { "," };
        let spans: Vec<String> = d
            .spans
            .iter()
            .map(|s| {
                format!(
                    "{{\"start\":{:.3},\"end\":{:.3},\"bbox\":[{},{},{},{}]}}",
                    s.start, s.end, s.bbox.0, s.bbox.1, s.bbox.2, s.bbox.3
                )
            })
            .collect();
        out.push_str(&format!(
            "  {{\"id\":\"{}\",\"hash\":\"{}\",\"kind\":\"{}\",\"text\":\"{}\",\"bbox\":[{},{},{},{}],\"frame\":[{},{}],\"pixelCount\":{},\"spans\":[{}]}}{sep}\n",
            escape_json(&d.id),
            escape_json(&d.hash),
            d.kind,
            escape_json(&d.text),
            d.bbox.0,
            d.bbox.1,
            d.bbox.2,
            d.bbox.3,
            d.frame.0,
            d.frame.1,
            d.pixels.len(),
            spans.join(","),
        ));
    }
    out.push(']');
    out
}

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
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
    if w == 0 || h == 0 {
        return "unknown".into();
    }
    let third = |centre: usize, size: usize, names: [&'static str; 3]| names[(centre * 3 / size).min(2)];
    let row = third((y0 + y1) / 2, h, ["top", "middle", "bottom"]);
    let col = third((x0 + x1) / 2, w, ["left", "", "right"]);
    let at = if col.is_empty() { row.to_string() } else { format!("{row}-{col}") };
    format!("{at}, {}% wide", (x1 - x0) * 100 / w)
}
