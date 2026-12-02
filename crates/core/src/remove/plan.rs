//! Removal strategy types and resolution (`Method`, `SmoothOptions`, `TimeRangeOverride`, `RemovePlan`).
//!
//! Shared between the `aks` Rust SDK and CLI so both expose the exact same removal options:
//! - a default [`Method`] (`auto`, `math`, `smooth`, or `inpaint`);
//! - per-detection / per-kind overrides (`logo:math`, `subs:smooth`, `logo1:inpaint`);
//! - time-range overrides (`0:00-1:00=inpaint`, `subs@1:00-end=smooth`).

use std::fmt;
use std::str::FromStr;

use crate::{Detection, Result};

/// How an overlay is removed from frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Method {
    /// Pick automatically per overlay and scene: pure-math un-blending for see-through logos,
    /// neural inpainting (`a1-lumen`) when a model is available, otherwise [`Method::Texture`].
    #[default]
    Auto,
    /// Pure-math un-blending (for see-through logos) and before/after view alignment + patch fill
    /// (for static-camera subtitles). Uses no neural model.
    Math,
    /// Instant pure-math texture-preserving fill (default non-neural fallback): smooth low-frequency
    /// pull-push color stabilized across frames + real high-frequency surface texture mirrored from
    /// clean pixels immediately above and below the mask. Uses no neural model.
    Texture,
    /// Instant pure-math soft smooth fill (no texture transfer): erases the masked pixels completely,
    /// fills via pull-push pyramid with wide rounded feathering and temporal stabilization. Ideal
    /// for masks or sections where you specifically want a clean soft blur. Uses no neural model.
    Smooth,
    /// Neural patch-inpainter (e.g. `a1-lumen`, loaded from a `.aksin` weight file).
    Inpaint,
}

impl Method {
    /// Canonical lowercase name used in CLI flags, SDK serialization, and job fingerprints.
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Auto => "auto",
            Method::Math => "math",
            Method::Texture => "texture",
            Method::Smooth => "smooth",
            Method::Inpaint => "inpaint",
        }
    }
}

impl fmt::Display for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Method {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Method::Auto),
            "math" => Ok(Method::Math),
            "texture" | "tex" | "textured" => Ok(Method::Texture),
            "smooth" | "soft-fill" | "blur" | "fill" => Ok(Method::Smooth),
            "inpaint" | "neural" => Ok(Method::Inpaint),
            other => Err(format!("unknown method '{other}' (expected auto, math, texture, smooth, or inpaint)")),
        }
    }
}

/// Tuning knobs for [`Method::Smooth`] and [`Method::Texture`].
///
/// Pixel distances (`expand`, `feather`, `border_blur`, `texture_radius`) are specified at a
/// 540p reference height and scaled automatically to the actual frame height so 540p, 720p,
/// and 1080p look consistent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SmoothOptions {
    /// Rounded outward expansion of the core mask before feathering, in 540p reference pixels.
    /// Default: `3` (≈ 4 px at 720p, ≈ 6 px at 1080p).
    pub expand: usize,
    /// Soft feathered transition width outside the expanded core, in 540p reference pixels.
    /// Default: `16` (≈ 21 px at 720p, ≈ 32 px at 1080p).
    pub feather: usize,
    /// Pre-blur radius on clean border pixels before pull-push fill so high-contrast twigs or
    /// pebbles crossing the mask edge don't streak across the hole. Default: `3` (at 540p).
    pub border_blur: usize,
    /// Temporal smoothing radius across neighboring frames (`2` = 5-frame window `t-2..=t+2`,
    /// `0` = single-frame). Default: `2`.
    pub temporal_radius: usize,
    /// High-frequency detail extraction radius for [`Method::Texture`], in 540p reference pixels.
    /// Larger values transfer richer leaves/gravel; smaller values transfer finer grit.
    /// Default: `8` (Option 5: crisp real surface texture).
    pub texture_radius: usize,
    /// Strength of high-frequency surface texture transfer for [`Method::Texture`] (`0..=100`).
    /// Default: `90`.
    pub texture_strength: u8,
}

impl Default for SmoothOptions {
    fn default() -> Self {
        Self {
            expand: 3,
            feather: 16,
            border_blur: 3,
            temporal_radius: 2,
            texture_radius: 8,
            texture_strength: 90,
        }
    }
}

