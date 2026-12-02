//! Fast logo, subtitle, and text removal engine for video.
//!
//! This crate exposes both the `aks` Rust SDK and the `aks` CLI binary, with uniform options
//! across both:
//! - [`Method::Auto`] — scene-adaptive: pure-math un-blending for see-through logos, neural
//!   inpainting (`a1-lumen`) on dark/indoor/smooth scenes, and [`Method::Texture`] (Option 5) on
//!   bright high-detail outdoor scenes or giant captions, locked per subtitle span to prevent flicker.
//! - [`Method::Texture`] — instant pure-math texture-preserving fill (temporally smoothed base
//!   color + real high-frequency surface texture mirrored from clean pixels above/below).
//! - [`Method::Smooth`] — instant pure-math soft feathered smooth fill (for masks or sections
//!   where you specifically want a clean soft blur).
//! - [`Method::Math`] — pure-math un-blending and static-camera view borrowing.
//! - [`Method::Inpaint`] — neural temporal patch-inpainter (`.aksin` weights such as `a1-lumen`).
//!
//! # SDK Example
//!
//! ```no_run
//! use aks::{Method, RemoveOptions};
//!
//! let found = aks::detect("clip.mp4")?;
//! let opts = RemoveOptions::default()
//!     .method(Method::Texture)
//!     .override_method("logo", Method::Math)
//!     .override_range(0.0, 60.0, Method::Inpaint)
//!     .model("a1-lumen")
//!     .overwrite(true);
//! let stats = aks::remove_with_detections("clip.mp4", "clean.mp4", &found, opts)?;
//! println!("cleaned {} frames ({} overlays removed)", stats.frames, stats.removed.len());
//! # Ok::<(), aks::Error>(())
//! ```

#![forbid(unsafe_code)]

pub mod pipeline;

use std::path::{Path, PathBuf};

pub use aks_core as core;
pub use aks_core::{
    Detection, Error, Frame, Gray, Kind, Method, RemovePlan, Remover, Result, SmoothOptions, SmoothQueue,
    SmoothRemover, Span, Subtitles, TextBox, Time, TimeRangeOverride, parse_override, parse_range_override,
    parse_time, smooth_fill_region, smooth_fill_temporal, texture_fill_region, texture_fill_temporal,
};
pub use aks_inpaint as inpaint;
pub use aks_inpaint::Inpainter;
pub use pipeline::{
    DEFAULT_MODEL_NAME, FramePipeline, PipelineStats, SceneMetrics, load_model_for_plan,
    measure_scene_metrics, prefer_texture_in_auto, resolve_model,
};

/// Options for [`remove`] and [`remove_with_detections`].
///
/// Used identically by both the Rust SDK and the `aks remove` CLI so every capability stays in sync.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoveOptions {
    /// Remove only detections matching these selectors (ids, hashes, or kinds).
    /// Empty means remove everything found.
    pub only: Vec<String>,
    /// Remove everything except detections matching these selectors.
    pub keep: Vec<String>,
    /// Default removal method for selected detections ([`Method::Auto`] by default).
    pub method: Method,
    /// Per-detection or per-kind method overrides: `(selector, method)`.
    ///
    /// Example: `[("logo".into(), Method::Math), ("subs".into(), Method::Smooth)]`.
    /// Specific selectors (`id`/`hash`) override broader kind selectors, and later entries win ties.
    pub method_overrides: Vec<(String, Method)>,
    /// Time-range method overrides: e.g. use [`Method::Inpaint`] on the 60 s intro and
    /// [`Method::Smooth`] on the rest of a long video.
    pub range_overrides: Vec<TimeRangeOverride>,
    /// Model name (e.g. `"a1-lumen"`) or path to a `.aksin` weight file for [`Method::Inpaint`]
    /// (and [`Method::Auto`] when present).
    pub model: Option<PathBuf>,
    /// Tuning knobs for [`Method::Smooth`] (expand, feather, border blur, temporal window).
    pub smooth: SmoothOptions,
    /// Worker threads for neural inpainting / parallel passes (`0` = automatic).
    pub threads: usize,
    /// Overwrite the output file if it already exists.
    pub overwrite: bool,
}

impl Default for RemoveOptions {
    fn default() -> Self {
        Self {
            only: Vec::new(),
            keep: Vec::new(),
            method: Method::Auto,
            method_overrides: Vec::new(),
            range_overrides: Vec::new(),
            model: None,
            smooth: SmoothOptions::default(),
            threads: 0,
            overwrite: false,
        }
    }
}

