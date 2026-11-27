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
/// detected start or end is a little off.
const SPAN_MARGIN: f64 = 0.3;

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
    spans: Vec<Span>,
    /// Pixels under any span: the only ones the clean room tracks.
    region: Vec<usize>,
    /// Clean-room luma (`w * h`) and chroma (`w * h / 2`); only valid in `region`.
    bg_y: Vec<u8>,
    bg_uv: Vec<u8>,
    /// Scratch: which pixels have text on them in the current frame.
    covered: Vec<bool>,
}

/// A pixel counts as overlay when it differs from the clean room by more than this.
const DIFF_LUMA: i32 = 16;
const DIFF_CHROMA: i32 = 10;
/// Edge correction is averaged over this many columns either side.
const EDGE_SMOOTH: usize = 3;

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
        let Some(first) = frames.first() else { return Remover { overlays: vec![] } };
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
        let mut spans: Vec<Span> = detections.iter().flat_map(|d| d.spans.iter().copied()).collect();
        if spans.is_empty() {
            return None;
        }
        let first = frames.first()?;
        let (w, h) = (first.w, first.h);
        for s in &mut spans {
            // Pad by 60% of the text height: catches drop shadows, outlines and plates.
            let p = (s.bbox.3 - s.bbox.1) * 6 / 10 + 4;
            s.bbox = (s.bbox.0.saturating_sub(p), s.bbox.1.saturating_sub(p), (s.bbox.2 + p).min(w), (s.bbox.3 + p).min(h));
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
        Some(Subtitles { w, spans, region, bg_y, bg_uv, covered: vec![false; w * h] })
    }

    /// Remove on-screen text from the next frame, in place. Frames must arrive in order.
    pub fn apply(&mut self, f: &mut Frame) {
        let (w, t) = (self.w, f.pts.seconds());
        let near = |s: &&Span| s.start - SPAN_MARGIN <= t && t <= s.end + SPAN_MARGIN;

        // 1. Update the clean room from every tracked pixel with no text on it right now.
        for s in self.spans.iter().filter(near) {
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
        for s in self.spans.iter().filter(near) {
            for y in s.bbox.1..s.bbox.3 {
                self.covered[y * w + s.bbox.0..y * w + s.bbox.2].fill(false);
            }
        }

        // 2. Replace whatever differs from the clean room under the text on screen.
        for s in self.spans.iter().filter(near) {
            let (x0, y0, x1, y1) = s.bbox;
            // Overlay = differs from the clean room; grown by 1 px to catch soft edges.
            let differs = |i: usize| {
                let c = (i / w / 2) * w + (i % w) / 2 * 2;
                (f.y[i] as i32 - self.bg_y[i] as i32).abs() > DIFF_LUMA
                    || (f.uv[c] as i32 - self.bg_uv[c] as i32).abs() > DIFF_CHROMA
                    || (f.uv[c + 1] as i32 - self.bg_uv[c + 1] as i32).abs() > DIFF_CHROMA
            };
            let sw = x1 - x0;
            let mut hit = vec![false; sw * (y1 - y0)];
            for y in y0..y1 {
                for x in x0..x1 {
                    if differs(y * w + x) {
                        for yy in y.saturating_sub(1).max(y0)..(y + 2).min(y1) {
                            hit[(yy - y0) * sw + x.saturating_sub(1).max(x0) - x0..(yy - y0) * sw + (x + 2).min(x1) - x0].fill(true);
                        }
                    }
                }
            }
            // Edge correction: along the box's top and bottom rows (clear of the text, thanks
            // to the padding), how does the current frame differ from the clean view? Something
            // that moved since then shows up there; shift the fill by that difference, blended
            // from top to bottom, so it matches the scene now instead of seconds ago.
            let edge = |row: usize, at: &dyn Fn(usize) -> (i32, i32)| -> Vec<f32> {
                let raw: Vec<i32> = (x0..x1).map(|x| { let (now, then) = at(row * w + x); now - then }).collect();
                (0..raw.len())
                    .map(|k| {
                        let (a, b) = (k.saturating_sub(EDGE_SMOOTH), (k + EDGE_SMOOTH + 1).min(raw.len()));
                        raw[a..b].iter().sum::<i32>() as f32 / (b - a) as f32
                    })
                    .collect()
            };
            let luma = |i: usize| (f.y[i] as i32, self.bg_y[i] as i32);
            let (top, bottom) = (edge(y0, &luma), edge(y1 - 1, &luma));
            let chroma_edge = |row: usize, k: usize| {
                let at = |i: usize| {
                    let c = (i / w / 2) * w + (i % w) / 2 * 2 + k;
                    (f.uv[c] as i32, self.bg_uv[c] as i32)
                };
                edge(row, &at)
            };
            let (ctop, cbottom) = ([chroma_edge(y0, 0), chroma_edge(y0, 1)], [chroma_edge(y1 - 1, 0), chroma_edge(y1 - 1, 1)]);

            let clamp = |v: f32| v.round().clamp(0.0, 255.0) as u8;
            for y in y0..y1 {
                let t = (y - y0) as f32 / (y1 - y0).max(1) as f32;
                for x in x0..x1 {
                    if hit[(y - y0) * sw + x - x0] {
                        let (i, k) = (y * w + x, x - x0);
                        f.y[i] = clamp(self.bg_y[i] as f32 + top[k] * (1.0 - t) + bottom[k] * t);
                        let c = (y / 2) * w + x / 2 * 2;
                        for ch in 0..2 {
                            f.uv[c + ch] = clamp(self.bg_uv[c + ch] as f32 + ctop[ch][k] * (1.0 - t) + cbottom[ch][k] * t);
                        }
                    }
                }
            }
        }
    }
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
