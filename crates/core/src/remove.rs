//! Removing overlays.
//!
//! **Text that comes and goes** (`Subtitles`): on a static camera, keep a "clean room" view
//! of every pixel under the subtitles: its most recent value from a moment when no text was
//! on it. While a subtitle is on screen, every pixel near it that differs from that clean view
//! (letters, shadow, box, in any colour) is replaced with it. The clean view is local (from
//! seconds ago, not an average over the whole video), so it matches the current scene.
//! It must see frames in order, so it runs as its own sequential step.
//!
//! **Static overlays**:
//!
//! Each detection is learned on its own (logos can differ in colour), then:
//! - **See-through** overlays are undone with math (below): the real picture is recovered.
//! - **Solid** overlays hide the picture completely, so they are filled from the closest
//!   uncovered pixels around the overlay in the same frame.
//!
//! A semi-transparent overlay blends with the real picture, per pixel:
//!
//! ```text
//! seen = a * real + b        where a = 1 - opacity, b = opacity * overlay colour
//! ```
//!
//! Learn `a` and `b` for every covered pixel from frames sampled across the video, then
//! undo it in every frame: `real = (seen - b) / a`. Nothing is invented; the real picture
//! still shows through the overlay and is recovered from it.
//!
//! Learning compares what's seen with a guess of the real value, taken from the closest
//! uncovered pixels around the overlay. It happens in two steps:
//! 1. A shared model: one overlay colour for the whole overlay, one opacity per pixel.
//! 2. A per-pixel model (own colour too, e.g. a dark outline around white text), trusted
//!    only where the background behind the pixel actually changed over the video. Where it
//!    never changed, time can't tell overlay from scene, so the shared model is kept.
//!
//! An overlay counts as solid when its most opaque pixels reach `OPAQUE`.

use crate::{Detection, Frame, Span};

/// Text within this many seconds of a span still counts as on screen, in case a span's
/// detected start or end is a little off. Short: just past a subtitle, its box still
/// replaces whatever changed under it, like a person moving.
const SPAN_MARGIN: f64 = 0.15;
/// The clean room isn't updated within this many seconds of a span: a little stale beats
/// learning a subtitle box that was on screen a moment longer than detected.
const PROTECT_MARGIN: f64 = 1.0;

/// Closest uncovered pixel search distance, in luma pixels.
const SEARCH: usize = 20;
/// How far to search for clean pixels to fill a solid overlay from, in luma pixels.
const FILL_SEARCH: usize = 200;
/// How strongly the per-pixel opacity leans on the shared one (in units of guess variance).
const OPACITY_PRIOR: f32 = 60.0;
/// Background variance at which a pixel trusts its own fit and the shared model equally.
const STATIC_PRIOR: f32 = 40.0;
/// An overlay whose most-opaque tenth reaches this is solid: filled instead of undone.
const OPAQUE: f32 = 0.8;
/// How far beyond a solid overlay's mask to look for its soft fringe.
const FRINGE: usize = 4;
/// A fringe pixel must have moved at least this share of the way from the scene's colour
/// toward the overlay's.
const FRINGE_SHARE: f32 = 0.3;
/// Smoothing passes over a solid overlay's fill.
const RELAX_STEPS: usize = 12;
/// How many times the fringe may grow outward.
const FRINGE_ROUNDS: usize = 3;
/// How far past the fringe ring to sample the scene's colour from.
const SCENE_RING: usize = 4;

/// Learned static overlays, ready to be removed from frames (in any order, in parallel).
pub struct Remover {
    overlays: Vec<Overlay>,
}

/// Text that comes and goes, and the clean room to replace it with. Frames must be given
/// to `apply` in order.
pub struct Subtitles {
    w: usize,
    /// Every appearance, with its box already padded to catch shadows and plates.
    spans: Vec<Text>,
    /// Each track's plate colour (Y, Cb, Cr), if its text sits on a solid box.
    plates: Vec<Option<[u8; 3]>>,
    /// Pixels under any span: the only ones the clean room tracks.
    region: Vec<usize>,
    /// Clean-room luma (`w * h`) and chroma (`w * h / 2`); only valid in `region`.
    bg_y: Vec<u8>,
    bg_uv: Vec<u8>,
    /// Scratch: which pixels have text on them in the current frame.
    covered: Vec<bool>,
}

/// One appearance of a subtitle.
#[derive(Clone, Copy)]
struct Text {
    start: f64,
    end: f64,
    /// Padded to catch shadows and plates.
    bbox: Rect,
    /// Height of the text itself, unpadded.
    line: usize,
    /// Which detection it belongs to.
    track: usize,
}

/// A pixel counts as overlay when it differs from the clean room by more than this.
const DIFF_LUMA: i32 = 16;
const DIFF_CHROMA: i32 = 10;
/// How far the overlay is grown to catch its soft edges, in luma pixels.
const EDGE_GROW: usize = 2;
/// Text sits on a plate when one colour, unlike the clean room, covers this share of its box.
const PLATE_COVER: f32 = 0.5;
/// How far a pixel may be from the plate colour (luma, chroma) and still be plate.
const PLATE_LUMA: i32 = 24;
const PLATE_CHROMA: i32 = 12;
/// A row of a plate is mostly plate colour: at least this share, the rest being letters.
const PLATE_SHARE: usize = 30;
/// How far the scene around an overlay may be from the (matched) clean room before the clean
/// room counts as stale behind it, in luma: from the first value the fill starts mixing in
/// the current frame, at the second it's all current frame.
const STALE_FROM: f32 = 4.0;
const STALE_TO: f32 = 10.0;
/// Relaxation passes per level when filling from the current frame.
const INPAINT_STEPS: usize = 10;

/// One learned overlay.
struct Overlay {
    w: usize,
    /// Luma: covered pixels, their `seen = a * real + b` model, and (if opaque) the
    /// neighbours to fill from.
    y_idx: Vec<usize>,
    y_a: Vec<f32>,
    y_b: Vec<f32>,
    y_fill: Vec<Option<Neighbours>>,
    /// Chroma: covered pixels, their opacity, the overlay's Cb/Cr colour, and fill neighbours.
    uv_idx: Vec<usize>,
    uv_alpha: Vec<f32>,
    overlay_uv: [f32; 2],
    uv_fill: Vec<Option<Neighbours>>,
    /// Filled pixels and their 4 neighbours (luma, and chroma pair indices), for smoothing.
    y_relax: Vec<(usize, [usize; 4])>,
    uv_relax: Vec<(usize, [usize; 4])>,
    /// Region around the covered pixels (x0, y0, x1, y1), for the speckle filter.
    bbox: (usize, usize, usize, usize),
}