impl RemoveOptions {
    /// Restrict removal to detections matching `selectors` (ids, hashes, or kinds).
    pub fn only(mut self, selectors: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.only.extend(selectors.into_iter().map(Into::into));
        self
    }

    /// Keep detections matching `selectors` untouched.
    pub fn keep(mut self, selectors: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.keep.extend(selectors.into_iter().map(Into::into));
        self
    }

    /// Set the default removal [`Method`].
    pub fn method(mut self, method: Method) -> Self {
        self.method = method;
        self
    }

    /// Override the removal [`Method`] for detections matching `selector` (`logo`, `logo1`, `subs`, hash…).
    pub fn override_method(mut self, selector: impl Into<String>, method: Method) -> Self {
        self.method_overrides.push((selector.into(), method));
        self
    }

    /// Override the removal [`Method`] across `[start, end)` seconds for all selected detections.
    pub fn override_range(mut self, start: f64, end: f64, method: Method) -> Self {
        self.range_overrides.push(TimeRangeOverride::new(start, end, method));
        self
    }

    /// Override the removal [`Method`] across `[start, end)` seconds for detections matching `selector`.
    pub fn override_range_for(mut self, selector: impl Into<String>, start: f64, end: f64, method: Method) -> Self {
        self.range_overrides.push(TimeRangeOverride::for_selector(selector, start, end, method));
        self
    }

    /// Choose a neural model by name (e.g. `"a1-lumen"`) or `.aksin` file path.
    pub fn model(mut self, model: impl Into<PathBuf>) -> Self {
        self.model = Some(model.into());
        self
    }

    /// Set [`SmoothOptions`] for [`Method::Smooth`].
    pub fn smooth(mut self, smooth: SmoothOptions) -> Self {
        self.smooth = smooth;
        self
    }

    /// Set worker thread count (`0` = automatic).
    pub fn threads(mut self, threads: usize) -> Self {
        self.threads = threads;
        self
    }

    /// Overwrite `output` if it already exists.
    pub fn overwrite(mut self, overwrite: bool) -> Self {
        self.overwrite = overwrite;
        self
    }

    /// Validate and compile a [`RemovePlan`] against `selected` detections.
    pub fn build_plan(&self, selected: &[&Detection]) -> Result<RemovePlan> {
        RemovePlan::build(selected, self.method, &self.method_overrides, &self.range_overrides)
    }
}

/// Summary of a completed [`remove`] or [`remove_with_detections`] run.
#[derive(Debug, Clone)]
pub struct RemoveStats {
    /// Detections that were removed from the video.
    pub removed: Vec<Detection>,
    /// Detections that were found/provided but left untouched.
    pub kept: Vec<Detection>,
    /// Number of video frames written (`0` if nothing matched to remove).
    pub frames: usize,
    /// Duration of the input video, in seconds.
    pub duration_secs: f64,
    /// Path to the neural model file used during export, if any.
    pub model_used: Option<PathBuf>,
}

/// Find logos, subtitles, and on-screen text in `video` that can be removed.
pub fn detect(video: impl AsRef<Path>) -> Result<Vec<Detection>> {
    let input = video.as_ref().canonicalize().map_err(|_| format!("no such file: {}", video.as_ref().display()))?;
    Ok(internal::analyse(&input)?.detections)
}

/// Filter `found` detections by `only` and `keep` selectors (ids, hashes, or kinds).
///
/// Every selector must match at least one detection so typos fail loudly instead of
/// silently doing nothing.
pub fn select<'a>(found: &'a [Detection], only: &[String], keep: &[String]) -> Result<Vec<&'a Detection>> {
    for s in only.iter().chain(keep) {
        if !found.iter().any(|d| d.matches(s)) {
            return Err(format!("nothing matches '{s}' (run detect to see ids)").into());
        }
    }
    let wanted = |d: &Detection| only.is_empty() || only.iter().any(|s| d.matches(s));
    let kept = |d: &Detection| keep.iter().any(|s| d.matches(s));
    Ok(found.iter().filter(|d| wanted(d) && !kept(d)).collect())
}