impl SmoothOptions {
    /// Scale a 540p reference pixel radius to `frame_height`, preserving zero as zero.
    pub fn scale_px(ref_px: usize, frame_height: usize) -> usize {
        if ref_px == 0 {
            return 0;
        }
        ((ref_px as f64 * frame_height as f64 / 540.0).round() as usize).max(1)
    }

    /// Stable text summary for job fingerprinting.
    pub fn fingerprint(&self) -> String {
        format!(
            "e{}-f{}-b{}-t{}-tr{}-ts{}",
            self.expand, self.feather, self.border_blur, self.temporal_radius, self.texture_radius, self.texture_strength
        )
    }
}

/// Override the removal [`Method`] during a time window `[start, end)` in seconds, optionally
/// scoped to a single detection selector (`logo`, `logo1`, `subs`, `a3f9`, …).
#[derive(Clone, Debug, PartialEq)]
pub struct TimeRangeOverride {
    /// Inclusive start timestamp, in seconds.
    pub start: f64,
    /// Exclusive end timestamp, in seconds (`f64::INFINITY` means through the end of the video).
    pub end: f64,
    /// Optional detection selector (`id`, `hash`, or `kind`). `None` applies to all selected detections.
    pub selector: Option<String>,
    /// Removal method to use inside this time window.
    pub method: Method,
}

impl TimeRangeOverride {
    /// Create a range override applying to every selected detection in `[start, end)`.
    pub fn new(start: f64, end: f64, method: Method) -> Self {
        Self { start, end, selector: None, method }
    }

    /// Create a range override applying only to detections matching `selector` in `[start, end)`.
    pub fn for_selector(selector: impl Into<String>, start: f64, end: f64, method: Method) -> Self {
        Self { start, end, selector: Some(selector.into()), method }
    }

    /// Whether `t` falls inside `[start, end)` and `d` matches `selector` (if present).
    pub fn matches(&self, d: &Detection, t: f64) -> bool {
        t >= self.start && t < self.end && self.selector.as_deref().is_none_or(|s| d.matches(s))
    }

    /// Stable text summary for job fingerprinting.
    pub fn fingerprint(&self) -> String {
        let sel = self.selector.as_deref().unwrap_or("*");
        let end = if self.end.is_infinite() { "end".to_string() } else { format!("{:.3}", self.end) };
        format!("{sel}@{:.3}-{end}={}", self.start, self.method)
    }
}

/// Parse a timestamp (`90`, `1:30`, `0:01:30.5`, or `end`).
pub fn parse_time(raw: &str) -> std::result::Result<f64, String> {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("end") || s.eq_ignore_ascii_case("inf") {
        return Ok(f64::INFINITY);
    }
    let parts: Vec<&str> = s.split(':').collect();
    let parse_f = |p: &str| p.parse::<f64>().map_err(|_| format!("invalid timestamp '{raw}'"));
    let secs = match parts.as_slice() {
        [s] => parse_f(s)?,
        [m, s] => parse_f(m)? * 60.0 + parse_f(s)?,
        [h, m, s] => parse_f(h)? * 3600.0 + parse_f(m)? * 60.0 + parse_f(s)?,
        _ => return Err(format!("invalid timestamp '{raw}' (use seconds or mm:ss / hh:mm:ss)")),
    };
    if !secs.is_finite() || secs < 0.0 {
        return Err(format!("timestamp '{raw}' must be >= 0"));
    }
    Ok(secs)
}

/// Parse a per-detection override: `<selector>:<method>` or `<selector>=<method>`
/// (e.g. `logo:math`, `subs:smooth`, `logo1=inpaint`).
pub fn parse_override(raw: &str) -> std::result::Result<(String, Method), String> {
    let (sel, meth) = raw
        .split_once(':')
        .or_else(|| raw.split_once('='))
        .ok_or_else(|| format!("invalid override '{raw}' (expected <selector>:<method>, e.g. subs:smooth)"))?;
    let sel = sel.trim();
    if sel.is_empty() {
        return Err(format!("missing selector in override '{raw}'"));
    }
    Ok((sel.to_string(), meth.parse()?))
}