/// Closest uncovered pixels around a covered one, as (index, 1 / distance).
type Neighbours = Vec<(usize, f32)>;

/// (seen, guess) pairs for one pixel across the sampled frames.
type Samples = Vec<(f32, f32)>;

impl Remover {
    /// Learn the overlays covering `detections` from frames sampled across the video.
    pub fn fit(frames: &[Frame], detections: &[&Detection]) -> Remover {
        let Some(first) = frames.first() else {
            return Remover { overlays: vec![] };
        };
        let (w, h) = (first.w, first.h);
        // Neighbours are never taken from any overlay, not just the one being learned.
        let mut blocked = vec![false; w * h];
        for d in detections {
            for &i in &d.pixels {
                blocked[i] = true;
            }
        }
        let overlays = detections
            .iter()
            .filter(|d| d.spans.is_empty())
            .map(|d| Overlay::fit(frames, &d.pixels, &blocked))
            .collect();
        Remover { overlays }
    }

    /// Remove the static overlays from one frame, in place.
    pub fn apply(&self, f: &mut Frame) {
        for o in &self.overlays {
            o.apply(f);
        }
    }
}

impl Subtitles {
    /// Prepare to remove the text that comes and goes in `detections`; None if there's none.
    /// `frames` (sampled across the video) give a starting clean room for pixels that have
    /// text on them from the very first frame.
    pub fn fit(frames: &[Frame], detections: &[&Detection]) -> Option<Subtitles> {
        let first = frames.first()?;
        let (w, h) = (first.w, first.h);
        let tracks: Vec<&[Span]> = detections.iter().filter(|d| !d.spans.is_empty()).map(|d| &d.spans[..]).collect();
        let mut spans: Vec<Text> = vec![];
        for (track, d) in tracks.iter().enumerate() {
            // Pad by 60% of the text height (at least the track's usual line height, since a
            // word like "no" boxes shorter than its plate): catches shadows, outlines, plates.
            let mut heights: Vec<usize> = d.iter().map(|s| s.bbox.3 - s.bbox.1).collect();
            let usual = *heights.select_nth_unstable(d.len() / 2).1;
            for &s in d.iter() {
                let line = s.bbox.3 - s.bbox.1;
                let p = line.max(usual) * 6 / 10 + 4;
                // Even edges, so every chroma pixel is wholly in or out.
                let (lo, hi) = (|v: usize| v.saturating_sub(p) & !1, |v: usize, end: usize| ((v + p + 1) & !1).min(end));
                let bbox = (lo(s.bbox.0), lo(s.bbox.1), hi(s.bbox.2, w), hi(s.bbox.3, h));
                spans.push(Text { start: s.start, end: s.end, bbox, line, track });
            }
        }
        if spans.is_empty() {
            return None;
        }
        // The lines of one subtitle are found as separate boxes, but its plate runs between
        // and around them: give each box the whole subtitle's (everything on screen with it
        // that touches it), so all of the plate is protected and removed.
        let mut grew = true;
        while grew {
            grew = false;
            for a in 0..spans.len() {
                for b in 0..spans.len() {
                    let (sa, sb) = (spans[a], spans[b]);
                    // On screen together for most of the shorter one's time: lines of one
                    // subtitle, not the next subtitle that follows it.
                    let shared = sa.end.min(sb.end) - sa.start.max(sb.start);
                    let together = shared > 0.5 * (sa.end - sa.start).min(sb.end - sb.start);
                    if together && touches(sa.bbox, sb.bbox) && union(sa.bbox, sb.bbox) != sa.bbox {
                        spans[a].bbox = union(sa.bbox, sb.bbox);
                        spans[a].line = sa.line.min(sb.line);
                        grew = true;
                    }
                }
            }
        }
        spans.sort_by(|a, b| a.start.total_cmp(&b.start));

        // Clean room: each pixel's median over sampled frames when no text was on it.
        let mut region = vec![false; w * h];
        for s in &spans {
            for y in s.bbox.1..s.bbox.3 {
                region[y * w + s.bbox.0..y * w + s.bbox.2].fill(true);
            }
        }
        // Per sampled frame, the boxes of the spans on screen then (usually none or one), so
        // each pixel checks only those instead of every span.
        let active: Vec<Vec<(usize, usize, usize, usize)>> = frames
            .iter()
            .map(|f| {
                let t = f.pts.seconds();
                spans.iter().filter(|s| s.start <= t && t <= s.end).map(|s| s.bbox).collect()
            })
            .collect();
        let covered_at = |k: usize, x: usize, y: usize| active[k].iter().any(|b| x >= b.0 && x < b.2 && y >= b.1 && y < b.3);
        let median = |values: &mut Vec<u8>| {
            let mid = values.len() / 2;
            (!values.is_empty()).then(|| *values.select_nth_unstable(mid).1)
        };
        let (mut bg_y, mut bg_uv) = (vec![0u8; w * h], vec![128u8; w * h / 2]);
        let mut values = Vec::with_capacity(frames.len());
        for i in (0..w * h).filter(|&i| region[i]) {
            let (x, y) = (i % w, i / w);
            values.clear();
            values.extend(frames.iter().enumerate().filter(|&(k, _)| !covered_at(k, x, y)).map(|(_, f)| f.y[i]));
            if let Some(m) = median(&mut values) {
                bg_y[i] = m;
            }
            if x % 2 == 0 && y % 2 == 0 {
                let c = (y / 2) * w + x;
                for k in 0..2 {
                    values.clear();
                    values.extend(frames.iter().enumerate().filter(|&(j, _)| !covered_at(j, x, y)).map(|(_, f)| f.uv[c + k]));
                    if let Some(m) = median(&mut values) {
                        bg_uv[c + k] = m;
                    }
                }
            }
        }
        let region: Vec<usize> = (0..w * h).filter(|&i| region[i]).collect();
        let plates = tracks.iter().map(|d| plate(frames, d, &bg_y, &bg_uv)).collect();
        Some(Subtitles { w, spans, plates, region, bg_y, bg_uv, covered: vec![false; w * h] })
    }