/// Detect and remove overlays from `video`, writing a cleaned copy to `output`.
///
/// Export runs in resumable one-minute chunks inside a hidden work directory next to
/// `output`, which is cleaned up automatically once the output is verified.
pub fn remove(video: impl AsRef<Path>, output: impl AsRef<Path>, options: RemoveOptions) -> Result<RemoveStats> {
    let input = video.as_ref().canonicalize().map_err(|_| format!("no such file: {}", video.as_ref().display()))?;
    check_output_paths(&input, output.as_ref(), options.overwrite)?;

    let analysis = internal::analyse(&input)?;
    remove_from_samples(&input, output.as_ref(), &analysis.frames, &analysis.detections, &options)
}

/// Remove caller-supplied `detections` from `video` without re-running OCR/detection.
///
/// Ideal for apps that call [`detect`], let the user (or an AI reviewer) inspect, edit, or filter
/// the list, and then run removal with per-detection [`Method`] choices.
pub fn remove_with_detections(
    video: impl AsRef<Path>,
    output: impl AsRef<Path>,
    detections: &[Detection],
    options: RemoveOptions,
) -> Result<RemoveStats> {
    let input = video.as_ref().canonicalize().map_err(|_| format!("no such file: {}", video.as_ref().display()))?;
    check_output_paths(&input, output.as_ref(), options.overwrite)?;

    let selected = select(detections, &options.only, &options.keep)?;
    if selected.is_empty() {
        return Ok(RemoveStats {
            removed: Vec::new(),
            kept: detections.to_vec(),
            frames: 0,
            duration_secs: 0.0,
            model_used: None,
        });
    }
    let plan = options.build_plan(&selected)?;
    // Only sample keyframes when pure-math removal actually needs them (saves time for pure smooth/inpaint).
    let samples = if plan.may_use(Method::Math) { internal::sample_keyframes(&input)? } else { Vec::new() };
    remove_from_samples(&input, output.as_ref(), &samples, detections, &options)
}

fn check_output_paths(input: &Path, output: &Path, overwrite: bool) -> Result<()> {
    if output.canonicalize().is_ok_and(|o| o == input) {
        return Err("refusing to overwrite the input video".into());
    }
    if output.exists() && !overwrite {
        return Err(format!("{} already exists (set overwrite = true to replace)", output.display()).into());
    }
    Ok(())
}

fn remove_from_samples(
    input: &Path,
    output: &Path,
    sample_frames: &[Frame],
    all_detections: &[Detection],
    options: &RemoveOptions,
) -> Result<RemoveStats> {
    let selected = select(all_detections, &options.only, &options.keep)?;
    let removed: Vec<Detection> = selected.iter().map(|d| (*d).clone()).collect();
    let kept: Vec<Detection> = all_detections
        .iter()
        .filter(|d| !selected.iter().any(|s| s.id == d.id))
        .cloned()
        .collect();
    if selected.is_empty() {
        return Ok(RemoveStats { removed, kept, frames: 0, duration_secs: 0.0, model_used: None });
    }

    let plan = options.build_plan(&selected)?;
    let loaded = load_model_for_plan(&plan, options.model.as_deref())?;
    let (model_used, inpainter) = match loaded {
        Some((p, m)) => (Some(p), Some(m)),
        None => (None, None),
    };
    let frame_size = sample_frames
        .first()
        .map(|f| (f.w, f.h))
        .or_else(|| selected.first().map(|d| d.frame))
        .unwrap_or((0, 0));

    let mut pipeline = FramePipeline::new(frame_size, sample_frames, &selected, plan.clone(), options.smooth, inpainter)?;
    let duration_secs = internal::duration(input)?;
    let dir = internal::prepare_work_dir(input, output, &selected, &plan, options.smooth, model_used.as_deref())?;

    let mut observer = SilentObserver;
    let frames = internal::export(input, output, duration_secs, &dir, &mut pipeline, &mut observer)?;
    Ok(RemoveStats { removed, kept, frames, duration_secs, model_used })
}

/// Ask any running [`detect`] or [`remove`] call to stop cleanly (safe from a signal handler).
pub fn cancel() {
    backend::cancel();
}

struct SilentObserver;
impl internal::ExportObserver for SilentObserver {}

/// Internal plumbing shared between the `aks` library and the `aks` CLI binary.
#[doc(hidden)]
pub mod internal {
    use std::fs;
    use std::path::{Path, PathBuf};

    use aks_core::{Detection, Frame, Gray, RemovePlan, Result, SmoothOptions};

    use crate::backend;
    use crate::pipeline::FramePipeline;