/// Parse a time-range override: `[<selector>@]<start>-<end>=<method>`
/// (e.g. `0:00-1:00=inpaint`, `1:00-end=smooth`, `subs@0:00-1:00=inpaint`).
pub fn parse_range_override(raw: &str) -> std::result::Result<TimeRangeOverride, String> {
    let (lhs, meth_str) = raw
        .rsplit_once('=')
        .ok_or_else(|| format!("invalid range '{raw}' (expected [selector@]<start>-<end>=<method>)"))?;
    let method: Method = meth_str.parse()?;
    let (selector, span) = match lhs.split_once('@') {
        Some((sel, rest)) => {
            let sel = sel.trim();
            if sel.is_empty() {
                return Err(format!("empty selector before '@' in '{raw}'"));
            }
            (Some(sel.to_string()), rest.trim())
        }
        None => (None, lhs.trim()),
    };
    let (start_s, end_s) = span
        .split_once('-')
        .ok_or_else(|| format!("invalid range span '{span}' in '{raw}' (expected <start>-<end>)"))?;
    let start = parse_time(start_s)?;
    let end = parse_time(end_s)?;
    if end <= start {
        return Err(format!("range end must be after start in '{raw}'"));
    }
    Ok(TimeRangeOverride { start, end, selector, method })
}

/// Validated removal plan assigning a [`Method`] to every selected detection at any timestamp.
///
/// Precedence (highest to lowest):
/// 1. Matching [`TimeRangeOverride`] (specific id/hash > kind > unscoped; later rule wins ties).
/// 2. Matching per-detection override (specific id/hash > kind; later rule wins ties).
/// 3. Default [`Method`].
#[derive(Clone, Debug)]
pub struct RemovePlan {
    default_method: Method,
    overrides: Vec<(String, Method)>,
    ranges: Vec<TimeRangeOverride>,
    /// Per-detection base method (before time-range overrides), indexed parallel to `detections`.
    base_methods: Vec<Method>,
}

impl RemovePlan {
    /// Validate `overrides` and `ranges` against `selected` detections and build a plan.
    ///
    /// Unknown selectors fail loudly so typos in CLI flags or SDK calls aren't silently ignored.
    pub fn build(
        selected: &[&Detection],
        default_method: Method,
        overrides: &[(String, Method)],
        ranges: &[TimeRangeOverride],
    ) -> Result<Self> {
        for (sel, _) in overrides {
            if !selected.iter().any(|d| d.matches(sel)) {
                return Err(format!("method override '{sel}' doesn't match any selected detection").into());
            }
        }
        for r in ranges {
            if r.end <= r.start || r.start < 0.0 || r.start.is_nan() || r.end.is_nan() {
                return Err(format!("invalid time range {}..{}", r.start, r.end).into());
            }
            if let Some(sel) = &r.selector
                && !selected.iter().any(|d| d.matches(sel))
            {
                return Err(format!("range override selector '{sel}' doesn't match any selected detection").into());
            }
        }
        let base_methods = selected.iter().map(|d| resolve_base(d, default_method, overrides)).collect();
        Ok(Self { default_method, overrides: overrides.to_vec(), ranges: ranges.to_vec(), base_methods })
    }

    /// Default method when no override matches.
    pub fn default_method(&self) -> Method {
        self.default_method
    }

    /// Base method for detection index `idx` (outside of any time-range override).
    pub fn base_method(&self, idx: usize) -> Method {
        self.base_methods.get(idx).copied().unwrap_or(self.default_method)
    }

    /// Resolved [`Method`] for detection `d` (at index `idx` in `selected`) at timestamp `t`.
    pub fn method_at(&self, idx: usize, d: &Detection, t: f64) -> Method {
        let mut best: Option<(u8, Method)> = None;
        for r in &self.ranges {
            if r.matches(d, t) {
                let spec = match &r.selector {
                    None => 0,
                    Some(s) => specificity(d, s),
                };
                if best.is_none_or(|(b, _)| spec >= b) {
                    best = Some((spec, r.method));
                }
            }
        }
        best.map(|(_, m)| m).unwrap_or_else(|| self.base_method(idx))
    }

    /// Whether any selected detection or time range explicitly asks for `target` (or `Auto`).
    pub fn may_use(&self, target: Method) -> bool {
        self.base_methods.iter().any(|&m| m == target || m == Method::Auto)
            || self.ranges.iter().any(|r| r.method == target || r.method == Method::Auto)
    }

    /// Whether any selected detection or time range *explicitly* requests [`Method::Inpaint`].
    pub fn requires_inpaint(&self) -> bool {
        self.base_methods.contains(&Method::Inpaint) || self.ranges.iter().any(|r| r.method == Method::Inpaint)
    }