    /// Remove on-screen text from the next frame, in place. Frames must arrive in order.
    pub fn apply(&mut self, f: &mut Frame) {
        let (w, t) = (self.w, f.pts.seconds());
        let within = |m: f64| move |s: &&Text| s.start - m <= t && t <= s.end + m;
        let near = within(SPAN_MARGIN);

        // 1. Update the clean room from every tracked pixel with no text on it right now.
        for s in self.spans.iter().filter(within(PROTECT_MARGIN)) {
            for y in s.bbox.1..s.bbox.3 {
                self.covered[y * w + s.bbox.0..y * w + s.bbox.2].fill(true);
            }
        }
        for &i in &self.region {
            if !self.covered[i] {
                self.bg_y[i] = f.y[i];
                let (x, y) = (i % w, i / w);
                if x % 2 == 0 && y % 2 == 0 {
                    let c = (y / 2) * w + x;
                    self.bg_uv[c] = f.uv[c];
                    self.bg_uv[c + 1] = f.uv[c + 1];
                }
            }
        }
        for s in self.spans.iter().filter(within(PROTECT_MARGIN)) {
            for y in s.bbox.1..s.bbox.3 {
                self.covered[y * w + s.bbox.0..y * w + s.bbox.2].fill(false);
            }
        }

        // 2. Replace whatever differs from the clean room under the text on screen. Boxes on
        //    screen together that touch (the lines of one subtitle) are handled as one, so
        //    the border the fill is matched along lies outside the whole plate, not between
        //    its lines.
        let mut boxes: Vec<Text> = vec![];
        for &s in self.spans.iter().filter(near) {
            let mut b = s;
            while let Some(k) = boxes.iter().position(|o| touches(o.bbox, b.bbox)) {
                let o = boxes.swap_remove(k);
                b = Text { bbox: union(b.bbox, o.bbox), line: b.line.min(o.line), ..b };
            }
            boxes.push(b);
        }
        for b in boxes {
            let (x0, y0, x1, y1) = b.bbox;
            let (sw, sh) = (x1 - x0, y1 - y0);
            // Overlay = differs from the clean room. On a plate, only the plate (and the
            // letters on it): elsewhere in the box a difference is the scene having moved.
            // Grown to catch soft edges, where it blends into the scene.
            let overlay = |i: usize| differs(f, &self.bg_y, &self.bg_uv, i);
            let hit: Vec<bool> = (y0..y1).flat_map(|y| (x0..x1).map(move |x| y * w + x)).map(overlay).collect();
            let hit = match self.plates[b.track] {
                Some(p) => plate_rows(f, &hit, b.bbox, p, b.line),
                None => hit,
            };
            let hit = dilate(&hit, sw, sh, EDGE_GROW);
            // Two fills: the clean room matched to the scene now (sharp, but shows the scene as
            // it was), and the current frame spread in from around the overlay (soft, but
            // current). The second takes over where the scene around the overlay no longer
            // matches the clean room: it has moved since, so behind the overlay likely has too.
            let fix = Correction::new(f, &self.bg_y, &self.bg_uv, b.bbox);
            let stale = Stale::new(f, &self.bg_y, &fix, &hit, b.bbox, (b.line / 3).max(2));
            let now = stale.moved.then(|| Inpaint::new(f, &hit, b.bbox));
            let clamp = |v: f32| v.round().clamp(0.0, 255.0) as u8;
            for y in y0..y1 {
                for x in x0..x1 {
                    let k = (y - y0) * sw + x - x0;
                    if hit[k] {
                        let (i, c, d) = (y * w + x, (y / 2) * w + x / 2 * 2, fix.at(x, y));
                        let then = [self.bg_y[i] as f32 + d[0], self.bg_uv[c] as f32 + d[1], self.bg_uv[c + 1] as f32 + d[2]];
                        let fill = match &now {
                            Some(now) => {
                                let a = ((stale.at(x, y) - STALE_FROM) / (STALE_TO - STALE_FROM)).clamp(0.0, 1.0);
                                let kc = (y - y0) / 2 * (sw / 2) + (x - x0) / 2;
                                let now = [now.y[k], now.u[kc], now.v[kc]];
                                std::array::from_fn(|j| then[j] * (1.0 - a) + now[j] * a)
                            }
                            None => then,
                        };
                        f.y[i] = clamp(fill[0]);
                        f.uv[c] = clamp(fill[1]);
                        f.uv[c + 1] = clamp(fill[2]);
                    }
                }
            }
        }
    }
}

/// A track's plate colour, if its text sits on a solid box: one colour, unlike the clean
/// room, covering most of the text's box whenever it's on screen.
fn plate(frames: &[Frame], spans: &[Span], bg_y: &[u8], bg_uv: &[u8]) -> Option<[u8; 3]> {
    let (mut seen, mut px) = (0usize, vec![]);
    for f in frames {
        let t = f.pts.seconds();
        for s in spans.iter().filter(|s| s.start <= t && t <= s.end) {
            for y in (s.bbox.1..s.bbox.3).step_by(2) {
                for x in (s.bbox.0..s.bbox.2).step_by(2) {
                    let (i, c) = (y * f.w + x, (y / 2) * f.w + x / 2 * 2);
                    seen += 1;
                    if differs(f, bg_y, bg_uv, i) {
                        px.push([f.y[i], f.uv[c], f.uv[c + 1]]);
                    }
                }
            }
        }
    }
    let mut bins = [0usize; 34];
    px.iter().for_each(|p| bins[p[0] as usize / 8 + 1] += 1);
    let b = (1..33).max_by_key(|&b| bins[b - 1] + bins[b] + bins[b + 1])?;
    if ((bins[b - 1] + bins[b] + bins[b + 1]) as f32) < PLATE_COVER * seen as f32 {
        return None;
    }
    let mut on: Vec<[u8; 3]> = px.into_iter().filter(|p| (p[0] as usize / 8 + 1).abs_diff(b) <= 1).collect();
    let mid = on.len() / 2;
    Some(std::array::from_fn(|k| on.select_nth_unstable_by_key(mid, |p| p[k]).1[k]))
}