    /// Package version, used to fingerprint resumable chunk directories.
    pub const VERSION: &str = env!("CARGO_PKG_VERSION");

    /// Keyframes sampled across the video to detect and learn from.
    const SAMPLES: usize = 200;
    /// Scan every this-many frames for text that comes and goes (5 a second at 30 fps).
    const SCAN_EVERY: usize = 6;
    /// Length of each exported chunk, in seconds.
    const CHUNK: f64 = 60.0;
    /// When resuming mid-video, seconds decoded before a chunk so stateful removal settles.
    const WARMUP: f64 = 1.0;

    /// Result of sampling and scanning a video for removable overlays.
    pub struct Analysis {
        pub frames: Vec<Frame>,
        pub detections: Vec<Detection>,
        pub text_on_cpu: bool,
    }

    /// Hooks used by the CLI for progress output and supervisor recovery tests.
    pub trait ExportObserver {
        fn on_software_encoder(&mut self) {}
        fn on_start(&mut self, _seconds: f64, _already_done: usize, _total_chunks: usize) {}
        fn before_chunk(&mut self, _dir: &Path, _chunk: usize) -> Result<()> {
            Ok(())
        }
        fn dropped_frames_hook(&mut self, _dir: &Path, _chunk: usize) -> usize {
            0
        }
        fn on_chunk_done(&mut self, _done: usize, _total_chunks: usize) {}
        fn on_finish(&mut self) {}
    }

    /// Progress heartbeat from the active platform backend (used by the CLI stall watchdog).
    pub fn heartbeat() -> usize {
        backend::heartbeat()
    }

    /// Video duration, in seconds.
    pub fn duration(input: &Path) -> Result<f64> {
        backend::duration(input)
    }

    /// Sample keyframes across `video`.
    pub fn sample_keyframes(video: &Path) -> Result<Vec<Frame>> {
        backend::sample_keyframes(video, SAMPLES)
    }

    /// Sample the video and find what can be removed. Same video, same results.
    pub fn analyse(video: &Path) -> Result<Analysis> {
        let frames = backend::sample_keyframes(video, SAMPLES)?;
        if frames.is_empty() {
            return Err("couldn't decode any keyframes from the video".into());
        }
        let mut detections = aks_core::detect(&frames, backend::find_text)?;

        let mut scans = vec![];
        backend::scan(video, SCAN_EVERY, |f| {
            let luma = Gray { w: f.w, h: f.h, px: f.y.clone() };
            scans.push((f.pts.seconds(), backend::find_text_boxes(&luma)?));
            Ok(())
        })?;
        let step = scans.windows(2).map(|p| p[1].0 - p[0].0).fold(0.0, f64::max).min(1.0);
        let frame = frames.first().map_or((0, 0), |f| (f.w, f.h));
        let text = aks_core::detect_text(&scans, step, frame, &detections);
        detections.extend(text);

        Ok(Analysis { frames, detections, text_on_cpu: backend::text_on_cpu() })
    }

    /// Hidden work folder next to the output: `.<name>.aks-work`.
    pub fn work_dir(output: &Path) -> PathBuf {
        let name = output.file_name().map_or("output".into(), |n| n.to_string_lossy().into_owned());
        output.parent().unwrap_or(Path::new(".")).join(format!(".{name}.aks-work"))
    }

