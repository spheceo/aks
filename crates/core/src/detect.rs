//! Finding things to remove.
//!
//! **Static overlays** (`detect`): text in the same place for the whole video, like a
//! channel watermark. From frames sampled across the video:
//!
//! 1. Median frame: each pixel's middle value. Moving things fade; static things stay.
//! 2. Edge persistence: how often each pixel is an edge. Static things score high.
//! 3. Text finding (supplied by a backend, e.g. OCR) on the median frame.
//! 4. Each text box's persistent edges become that detection's pixel mask.
//!
//! **Text that comes and goes** (`detect_text`): subtitles, name tags. From text boxes
//! found in frames scanned through the video:
//!
//! 1. Boxes in the same place in consecutive scans form a span (one subtitle, start to end).
//! 2. Spans in overlapping places form one detection (all bottom subtitles = `subs1`).
//! 3. Anything on screen most of the video is left to the static detector.

use std::fmt;

use crate::{Frame, Gray, Result};

/// What kind of thing a detection is. Its name is used in IDs (`logo1`) and selectors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Watermarks and channel logos: static for the whole video.
    Logo,
    /// Subtitles and captions.
    Subs,
    /// Other on-screen text.
    Text,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Kind::Logo => "logo",
            Kind::Subs => "subs",
            Kind::Text => "text",
        })
    }
}

/// A text box found in an image, in pixels (origin top-left, end exclusive).
#[derive(Clone, Debug)]
pub struct TextBox {
    pub text: String,
    pub confidence: f32,
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}

/// One thing found in the video that can be removed.
#[derive(Clone, Debug)]
pub struct Detection {
    pub kind: Kind,
    /// Human-friendly name: kind + number, e.g. `logo1`.
    pub id: String,
    /// Short stable fingerprint of kind, position and text, e.g. `a3f9`.
    pub hash: String,
    /// What it says, if it's text.
    pub text: String,
    /// Bounding box (x0, y0, x1, y1) in frame pixels.
    pub bbox: (usize, usize, usize, usize),
    /// Frame size the detection was made at.
    pub frame: (usize, usize),
    /// Static overlays: luma pixel indices covered (what removal touches).
    pub pixels: Vec<usize>,
    /// Text that comes and goes: when and where it's on screen. Empty for static overlays.
    pub spans: Vec<Span>,
}

/// One appearance of a piece of text: on screen from `start` to `end` seconds, inside `bbox`.
#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub start: f64,
    pub end: f64,
    pub bbox: (usize, usize, usize, usize),
}

impl Detection {
    /// Whether a selector (`logo`, `logo1` or a hash like `a3f9`) refers to this detection.
    pub fn matches(&self, selector: &str) -> bool {
        selector == self.id || selector == self.hash || selector == self.kind.to_string()
    }
}

/// An edge is a brightness jump bigger than this (0–255).
const EDGE_MIN: i32 = 24;
/// A pixel is static if it's an edge in at least this share of sampled frames.
const PERSIST_SHARE: f32 = 0.8;
/// Padding around a text box when collecting its edges, and growth of the final mask.
const BOX_PAD: usize = 6;
const MASK_GROW: usize = 3;

/// Find static overlays in frames sampled across a video.
pub fn detect(
    frames: &[Frame],
    find_text: impl Fn(&Gray) -> Result<Vec<TextBox>>,
) -> Result<Vec<Detection>> {
    let Some(first) = frames.first() else { return Ok(vec![]) };
    let (w, h) = (first.w, first.h);
    let (persistent, median) = static_layers(frames);

    let mut boxes = find_text(&median)?;
    boxes.sort_by_key(|b| (b.y0, b.x0));

    let mut detections = Vec::new();
    for b in boxes {
        // OCR boxes can sit a few pixels off the text, so look around them in proportion
        // to the text's size.
        let box_pad = BOX_PAD + (b.y1 - b.y0) / 4;
        let mut mask = vec![false; w * h];
        for y in b.y0.saturating_sub(box_pad)..(b.y1 + box_pad).min(h) {
            for x in b.x0.saturating_sub(box_pad)..(b.x1 + box_pad).min(w) {
                mask[y * w + x] = persistent[y * w + x];
            }
        }
        let mut mask = grow(&mask, w, h, MASK_GROW);
        let pad = box_pad + MASK_GROW;
        let area = (b.x0.saturating_sub(pad), b.y0.saturating_sub(pad), (b.x1 + pad).min(w), (b.y1 + pad).min(h));
        fill_holes(&mut mask, w, area);
        let pixels: Vec<usize> = (0..w * h).filter(|&i| mask[i]).collect();
        if pixels.is_empty() {
            continue; // text found, but nothing static behind it
        }
        let kind = Kind::Logo; // static for the whole video
        let number = detections.iter().filter(|d: &&Detection| d.kind == kind).count() + 1;
        detections.push(Detection {
            hash: fingerprint(&[&kind.to_string(), &b.text, &format!("{},{},{},{}", b.x0, b.y0, b.x1, b.y1)]),
            id: format!("{kind}{number}"),
            kind,
            text: b.text,
            bbox: (b.x0, b.y0, b.x1, b.y1),
            frame: (w, h),
            pixels,
            spans: vec![],
        });
    }
    Ok(detections)
}