/// The plate in a box, row by row: each row's run of plate-coloured pixels (bridging gaps up
/// to a text line wide, for letters) with the most overlay in it, filled whole so the letters
/// on it go too. Plate colour alone, not overlay, links a run: where the scene behind is as dark as the
/// plate, the plate there doesn't differ from the clean room. But a run needs a text line's
/// worth of overlay, or it's dark scene, not a plate.
fn plate_rows(f: &Frame, hit: &[bool], (x0, y0, x1, y1): Rect, p: [u8; 3], line: usize) -> Vec<bool> {
    let (w, sw) = (f.w, x1 - x0);
    let gap = line.max(2);
    let near = |a: u8, b: u8, tol: i32| (a as i32 - b as i32).abs() <= tol;
    let mut out = vec![false; hit.len()];
    for y in y0..y1 {
        let row = (y - y0) * sw;
        let is_plate = |x: usize| {
            let (i, c) = (y * w + x, (y / 2) * w + x / 2 * 2);
            near(f.y[i], p[0], PLATE_LUMA) && near(f.uv[c], p[1], PLATE_CHROMA) && near(f.uv[c + 1], p[2], PLATE_CHROMA)
        };
        // Runs as (start, end, plate pixels, of which overlay): the best so far and the current.
        let mut best = (0, 0, 0, 0);
        let mut run: Option<(usize, usize, usize, usize)> = None;
        for x in (x0..x1).filter(|&x| is_plate(x)) {
            let o = hit[row + x - x0] as usize;
            let r = match run {
                Some((s, e, n, m)) if x - e <= gap => (s, x, n + 1, m + o),
                _ => (x, x, 1, o),
            };
            if r.3 > best.3 {
                best = r;
            }
            run = Some(r);
        }
        let (s, e, n, m) = best;
        if m >= line && e + 1 - s >= line && n * 100 >= (e + 1 - s) * PLATE_SHARE {
            out[row + s - x0..=row + e - x0].fill(true);
        }
    }
    out
}

/// How far the scene around an overlay has moved since the clean room was taken, spread in
/// over the overlay. Measured on blocks about a third of a text line across: the mean
/// difference from the (matched) clean room cancels out over texture and noise, but not where
/// something moved. Kept on that coarse grid, since it's smooth anyway.
struct Stale {
    origin: (usize, usize),
    cell: usize,
    cols: usize,
    rows: usize,
    values: Vec<f32>,
    /// Whether anything behind the overlay is likely to have moved at all.
    moved: bool,
}

impl Stale {
    fn new(f: &Frame, bg_y: &[u8], fix: &Correction, mask: &[bool], (x0, y0, x1, y1): Rect, cell: usize) -> Stale {
        let (w, sw) = (f.w, x1 - x0);
        let (cols, rows) = (sw.div_ceil(cell), (y1 - y0).div_ceil(cell));
        let (mut sum, mut n, mut all) = (vec![0.0f32; cols * rows], vec![0usize; cols * rows], vec![0usize; cols * rows]);
        for y in y0..y1 {
            for x in x0..x1 {
                let c = (y - y0) / cell * cols + (x - x0) / cell;
                all[c] += 1;
                if !mask[(y - y0) * sw + x - x0] {
                    sum[c] += f.y[y * w + x] as f32 - bg_y[y * w + x] as f32 - fix.at(x, y)[0];
                    n[c] += 1;
                }
            }
        }
        // A block mostly under the overlay is unknown, filled in from the blocks around it.
        let known: Vec<bool> = (0..cols * rows).map(|c| n[c] * 2 >= all[c]).collect();
        let mut values: Vec<f32> = (0..cols * rows).map(|c| if known[c] { (sum[c] / n[c] as f32).abs() } else { 0.0 }).collect();
        harmonic(&mut values, &known, cols, rows);
        let moved = (0..cols * rows).any(|c| !known[c] && values[c] > STALE_FROM);
        Stale { origin: (x0, y0), cell, cols, rows, values, moved }
    }

    /// The staleness at a pixel, interpolated between block centres.
    fn at(&self, x: usize, y: usize) -> f32 {
        let pos = |v: usize, o: usize, len: usize| {
            let p = ((v - o) as f32 / self.cell as f32 - 0.5).clamp(0.0, (len - 1) as f32);
            let i = (p as usize).min(len.saturating_sub(2));
            (i, (p - i as f32).min(1.0))
        };
        let ((i, s), (j, t)) = (pos(x, self.origin.0, self.cols), pos(y, self.origin.1, self.rows));
        let v = |i: usize, j: usize| self.values[j.min(self.rows - 1) * self.cols + i.min(self.cols - 1)];
        (v(i, j) * (1.0 - s) + v(i + 1, j) * s) * (1.0 - t) + (v(i, j + 1) * (1.0 - s) + v(i + 1, j + 1) * s) * t
    }
}

/// A box's masked pixels filled from the current frame around them: the smoothest surface
/// that meets the unmasked pixels (so it carries on whatever the scene is doing now), solved
/// coarse to fine. Box-local planes: luma `sw * sh`, Cb and Cr `sw/2 * sh/2`.
struct Inpaint {
    y: Vec<f32>,
    u: Vec<f32>,
    v: Vec<f32>,
}

impl Inpaint {
    fn new(f: &Frame, mask: &[bool], (x0, y0, x1, y1): Rect) -> Inpaint {
        let (w, sw, sh) = (f.w, x1 - x0, y1 - y0);
        let known: Vec<bool> = mask.iter().map(|&m| !m).collect();
        let mut y: Vec<f32> = (y0..y1).flat_map(|y| (x0..x1).map(move |x| f.y[y * w + x] as f32)).collect();
        harmonic(&mut y, &known, sw, sh);
        let (cw, ch) = (sw / 2, sh / 2);
        let known_c: Vec<bool> = chroma_mask(mask, sw, sh).iter().map(|&m| !m).collect();
        let plane = |k: usize| -> Vec<f32> {
            let mut p: Vec<f32> = (0..ch).flat_map(|j| (0..cw).map(move |i| f.uv[(y0 / 2 + j) * w + x0 + 2 * i + k] as f32)).collect();
            harmonic(&mut p, &known_c, cw, ch);
            p
        };
        Inpaint { y, u: plane(0), v: plane(1) }
    }
}