    /// Prepare the hidden work folder, reusing completed chunks only if it matches this exact job.
    pub fn prepare_work_dir(
        input: &Path,
        output: &Path,
        selected: &[&Detection],
        plan: &RemovePlan,
        smooth: SmoothOptions,
        model_path: Option<&Path>,
    ) -> Result<PathBuf> {
        let dir = work_dir(output);
        let job = job_fingerprint(input, selected, plan, smooth, model_path)?;
        if fs::read_to_string(dir.join("job")).ok().as_deref() != Some(job.as_str()) {
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir)?;
            fs::write(dir.join("job"), &job)?;
        }
        Ok(dir)
    }

    /// What makes a work folder reusable: same input file, same selection, same removal plan,
    /// smooth options, model file, aks version and chunk length.
    fn job_fingerprint(
        input: &Path,
        selected: &[&Detection],
        plan: &RemovePlan,
        smooth: SmoothOptions,
        model_path: Option<&Path>,
    ) -> Result<String> {
        let meta = fs::metadata(input)?;
        let modified = meta.modified()?.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let ids: Vec<&str> = selected.iter().map(|d| d.hash.as_str()).collect();
        let model_fp = model_path.map_or_else(String::new, |p| p.display().to_string());
        Ok(format!(
            "{}\n{}\n{modified}\n{}\n{}\n{}\n{model_fp}\n{CHUNK}\n{VERSION}\n",
            input.display(),
            meta.len(),
            ids.join(","),
            plan.fingerprint(),
            smooth.fingerprint(),
        ))
    }

    /// Clean the video chunk by chunk (skipping chunks already done), then join them.
    /// Returns the number of frames written.
    pub fn export(
        input: &Path,
        output: &Path,
        seconds: f64,
        dir: &Path,
        pipeline: &mut FramePipeline,
        observer: &mut dyn ExportObserver,
    ) -> Result<usize> {
        let hardware = backend::hardware_encoder_responds();
        if !hardware {
            observer.on_software_encoder();
        }
        let count = (seconds / CHUNK).ceil().max(1.0) as usize;
        let already = (0..count).filter(|k| dir.join(format!("{k:05}.done")).exists()).count();
        observer.on_start(seconds, already, count);

        let (mut chunks, mut total, mut continuous) = (vec![], 0usize, true);
        for k in 0..count {
            let (file, done) = (dir.join(format!("{k:05}.mp4")), dir.join(format!("{k:05}.done")));
            let written = match fs::read_to_string(&done).ok().and_then(|s| s.parse::<usize>().ok()) {
                Some(n) => {
                    continuous = false;
                    n
                }
                None => {
                    let start = k as f64 * CHUNK;
                    let end = if k + 1 == count { seconds + 1.0 } else { start + CHUNK };
                    observer.before_chunk(dir, k)?;
                    let warmup = if continuous { 0.0 } else { WARMUP };
                    if !continuous {
                        pipeline.reset();
                    }
                    let needed = pipeline.views_needed(start - warmup, end);
                    if !needed.is_empty() {
                        pipeline.load_views(&backend::frames_at(input, &needed)?);
                    }
                    let _ = fs::remove_file(&file);
                    let n = backend::export_chunk(
                        input,
                        &file,
                        start,
                        end,
                        warmup,
                        hardware,
                        |f| pipeline.apply_in_place(f),
                        |_| {},
                    )?;
                    let n = n + observer.dropped_frames_hook(dir, k);
                    let actual = if n > 0 { backend::count_frames(&file)? } else { 0 };
                    if actual != n {
                        return Err(format!("minute {} came out with {actual} of {n} frames", k + 1).into());
                    }
                    fs::write(&done, n.to_string())?;
                    continuous = true;
                    n
                }
            };
            if written > 0 {
                chunks.push(file);
                total += written;
            }
            observer.on_chunk_done(k + 1, count);
        }
        observer.on_finish();

        if output.exists() {
            fs::remove_file(output)?;
        }
        backend::join(&chunks, input, output)?;
        let joined = backend::count_frames(output)?;
        if joined != total {
            fs::remove_file(output)?;
            return Err(format!("the joined video has {joined} of {total} frames").into());
        }
        fs::remove_dir_all(dir)?;
        Ok(total)
    }
}

#[cfg(target_os = "macos")]
mod backend {
    pub use aks_apple::{
        cancel, count_frames, duration, export_chunk, find_text, find_text_boxes, frames_at,
        hardware_encoder_responds, heartbeat, join, sample_keyframes, scan, text_on_cpu,
    };
}

#[cfg(not(target_os = "macos"))]
mod backend {
    use std::path::{Path, PathBuf};

    use aks_core::{Frame, Gray, Result, TextBox};

    const UNSUPPORTED: &str = "aks file I/O currently uses aks-apple on macOS; use FramePipeline for cross-platform frame processing (a Linux backend is planned)";