/// A box in frame pixels: (x0, y0, x1, y1), end exclusive.
type Rect = (usize, usize, usize, usize);

/// Text must be seen in at least this many scans in a row: shorter blips are usually
/// text-like texture (labels, reflections), and real subtitles stay up for a second or more.
const MIN_SCANS: usize = 3;
/// Boxes overlapping by at least this share of their union are the same text.
const SAME_TEXT: f64 = 0.6;
/// Text seen in less than this share of scans counts as coming and going.
const TRANSIENT_SHARE: f64 = 0.5;

/// Find text that comes and goes, from text boxes found in frames scanned through the video
/// (`scans`: time in seconds, boxes found then). `statics` are skipped. `step` is the time
/// between scans; spans are widened by half of it each side, so nothing is cut short.
pub fn detect_text(scans: &[(f64, Vec<TextBox>)], step: f64, frame: (usize, usize), statics: &[Detection]) -> Vec<Detection> {
    let overlaps = |a: Rect, b: Rect| a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3;
    let union = |a: Rect, b: Rect| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3));
    // Same text when the boxes mostly coincide (overlap over union).
    let area = |r: Rect| ((r.2 - r.0) * (r.3 - r.1)) as f64;
    let same = |a: Rect, b: Rect| {
        let i = (a.2.min(b.2).saturating_sub(a.0.max(b.0)) * a.3.min(b.3).saturating_sub(a.1.max(b.1))) as f64;
        i >= SAME_TEXT * (area(a) + area(b) - i)
    };

    // 1. Spans: one per piece of text on screen. A box continues an open span if it's the
    //    same text as that span's last box; different text in the same place (the next
    //    subtitle) starts a new one, so every span's box fits its own text. A span survives
    //    one scan where its box wasn't found, so a single miss doesn't split it.
    struct Open {
        span: Span,
        last: Rect,
        seen: usize,
        missed: usize,
    }
    let mut open: Vec<Open> = vec![];
    let mut spans: Vec<(Span, usize)> = vec![];
    for (t, boxes) in scans {
        let mut next: Vec<Open> = vec![];
        for b in boxes {
            let bb = (b.x0, b.y0, b.x1, b.y1);
            if statics.iter().any(|d| overlaps(d.bbox, bb)) {
                continue;
            }
            match open.iter().position(|o| same(o.last, bb)) {
                Some(k) => {
                    let mut o = open.swap_remove(k);
                    (o.span.end, o.span.bbox, o.last, o.seen, o.missed) = (*t, union(o.span.bbox, bb), bb, o.seen + 1, 0);
                    next.push(o);
                }
                None => next.push(Open { span: Span { start: *t, end: *t, bbox: bb }, last: bb, seen: 1, missed: 0 }),
            }
        }
        for mut o in open.drain(..) {
            if o.missed == 0 {
                o.missed = 1;
                next.push(o);
            } else {
                spans.push((o.span, o.seen));
            }
        }
        open = next;
    }
    spans.extend(open.drain(..).map(|o| (o.span, o.seen)));
    let total = scans.len().max(1) as f64;
    let widen = |mut s: Span| {
        s.start = (s.start - step / 2.0).max(0.0);
        s.end += step / 2.0;
        s
    };
    spans.retain(|(_, n)| (*n as f64) < TRANSIENT_SHARE * total);
    let (long, brief): (Vec<_>, Vec<_>) = spans.into_iter().partition(|(_, n)| *n >= MIN_SCANS);

    // 2. Group spans whose boxes overlap into one detection each, merging groups that grow
    //    into each other.
    let mut groups: Vec<(Rect, Vec<Span>)> = vec![];
    for (s, _) in long {
        let s = widen(s);
        match groups.iter().position(|(area, _)| overlaps(*area, s.bbox)) {
            Some(g) => {
                groups[g].0 = union(groups[g].0, s.bbox);
                groups[g].1.push(s);
            }
            None => groups.push((s.bbox, vec![s])),
        }
    }
    while let Some((a, b)) = (0..groups.len()).flat_map(|a| (a + 1..groups.len()).map(move |b| (a, b))).find(|&(a, b)| overlaps(groups[a].0, groups[b].0)) {
        let (area, spans) = groups.swap_remove(b);
        groups[a].0 = union(groups[a].0, area);
        groups[a].1.extend(spans);
    }
    // A brief blip inside an established group is that text too (a short subtitle like
    // "no"), not texture: it's kept, so it's removed and never learned as background.
    for (s, _) in brief {
        if let Some(g) = groups.iter_mut().find(|(area, _)| overlaps(*area, s.bbox)) {
            g.1.push(widen(s));
        }
    }
    for (_, spans) in &mut groups {
        spans.sort_by(|a, b| a.start.total_cmp(&b.start));
    }
    groups.sort_by(|a, b| a.1[0].start.total_cmp(&b.1[0].start));

    let mut detections: Vec<Detection> = vec![];
    for (area, spans) in groups {
        let kind = if (area.1 + area.3) / 2 > frame.1 * 2 / 3 { Kind::Subs } else { Kind::Text };
        let number = detections.iter().filter(|d| d.kind == kind).count() + 1;
        let rounded = format!("{},{},{},{}", area.0 / 32, area.1 / 32, area.2 / 32, area.3 / 32);
        detections.push(Detection {
            hash: fingerprint(&[&kind.to_string(), &rounded]),
            id: format!("{kind}{number}"),
            kind,
            text: String::new(),
            bbox: area,
            frame,
            pixels: vec![],
            spans,
        });
    }
    detections
}