/// Fill the unknown values of `v` (w by h) with the smoothest surface through the known ones:
/// start from a half-size solve, then relax.
fn harmonic(v: &mut [f32], known: &[bool], w: usize, h: usize) {
    if !known.iter().any(|&k| k) || known.iter().all(|&k| k) {
        return;
    }
    if w > 8 && h > 8 {
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        let (mut cv, mut ck, mut n) = (vec![0.0f32; cw * ch], vec![false; cw * ch], vec![0.0f32; cw * ch]);
        for i in (0..w * h).filter(|&i| known[i]) {
            let c = (i / w / 2) * cw + (i % w) / 2;
            cv[c] += v[i];
            n[c] += 1.0;
            ck[c] = true;
        }
        (0..cw * ch).filter(|&c| ck[c]).for_each(|c| cv[c] /= n[c]);
        harmonic(&mut cv, &ck, cw, ch);
        (0..w * h).filter(|&i| !known[i]).for_each(|i| v[i] = cv[(i / w / 2) * cw + (i % w) / 2]);
    } else {
        let (s, n) = (0..w * h).filter(|&i| known[i]).fold((0.0, 0.0), |(s, n), i| (s + v[i], n + 1.0));
        (0..w * h).filter(|&i| !known[i]).for_each(|i| v[i] = s / n);
    }
    let unknown: Vec<usize> = (0..w * h).filter(|&i| !known[i]).collect();
    for _ in 0..INPAINT_STEPS {
        for &i in &unknown {
            let (x, y) = (i % w, i / w);
            let (mut s, mut n) = (0.0, 0.0);
            for (ok, j) in [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)] {
                if ok {
                    s += v[j];
                    n += 1.0;
                }
            }
            v[i] += 1.5 * (s / n - v[i]);
        }
    }
}

/// How the scene now differs from the clean room inside a subtitle box (luma, Cb, Cr), so
/// the fill matches the scene now instead of seconds ago. Measured along the box's border,
/// which the padding keeps clear of the text, and spread inward as the smoothest surface
/// that meets the border (a membrane stretched over it): a sharp change at one point of the
/// border, like an arm crossing it, fades out instead of streaking across the box. Solved on
/// a coarse grid, since it's smooth anyway.
struct Correction {
    /// Grid node positions along each axis (evenly spaced, the last at the box's edge).
    x: Vec<usize>,
    y: Vec<usize>,
    spacing: usize,
    nodes: Vec<[f32; 3]>,
}

/// Correction grid: at least this many pixels between nodes, and about this many rows.
const GRID_MIN: usize = 4;
const GRID_ROWS: usize = 8;
/// Relaxation passes over the correction grid.
const SOLVE_STEPS: usize = 60;

impl Correction {
    fn new(f: &Frame, bg_y: &[u8], bg_uv: &[u8], (x0, y0, x1, y1): Rect) -> Correction {
        let w = f.w;
        let diff = |x: usize, y: usize| {
            let (i, c) = (y * w + x, (y / 2) * w + x / 2 * 2);
            let d = |now: u8, then: u8| now as f32 - then as f32;
            [d(f.y[i], bg_y[i]), d(f.uv[c], bg_uv[c]), d(f.uv[c + 1], bg_uv[c + 1])]
        };
        let g = ((y1 - y0) / GRID_ROWS).max(GRID_MIN);
        let axis = |a: usize, b: usize| -> Vec<usize> { (0..=(b - 1 - a).div_ceil(g).max(1)).map(|i| (a + i * g).min(b - 1)).collect() };
        let (xs, ys) = (axis(x0, x1), axis(y0, y1));
        let (cw, ch) = (xs.len(), ys.len());
        // Border nodes: the average difference along the border, within half a cell.
        let mean = |pts: &mut dyn Iterator<Item = (usize, usize)>| {
            let (mut sum, mut n) = ([0.0f32; 3], 0.0);
            for (x, y) in pts {
                let d = diff(x, y);
                (0..3).for_each(|k| sum[k] += d[k]);
                n += 1.0;
            }
            sum.map(|s| s / n)
        };
        let near = |v: usize, a: usize, b: usize| v.saturating_sub(g / 2).max(a)..(v + g / 2 + 1).min(b);
        let mut nodes = vec![[0.0f32; 3]; cw * ch];
        for (i, &x) in xs.iter().enumerate() {
            nodes[i] = mean(&mut near(x, x0, x1).map(|x| (x, y0)));
            nodes[(ch - 1) * cw + i] = mean(&mut near(x, x0, x1).map(|x| (x, y1 - 1)));
        }
        for (j, &y) in ys.iter().enumerate() {
            nodes[j * cw] = mean(&mut near(y, y0, y1).map(|y| (x0, y)));
            nodes[j * cw + cw - 1] = mean(&mut near(y, y0, y1).map(|y| (x1 - 1, y)));
        }
        // Interior: start from a top-to-bottom blend, then relax toward the membrane.
        for j in 1..ch - 1 {
            let t = j as f32 / (ch - 1) as f32;
            for i in 1..cw - 1 {
                let (top, bottom) = (nodes[i], nodes[(ch - 1) * cw + i]);
                nodes[j * cw + i] = std::array::from_fn(|k| top[k] * (1.0 - t) + bottom[k] * t);
            }
        }
        for _ in 0..SOLVE_STEPS {
            for j in 1..ch - 1 {
                for i in 1..cw - 1 {
                    let n = j * cw + i;
                    let (l, r, u, d) = (nodes[n - 1], nodes[n + 1], nodes[n - cw], nodes[n + cw]);
                    for k in 0..3 {
                        let target = (l[k] + r[k] + u[k] + d[k]) / 4.0;
                        nodes[n][k] += 1.8 * (target - nodes[n][k]);
                    }
                }
            }
        }
        Correction { x: xs, y: ys, spacing: g, nodes }
    }

    /// The correction at a pixel inside the box, interpolated from the grid.
    fn at(&self, x: usize, y: usize) -> [f32; 3] {
        let cell = |axis: &[usize], v: usize| {
            let i = ((v - axis[0]) / self.spacing).min(axis.len() - 2);
            (i, (v - axis[i]) as f32 / (axis[i + 1] - axis[i]).max(1) as f32)
        };
        let ((i, s), (j, t), cw) = (cell(&self.x, x), cell(&self.y, y), self.x.len());
        let n = |i: usize, j: usize| self.nodes[j * cw + i];
        let (a, b, c, d) = (n(i, j), n(i + 1, j), n(i, j + 1), n(i + 1, j + 1));
        std::array::from_fn(|k| (a[k] * (1.0 - s) + b[k] * s) * (1.0 - t) + (c[k] * (1.0 - s) + d[k] * s) * t)
    }
}