    pub fn cancel() {}
    pub fn heartbeat() -> usize {
        0
    }
    pub fn text_on_cpu() -> bool {
        false
    }
    pub fn hardware_encoder_responds() -> bool {
        false
    }
    pub fn duration(_: &Path) -> Result<f64> {
        Err(UNSUPPORTED.into())
    }
    pub fn sample_keyframes(_: &Path, _: usize) -> Result<Vec<Frame>> {
        Err(UNSUPPORTED.into())
    }
    pub fn find_text(_: &Gray) -> Result<Vec<TextBox>> {
        Err(UNSUPPORTED.into())
    }
    pub fn find_text_boxes(_: &Gray) -> Result<Vec<TextBox>> {
        Err(UNSUPPORTED.into())
    }
    pub fn scan(_: &Path, _: usize, _: impl FnMut(&Frame) -> Result<()>) -> Result<()> {
        Err(UNSUPPORTED.into())
    }
    pub fn frames_at(_: &Path, _: &[f64]) -> Result<Vec<Frame>> {
        Err(UNSUPPORTED.into())
    }
    #[allow(clippy::too_many_arguments)]
    pub fn export_chunk(
        _: &Path,
        _: &Path,
        _: f64,
        _: f64,
        _: f64,
        _: bool,
        _: impl FnMut(&mut Frame),
        _: impl Fn(&mut Frame) + Sync,
    ) -> Result<usize> {
        Err(UNSUPPORTED.into())
    }
    pub fn count_frames(_: &Path) -> Result<usize> {
        Err(UNSUPPORTED.into())
    }
    pub fn join(_: &[PathBuf], _: &Path, _: &Path) -> Result<()> {
        Err(UNSUPPORTED.into())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn sample(kind: Kind, id: &str, hash: &str) -> Detection {
        Detection {
            kind,
            id: id.into(),
            hash: hash.into(),
            text: String::new(),
            bbox: (40, 120, 200, 150),
            frame: (320, 180),
            pixels: vec![],
            spans: if kind == Kind::Subs {
                vec![Span { start: 0.0, end: 5.0, bbox: (40, 120, 200, 150) }]
            } else {
                vec![]
            },
        }
    }

    fn make_frame(w: usize, h: usize, bg: u8, t_s: f64) -> Frame {
        let mut f = Frame {
            pts: Time { value: (t_s * 30.0).round() as i64, scale: 30 },
            w,
            h,
            y: vec![bg; w * h],
            uv: vec![128; w * h / 2],
        };
        for y in 120..150 {
            for x in 40..200 {
                f.y[y * w + x] = 250;
            }
        }
        f
    }

    #[test]
    fn select_filters_by_id_hash_and_kind() {
        let found = vec![
            sample(Kind::Logo, "logo1", "a3f9"),
            sample(Kind::Logo, "logo2", "b1c2"),
            sample(Kind::Subs, "subs1", "d4e5"),
        ];

        assert_eq!(select(&found, &[], &[]).unwrap().len(), 3);

        let only_logo = select(&found, &["logo".into()], &[]).unwrap();
        assert_eq!(only_logo.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), vec!["logo1", "logo2"]);

        let keep_hash = select(&found, &["logo".into()], &["a3f9".into()]).unwrap();
        assert_eq!(keep_hash.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), vec!["logo2"]);