/// Which luma pixels are persistent edges, and the per-pixel median frame.
fn static_layers(frames: &[Frame]) -> (Vec<bool>, Gray) {
    let (w, h, n) = (frames[0].w, frames[0].h, frames.len());
    let mut edges = vec![0u16; w * h];
    for f in frames {
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let p = |i: usize| f.y[i] as i32;
                let i = y * w + x;
                let g = (p(i + 1) - p(i - 1)).abs() + (p(i + w) - p(i - w)).abs();
                edges[i] += (g > EDGE_MIN) as u16;
            }
        }
    }
    let persistent = edges.iter().map(|&c| c as f32 >= PERSIST_SHARE * n as f32).collect();

    let mut column = vec![0u8; n];
    let px = (0..w * h)
        .map(|i| {
            for (k, f) in frames.iter().enumerate() {
                column[k] = f.y[i];
            }
            *column.select_nth_unstable(n / 2).1
        })
        .collect();
    (persistent, Gray { w, h, px })
}

/// `mask` grown by `r` pixels in every direction.
fn grow(mask: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    let mut out = vec![false; w * h];
    for (i, _) in mask.iter().enumerate().filter(|(_, m)| **m) {
        let (x, y) = (i % w, i / w);
        for yy in y.saturating_sub(r)..(y + r + 1).min(h) {
            out[yy * w + x.saturating_sub(r)..yy * w + (x + r + 1).min(w)].fill(true);
        }
    }
    out
}

/// Within `area` (x0, y0, x1, y1), add every pixel the mask fully encloses, such as the
/// inside of a thick letter stroke, which has no edges of its own.
fn fill_holes(mask: &mut [bool], w: usize, area: (usize, usize, usize, usize)) {
    let (x0, y0, x1, y1) = area;
    let mut outside = vec![false; mask.len()];
    let mut stack: Vec<usize> = (x0..x1)
        .flat_map(|x| [y0 * w + x, (y1 - 1) * w + x])
        .chain((y0..y1).flat_map(|y| [y * w + x0, y * w + x1 - 1]))
        .collect();
    while let Some(i) = stack.pop() {
        if mask[i] || outside[i] {
            continue;
        }
        outside[i] = true;
        let (x, y) = (i % w, i / w);
        if x > x0 { stack.push(i - 1) }
        if x + 1 < x1 { stack.push(i + 1) }
        if y > y0 { stack.push(i - w) }
        if y + 1 < y1 { stack.push(i + w) }
    }
    for y in y0..y1 {
        for i in y * w + x0..y * w + x1 {
            mask[i] |= !outside[i];
        }
    }
}

/// 4 hex characters from FNV-1a over the parts. Stable across runs and machines.
fn fingerprint(parts: &[&str]) -> String {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in parts.join("|").bytes() {
        hash = (hash ^ byte as u32).wrapping_mul(0x0100_0193);
    }
    format!("{:04x}", (hash ^ (hash >> 16)) & 0xffff)
}