/// `mask` (w by h) grown by `r` pixels in every direction.
fn dilate(mask: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    let mut rows = vec![false; w * h];
    for y in 0..h {
        for x in (0..w).filter(|&x| mask[y * w + x]) {
            rows[y * w + x.saturating_sub(r)..y * w + (x + r + 1).min(w)].fill(true);
        }
    }
    let mut out = vec![false; w * h];
    for y in 0..h {
        for yy in y.saturating_sub(r)..(y + r + 1).min(h) {
            for x in 0..w {
                out[y * w + x] |= rows[yy * w + x];
            }
        }
    }
    out
}

/// Whether a pixel differs from the clean room.
fn differs(f: &Frame, bg_y: &[u8], bg_uv: &[u8], i: usize) -> bool {
    let c = (i / f.w / 2) * f.w + (i % f.w) / 2 * 2;
    let d = |now: u8, then: u8| (now as i32 - then as i32).abs();
    d(f.y[i], bg_y[i]) > DIFF_LUMA || d(f.uv[c], bg_uv[c]) > DIFF_CHROMA || d(f.uv[c + 1], bg_uv[c + 1]) > DIFF_CHROMA
}

/// A box in frame pixels: (x0, y0, x1, y1), end exclusive.
type Rect = (usize, usize, usize, usize);

/// Whether two boxes overlap or share an edge.
fn touches(a: Rect, b: Rect) -> bool {
    a.0 <= b.2 && b.0 <= a.2 && a.1 <= b.3 && b.1 <= a.3
}