        let err = select(&found, &["typo".into()], &[]).unwrap_err();
        assert!(err.to_string().contains("nothing matches 'typo'"));
    }

    #[test]
    fn remove_options_builder_and_plan_work_together() {
        let found = vec![
            sample(Kind::Logo, "logo1", "a3f9"),
            sample(Kind::Subs, "subs1", "d4e5"),
        ];
        let opts = RemoveOptions::default()
            .method(Method::Smooth)
            .override_method("logo", Method::Math)
            .override_range(0.0, 60.0, Method::Inpaint)
            .model("a1-lumen")
            .overwrite(true);

        let sel = select(&found, &opts.only, &opts.keep).unwrap();
        let plan = opts.build_plan(&sel).unwrap();
        assert!(plan.requires_inpaint());
        assert_eq!(plan.method_at(1, sel[1], 15.0), Method::Inpaint);
        assert_eq!(plan.method_at(1, sel[1], 90.0), Method::Smooth);
        assert_eq!(plan.method_at(0, sel[0], 90.0), Method::Math);
    }

    #[test]
    fn frame_pipeline_streams_smooth_fill_with_centered_temporal_window() {
        let subs = sample(Kind::Subs, "subs1", "d4e5");
        let opts = RemoveOptions::default().method(Method::Smooth);
        let sel = [&subs];
        let plan = opts.build_plan(&sel).unwrap();
        let mut pipe = FramePipeline::new((320, 180), &[], &sel, plan, opts.smooth, None).unwrap();
        assert_eq!(pipe.lookahead(), 2);

        let mut outs = Vec::new();
        for i in 0..6 {
            if let Some(f) = pipe.push(make_frame(320, 180, 70, i as f64 / 30.0)) {
                outs.push(f);
            }
        }
        outs.extend(pipe.flush());
        assert_eq!(outs.len(), 6);
        for f in &outs {
            // Text pixels inside (40..200, 120..150) must be erased back to ~70.
            assert!((f.y[135 * 320 + 120] as i32 - 70).abs() <= 2);
            // Outside untouched.
            assert_eq!(f.y[10 * 320 + 10], 70);
        }
    }

    #[test]
    fn auto_adapts_by_exposure_detail_and_respects_range_override() {
        let subs = Detection {
            kind: Kind::Subs,
            id: "subs1".into(),
            hash: "d4e5".into(),
            text: String::new(),
            bbox: (40, 120, 200, 144),
            frame: (320, 180),
            pixels: vec![],
            spans: vec![
                // Span 0 (0..1s): dark smooth indoor -> Auto should choose Inpaint (a1-lumen)
                Span { start: 0.0, end: 1.0, bbox: (40, 120, 200, 144) },
                // Span 1 (2..3s): bright high-detail outdoor -> Auto should choose Texture (Option 5)
                Span { start: 2.0, end: 3.0, bbox: (40, 120, 200, 144) },
                // Span 2 (4..5s): explicitly overridden to Smooth via range_overrides!
                Span { start: 4.0, end: 5.0, bbox: (40, 120, 200, 144) },
            ],
        };
        let opts = RemoveOptions::default()
            .method(Method::Auto)
            .override_range(4.0, 5.0, Method::Smooth);
        let sel = [&subs];
        let plan = opts.build_plan(&sel).unwrap();
        let (_, model) = load_model_for_plan(&plan, None).unwrap().expect("built-in a1-lumen available");
        let mut pipe = FramePipeline::new((320, 180), &[], &sel, plan, opts.smooth, Some(model)).unwrap();

        // Dark smooth indoor frame at t=0.5s
        let mut dark = make_frame(320, 180, 55, 0.5);
        pipe.apply_in_place(&mut dark);
        assert_eq!(pipe.stats().inpaint, 1, "dark indoor should pick a1-lumen");

        // Empty frame between spans at t=1.5s should not count toward stats.
        let mut empty = make_frame(320, 180, 55, 1.5);
        pipe.apply_in_place(&mut empty);
        assert_eq!(pipe.stats().inpaint, 1, "inactive frame should not increment stats");

        // Bright noisy outdoor frame at t=2.5s (high exposure + high local detail, mean ~150)
        let mut bright_outdoor = make_frame(320, 180, 150, 2.5);
        for y in 0..180 {
            for x in 0..320 {
                if !(120..144).contains(&y) || !(40..200).contains(&x) {
                    bright_outdoor.y[y * 320 + x] = if ((x / 2) + (y / 3)) % 2 == 0 { 190 } else { 110 };
                }
            }
        }
        pipe.apply_in_place(&mut bright_outdoor);
        assert_eq!(pipe.stats().texture, 1, "bright high-detail outdoor should pick Texture");

        // Next frame inside the SAME span (t=2.6s) with temporarily smoother ring and same ~150 exposure
        // stays locked to Texture (no mid-caption flicker).
        let mut still_same_span = make_frame(320, 180, 150, 2.6);
        pipe.apply_in_place(&mut still_same_span);
        assert_eq!(pipe.stats().texture, 2, "same span without scene cut should stay locked");

        // Sharp scene cut inside the same span (t=2.7s, big luma drop to dark indoor) re-evaluates to Inpaint.
        let mut cut_to_dark = make_frame(320, 180, 45, 2.7);
        pipe.apply_in_place(&mut cut_to_dark);
        assert_eq!(pipe.stats().inpaint, 2, "sharp scene cut should re-evaluate to a1-lumen");

        // Explicit smooth range override at t=4.5s
        let mut forced_smooth = make_frame(320, 180, 55, 4.5);
        pipe.apply_in_place(&mut forced_smooth);
        assert_eq!(pipe.stats().smooth, 1, "explicit range override should pick Smooth");
    }

    #[test]
    fn work_dir_sits_next_to_output() {
        assert_eq!(internal::work_dir(Path::new("/tmp/clean.mp4")), Path::new("/tmp/.clean.mp4.aks-work"));
        assert_eq!(internal::work_dir(Path::new("clean.mp4")), Path::new(".clean.mp4.aks-work"));
    }
}