    /// Stable text summary for job fingerprinting.
    pub fn fingerprint(&self) -> String {
        let ovs: Vec<String> = self.overrides.iter().map(|(s, m)| format!("{s}:{m}")).collect();
        let rngs: Vec<String> = self.ranges.iter().map(TimeRangeOverride::fingerprint).collect();
        format!("m={}|ov={}|rg={}", self.default_method, ovs.join(","), rngs.join(","))
    }
}

fn specificity(d: &Detection, selector: &str) -> u8 {
    if selector == d.id || selector == d.hash { 2 } else { 1 }
}

fn resolve_base(d: &Detection, default_method: Method, overrides: &[(String, Method)]) -> Method {
    let mut best: Option<(u8, Method)> = None;
    for (sel, meth) in overrides {
        if d.matches(sel) {
            let spec = specificity(d, sel);
            if best.is_none_or(|(b, _)| spec >= b) {
                best = Some((spec, *meth));
            }
        }
    }
    best.map(|(_, m)| m).unwrap_or(default_method)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;

    fn det(kind: Kind, id: &str, hash: &str) -> Detection {
        Detection {
            kind,
            id: id.into(),
            hash: hash.into(),
            text: String::new(),
            bbox: (0, 0, 20, 20),
            frame: (640, 360),
            pixels: vec![],
            spans: vec![],
        }
    }

    #[test]
    fn parses_methods_times_and_overrides() {
        assert_eq!("smooth".parse::<Method>().unwrap(), Method::Smooth);
        assert_eq!("soft-fill".parse::<Method>().unwrap(), Method::Smooth);
        assert_eq!("inpaint".parse::<Method>().unwrap(), Method::Inpaint);
        assert_eq!("math".parse::<Method>().unwrap(), Method::Math);
        assert_eq!("auto".parse::<Method>().unwrap(), Method::Auto);
        assert!("bogus".parse::<Method>().is_err());

        assert_eq!(parse_time("90").unwrap(), 90.0);
        assert_eq!(parse_time("1:30").unwrap(), 90.0);
        assert_eq!(parse_time("1:02:03.5").unwrap(), 3723.5);
        assert!(parse_time("end").unwrap().is_infinite());

        assert_eq!(parse_override("subs:smooth").unwrap(), ("subs".into(), Method::Smooth));
        assert_eq!(parse_override("logo1=inpaint").unwrap(), ("logo1".into(), Method::Inpaint));

        let r = parse_range_override("subs@0:00-1:00=inpaint").unwrap();
        assert_eq!(r.selector.as_deref(), Some("subs"));
        assert_eq!(r.start, 0.0);
        assert_eq!(r.end, 60.0);
        assert_eq!(r.method, Method::Inpaint);

        let r2 = parse_range_override("1:00-end=smooth").unwrap();
        assert!(r2.selector.is_none());
        assert!(r2.end.is_infinite());
        assert_eq!(r2.method, Method::Smooth);
    }

    #[test]
    fn plan_precedence_and_validation() {
        let d_logo1 = det(Kind::Logo, "logo1", "aaaa");
        let d_logo2 = det(Kind::Logo, "logo2", "bbbb");
        let d_subs1 = det(Kind::Subs, "subs1", "cccc");
        let sel = [&d_logo1, &d_logo2, &d_subs1];

        let plan = RemovePlan::build(
            &sel,
            Method::Smooth,
            &[("logo".into(), Method::Math), ("logo2".into(), Method::Inpaint)],
            &[
                TimeRangeOverride::new(0.0, 60.0, Method::Inpaint),
                TimeRangeOverride::for_selector("logo1", 0.0, 60.0, Method::Math),
            ],
        )
        .unwrap();

        // Inside 0..60: logo1's scoped range wins over unscoped range; subs1 gets unscoped Inpaint.
        assert_eq!(plan.method_at(0, &d_logo1, 10.0), Method::Math);
        assert_eq!(plan.method_at(1, &d_logo2, 10.0), Method::Inpaint);
        assert_eq!(plan.method_at(2, &d_subs1, 10.0), Method::Inpaint);

        // Outside 0..60: falls back to per-detection overrides (specific id beats kind) then default.
        assert_eq!(plan.method_at(0, &d_logo1, 90.0), Method::Math);
        assert_eq!(plan.method_at(1, &d_logo2, 90.0), Method::Inpaint);
        assert_eq!(plan.method_at(2, &d_subs1, 90.0), Method::Smooth);

        // Unknown selector fails loudly.
        assert!(RemovePlan::build(&sel, Method::Smooth, &[("nope".into(), Method::Math)], &[]).is_err());
    }
}