fn union(a: Rect, b: Rect) -> Rect {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

/// Which chroma pixels a luma mask touches (each chroma pixel covers 2x2 luma pixels).
fn chroma_mask(luma: &[bool], w: usize, h: usize) -> Vec<bool> {
    let cw = w / 2;
    (0..cw * (h / 2))
        .map(|i| {
            let j = (i / cw) * 2 * w + (i % cw) * 2;
            luma[j] || luma[j + 1] || luma[j + w] || luma[j + w + 1]
        })
        .collect()
}

impl Overlay {
    /// Learn one overlay. A solid one also takes in its soft fringe (pixels next to the mask
    /// that look more like the overlay than like the scene around them), then is learned
    /// again: unmasked fringe would otherwise feed the overlay's colour into the fill.
    fn fit(frames: &[Frame], pixels: &[usize], blocked: &[bool]) -> Overlay {
        let (overlay, colour) = Self::fit_once(frames, pixels, blocked);
        let Some(colour) = colour else { return overlay };
        // Grow through logo-coloured pixels a few rounds, so the fringe can follow a letter's
        // edge however far the detection mask was cut short (OCR boxes can sit off the text).
        let (mut all, mut blocked) = (pixels.to_vec(), blocked.to_vec());
        for _ in 0..FRINGE_ROUNDS {
            let fringe = fringe(frames, &all, &blocked, colour);
            if fringe.is_empty() {
                break;
            }
            for &i in &fringe {
                blocked[i] = true;
            }
            all.extend(fringe);
        }
        if all.len() == pixels.len() {
            return overlay;
        }
        Self::fit_once(frames, &all, &blocked).0
    }

    /// One fit: the overlay, and its colour (Y, Cb, Cr) if it's solid.
    fn fit_once(frames: &[Frame], pixels: &[usize], blocked: &[bool]) -> (Overlay, Option<[f32; 3]>) {
        let (w, h) = (frames[0].w, frames[0].h);
        let (cw, ch) = (w / 2, h / 2);

        let mut covered = vec![false; w * h];
        for &i in pixels {
            covered[i] = true;
        }
        let y_idx: Vec<usize> = (0..w * h).filter(|&i| covered[i]).collect();
        let uv_covered = chroma_mask(&covered, w, h);
        let uv_idx: Vec<usize> = (0..cw * ch).filter(|&i| uv_covered[i]).collect();

        // Guess the real value under each covered pixel from its closest uncovered neighbours.
        let y_nb = neighbours(blocked, w, h, &y_idx, SEARCH);
        let uv_nb = neighbours(&chroma_mask(blocked, w, h), cw, ch, &uv_idx, SEARCH / 2);
        let mut ys = vec![Samples::new(); y_idx.len()];
        let mut us = vec![Samples::new(); uv_idx.len()];
        let mut vs = vec![Samples::new(); uv_idx.len()];
        for f in frames {
            for (k, &i) in y_idx.iter().enumerate() {
                if let Some(g) = blend(&y_nb[k], |j| f.y[j]) {
                    ys[k].push((f.y[i] as f32, g));
                }
            }
            for (k, &i) in uv_idx.iter().enumerate() {
                if let Some(g) = blend(&uv_nb[k], |j| f.uv[2 * j]) {
                    us[k].push((f.uv[2 * i] as f32, g));
                }
                if let Some(g) = blend(&uv_nb[k], |j| f.uv[2 * j + 1]) {
                    vs[k].push((f.uv[2 * i + 1] as f32, g));
                }
            }
        }

        // Shared model: alternate opacity-per-pixel given the colour, and colour given opacity.
        // Start from the overlay's own colour: what's seen where it differs most from the guess.
        let mut overlay_y = starting_colour(&ys).unwrap_or(235.0);
        let mut alpha = vec![0f32; y_idx.len()];
        for _ in 0..4 {
            for (k, s) in ys.iter().enumerate() {
                let (num, den) = s.iter().fold((0.0, 0.0), |(n, d), &(seen, g)| {
                    (n + (seen - g) * (overlay_y - g), d + (overlay_y - g).powi(2))
                });
                alpha[k] = if den > 0.0 { (num / den).clamp(0.0, 0.85) } else { 0.0 };
            }
            overlay_y = colour(&ys, &alpha).unwrap_or(overlay_y);
        }

        // Per-pixel model, trusted in proportion to how much the background changed.
        let (mut y_a, mut y_b) = (Vec::with_capacity(ys.len()), Vec::with_capacity(ys.len()));
        for (s, &al) in ys.iter().zip(&alpha) {
            let (a0, b0) = (1.0 - al, al * overlay_y);
            let n = s.len() as f32;
            if n < 2.0 {
                y_a.push(a0);
                y_b.push(b0);
                continue;
            }
            let mx = s.iter().map(|p| p.1).sum::<f32>() / n;
            let my = s.iter().map(|p| p.0).sum::<f32>() / n;
            let var = s.iter().map(|p| (p.1 - mx).powi(2)).sum::<f32>() / n;
            let cov = s.iter().map(|p| (p.1 - mx) * (p.0 - my)).sum::<f32>() / n;
            let a = ((cov + OPACITY_PRIOR * a0) / (var + OPACITY_PRIOR)).clamp(0.3, 1.0);
            let trust = var / (var + STATIC_PRIOR);
            y_a.push(trust * a + (1.0 - trust) * a0);
            y_b.push(trust * (my - a * mx) + (1.0 - trust) * b0);
        }

        // Chroma uses the average opacity of the 2x2 luma pixels it covers.
        let mut alpha_at = vec![0f32; w * h];
        for (&i, &al) in y_idx.iter().zip(&alpha) {
            alpha_at[i] = al;
        }
        let uv_alpha: Vec<f32> = uv_idx
            .iter()
            .map(|&i| {
                let j = (i / cw) * 2 * w + (i % cw) * 2;
                (alpha_at[j] + alpha_at[j + 1] + alpha_at[j + w] + alpha_at[j + w + 1]) / 4.0
            })
            .collect();
        let overlay_uv = [colour(&us, &uv_alpha).unwrap_or(128.0), colour(&vs, &uv_alpha).unwrap_or(128.0)];

        let xs = y_idx.iter().map(|&i| i % w);
        let rows = y_idx.iter().map(|&i| i / w);
        let bbox = (
            xs.clone().min().unwrap_or(1).max(1) - 1,
            rows.clone().min().unwrap_or(1).max(1) - 1,
            (xs.max().unwrap_or(0) + 2).min(w),
            (rows.max().unwrap_or(0) + 2).min(h),
        );

        // A solid overlay (its core is opaque) is filled from neighbours everywhere, soft edges
        // included: undoing barely-visible edge pixels only magnifies noise into speckles.
        let mut sorted = alpha.clone();
        sorted.sort_by(f32::total_cmp);
        let solid = sorted.get(sorted.len() * 9 / 10).is_some_and(|&a| a >= OPAQUE);
        // Fill neighbours are searched much further than guess neighbours: deep inside a big
        // solid block (thick letters, lines merged together) the nearest clean pixel can be far.
        let fill = |nb: Vec<Neighbours>| -> Vec<Option<Neighbours>> {
            nb.into_iter().map(|n| (solid && n.len() >= 2).then_some(n)).collect()
        };
        let (y_fill, uv_fill) = if solid {
            let uv_blocked = chroma_mask(blocked, w, h);
            (fill(neighbours(blocked, w, h, &y_idx, FILL_SEARCH)), fill(neighbours(&uv_blocked, cw, ch, &uv_idx, FILL_SEARCH / 2)))
        } else {
            (vec![None; y_idx.len()], vec![None; uv_idx.len()])
        };

        let relax = |idx: &[usize], fill: &[Option<Neighbours>], pw: usize, ph: usize| -> Vec<(usize, [usize; 4])> {
            idx.iter()
                .zip(fill)
                .filter(|(i, f)| f.is_some() && **i % pw > 0 && **i % pw + 1 < pw && **i / pw > 0 && **i / pw + 1 < ph)
                .map(|(&i, _)| (i, [i - 1, i + 1, i - pw, i + pw]))
                .collect()
        };
        let (y_relax, uv_relax) = (relax(&y_idx, &y_fill, w, h), relax(&uv_idx, &uv_fill, cw, ch));
        let colour = solid.then_some([overlay_y, overlay_uv[0], overlay_uv[1]]);
        (Overlay { w, y_idx, y_a, y_b, y_fill, uv_idx, uv_alpha, overlay_uv, uv_fill, y_relax, uv_relax, bbox }, colour)
    }

    fn apply(&self, f: &mut Frame) {
        let clamp = |v: f32| v.round().clamp(0.0, 255.0) as u8;
        for (k, &i) in self.y_idx.iter().enumerate() {
            f.y[i] = match &self.y_fill[k] {
                Some(nb) => clamp(blend(nb, |j| f.y[j]).unwrap_or_default()),
                None => clamp((f.y[i] as f32 - self.y_b[k]) / self.y_a[k]),
            };
        }
        for (k, &i) in self.uv_idx.iter().enumerate() {
            let al = self.uv_alpha[k];
            for c in 0..2 {
                f.uv[2 * i + c] = match &self.uv_fill[k] {
                    Some(nb) => clamp(blend(nb, |j| f.uv[2 * j + c]).unwrap_or_default()),
                    None => clamp((f.uv[2 * i + c] as f32 - al * self.overlay_uv[c]) / (1.0 - al)),
                };
            }
        }
        // Smooth the fill: each filled pixel becomes the average of its 4 neighbours, a few
        // times over. Turns the straight streaks of 8-direction filling into smooth blends.
        let average = |v: [u8; 4]| ((v.iter().map(|&x| x as u16).sum::<u16>() + 2) / 4) as u8;
        for _ in 0..RELAX_STEPS {
            for &(i, n) in &self.y_relax {
                f.y[i] = average(n.map(|j| f.y[j]));
            }
            for &(i, n) in &self.uv_relax {
                for c in 0..2 {
                    f.uv[2 * i + c] = average(n.map(|j| f.uv[2 * j + c]));
                }
            }
        }
        self.despeckle(f);
    }

    /// 3x3 median over the repaired luma pixels, reading from a copy of just that region.
    fn despeckle(&self, f: &mut Frame) {
        let (x0, y0, x1, y1) = self.bbox;
        let sw = x1 - x0;
        let strip: Vec<u8> = (y0..y1).flat_map(|y| &f.y[y * self.w + x0..y * self.w + x1]).copied().collect();
        for &i in &self.y_idx {
            let (x, y) = (i % self.w, i / self.w);
            if x <= x0 || y <= y0 || x + 1 >= x1 || y + 1 >= y1 {
                continue;
            }
            let (sx, sy) = (x - x0, y - y0);
            let mut v = [0u8; 9];
            for (n, slot) in v.iter_mut().enumerate() {
                *slot = strip[(sy + n / 3 - 1) * sw + sx + n % 3 - 1];
            }
            f.y[i] = *v.select_nth_unstable(4).1;
        }
    }
}

/// Pixels within `FRINGE` of a solid overlay's mask whose median colour has moved at least
/// `FRINGE_SHARE` of the way from the scene around them toward the overlay's colour.
fn fringe(frames: &[Frame], pixels: &[usize], blocked: &[bool], colour: [f32; 3]) -> Vec<usize> {
    let (w, h) = (frames[0].w, frames[0].h);
    // Medians are needed for the fringe ring and the scene just beyond it.
    let near = grow_set(pixels, w, h, 2 * FRINGE + SCENE_RING);
    let candidates: Vec<usize> = grow_set(pixels, w, h, FRINGE).into_iter().filter(|&i| !blocked[i]).collect();

    // Median colour of every pixel involved.
    let mut median = vec![[0f32; 3]; w * h];
    let mut column = Vec::with_capacity(frames.len());
    for &i in &near {
        let c = (i / w / 2) * w + (i % w) / 2 * 2;
        for (k, plane) in [(0, i), (1, c), (2, c + 1)] {
            column.clear();
            column.extend(frames.iter().map(|f| if k == 0 { f.y[plane] } else { f.uv[plane] }));
            let mid = column.len() / 2;
            median[i][k] = *column.select_nth_unstable(mid).1 as f32;
        }
    }
    let is_candidate = {
        let mut m = vec![false; w * h];
        for &i in &candidates {
            m[i] = true;
        }
        m
    };
    candidates
        .iter()
        .copied()
        .filter(|&i| {
            // Scene colour: average median of nearby pixels that are neither mask nor fringe
            // candidates, so the window must reach past the fringe ring.
            let (x, y) = (i % w, i / w);
            let r = FRINGE + SCENE_RING;
            let mut scene = [0f32; 3];
            let mut n = 0.0;
            for yy in y.saturating_sub(r)..(y + r + 1).min(h) {
                for xx in x.saturating_sub(r)..(x + r + 1).min(w) {
                    let j = yy * w + xx;
                    if !blocked[j] && !is_candidate[j] {
                        for k in 0..3 {
                            scene[k] += median[j][k];
                        }
                        n += 1.0;
                    }
                }
            }
            // How far this pixel has moved from the scene's colour toward the overlay's (0 = pure
            // scene, 1 = pure overlay). Soft edges are blends, so even 30% means "overlay here".
            let scene = scene.map(|v| v / n);
            let weight = [1.0, 2.0, 2.0];
            let (mut along, mut length) = (0.0, 0.0);
            for k in 0..3 {
                along += weight[k] * (median[i][k] - scene[k]) * (colour[k] - scene[k]);
                length += weight[k] * (colour[k] - scene[k]).powi(2);
            }
            n > 0.0 && length > 0.0 && along / length >= FRINGE_SHARE
        })
        .collect()
}

/// Indices of `pixels` grown by `r` in every direction (including the pixels themselves).
fn grow_set(pixels: &[usize], w: usize, h: usize, r: usize) -> Vec<usize> {
    let mut on = vec![false; w * h];
    for &i in pixels {
        let (x, y) = (i % w, i / w);
        for yy in y.saturating_sub(r)..(y + r + 1).min(h) {
            on[yy * w + x.saturating_sub(r)..yy * w + (x + r + 1).min(w)].fill(true);
        }
    }
    (0..w * h).filter(|&i| on[i]).collect()
}

/// For each covered pixel, the closest uncovered pixel in each of 8 directions (up to
/// `max` away), as (index, 1 / distance).
fn neighbours(covered: &[bool], w: usize, h: usize, idx: &[usize], max: usize) -> Vec<Neighbours> {
    const DIRS: [(isize, isize); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];
    idx.iter()
        .map(|&i| {
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            DIRS.iter()
                .filter_map(|&(dx, dy)| {
                    (1..=max as isize).find_map(|s| {
                        let (xx, yy) = (x + dx * s, y + dy * s);
                        if xx < 0 || yy < 0 || xx >= w as isize || yy >= h as isize {
                            return Some(None);
                        }
                        let j = yy as usize * w + xx as usize;
                        let dist = ((dx * dx + dy * dy) as f32).sqrt() * s as f32;
                        (!covered[j]).then_some(Some((j, 1.0 / dist)))
                    })?
                })
                .collect()
        })
        .collect()
}

/// Inverse-distance blend of neighbour values; None with fewer than 2 neighbours.
fn blend(nb: &[(usize, f32)], value: impl Fn(usize) -> u8) -> Option<f32> {
    (nb.len() >= 2).then(|| {
        let (sum, weight) = nb.iter().fold((0.0, 0.0), |(s, wt), &(j, inv)| (s + value(j) as f32 * inv, wt + inv));
        sum / weight
    })
}

/// Average seen value over the fifth of pixels that differ most from their guess: those
/// are mostly overlay, so this is close to the overlay's colour (dark, light or coloured).
fn starting_colour(samples: &[Samples]) -> Option<f32> {
    let mut gaps: Vec<(f32, f32)> = samples
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| {
            let n = s.len() as f32;
            let (seen, guess) = s.iter().fold((0.0, 0.0), |(a, b), p| (a + p.0, b + p.1));
            ((seen - guess).abs() / n, seen / n)
        })
        .collect();
    gaps.sort_by(|a, b| b.0.total_cmp(&a.0));
    let top = &gaps[..gaps.len().div_ceil(5)];
    (!top.is_empty()).then(|| top.iter().map(|g| g.1).sum::<f32>() / top.len() as f32)
}

/// Best single overlay colour for a plane, given each pixel's opacity.
fn colour(samples: &[Samples], alpha: &[f32]) -> Option<f32> {
    let (mut num, mut den) = (0f64, 0f64);
    for (s, &a) in samples.iter().zip(alpha).filter(|(_, a)| **a >= 0.05) {
        for &(seen, g) in s {
            num += (a * (seen - (1.0 - a) * g)) as f64;
            den += (a * a) as f64;
        }
    }
    (den > 0.0).then(|| (num / den).clamp(0.0, 255.0) as f32)
}
