//! Fast pure-math logo, subtitle, and text removal engine for video.
//!
//! This crate exposes both the `aks` Rust library and the `aks` CLI binary. On macOS it uses
//! Apple's hardware video pipeline (`aks-apple`); other platforms will plug in their own
//! backends behind the same API.
//!
//! # Example
//!
//! ```no_run
//! let found = aks::detect("clip.mp4")?;
//! let stats = aks::remove("clip.mp4", "clean.mp4", aks::RemoveOptions::default())?;
//! println!("cleaned {} frames ({} overlays removed)", stats.frames, stats.removed.len());
//! # Ok::<(), aks::Error>(())
//! ```

#![forbid(unsafe_code)]

use std::path::Path;

pub use aks_core as core;
pub use aks_core::{Detection, Error, Frame, Gray, Kind, Remover, Result, Span, Subtitles, TextBox, Time};

/// Options for [`remove`].
#[derive(Debug, Clone, Default)]
pub struct RemoveOptions {
    /// Remove only detections matching these selectors (ids, hashes, or kinds).
    /// Empty means remove everything found.
    pub only: Vec<String>,
    /// Remove everything except detections matching these selectors.
    pub keep: Vec<String>,
    /// Overwrite the output file if it already exists.
    pub overwrite: bool,
}

/// Summary of a completed [`remove`] run.
#[derive(Debug, Clone)]
pub struct RemoveStats {
    /// Detections that were removed from the video.
    pub removed: Vec<Detection>,
    /// Detections that were found in the video but left untouched.
    pub kept: Vec<Detection>,
    /// Number of video frames written (`0` if nothing matched to remove).
    pub frames: usize,
    /// Duration of the input video, in seconds.
    pub duration_secs: f64,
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

/// Detect and remove overlays from `video`, writing a cleaned H.265 copy to `output`.
///
/// Export runs in resumable one-minute chunks inside a hidden work directory next to
/// `output`, which is cleaned up automatically once the output is verified.
pub fn remove(video: impl AsRef<Path>, output: impl AsRef<Path>, options: RemoveOptions) -> Result<RemoveStats> {
    let input = video.as_ref().canonicalize().map_err(|_| format!("no such file: {}", video.as_ref().display()))?;
    let output = output.as_ref();
    if output.canonicalize().is_ok_and(|o| o == input) {
        return Err("refusing to overwrite the input video".into());
    }
    if output.exists() && !options.overwrite {
        return Err(format!("{} already exists (set overwrite = true to replace)", output.display()).into());
    }

    let analysis = internal::analyse(&input)?;
    let selected = select(&analysis.detections, &options.only, &options.keep)?;
    let removed: Vec<Detection> = selected.iter().map(|d| (*d).clone()).collect();
    let kept: Vec<Detection> = analysis
        .detections
        .iter()
        .filter(|d| !selected.iter().any(|s| s.id == d.id))
        .cloned()
        .collect();
    if selected.is_empty() {
        return Ok(RemoveStats { removed, kept, frames: 0, duration_secs: 0.0 });
    }

    let remover = Remover::fit(&analysis.frames, &selected);
    let mut subtitles = Subtitles::fit(&analysis.frames, &selected);
    let duration_secs = internal::duration(&input)?;
    let dir = internal::prepare_work_dir(&input, output, &selected)?;

    let mut observer = SilentObserver;
    let frames = internal::export(&input, output, duration_secs, &dir, &mut subtitles, &remover, &mut observer)?;
    Ok(RemoveStats { removed, kept, frames, duration_secs })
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

    use aks_core::{Detection, Frame, Gray, Remover, Result, Subtitles};

    use crate::backend;

    /// Package version, used to fingerprint resumable chunk directories.
    pub const VERSION: &str = env!("CARGO_PKG_VERSION");

    /// Keyframes sampled across the video to detect and learn from.
    const SAMPLES: usize = 200;
    /// Scan every this-many frames for text that comes and goes (5 a second at 30 fps).
    const SCAN_EVERY: usize = 6;
    /// Length of each exported chunk, in seconds.
    const CHUNK: f64 = 60.0;
    /// When resuming mid-video, seconds decoded before a chunk so subtitle removal's choices
    /// settle (it keeps them from frame to frame, so the fill holds steady).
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
    pub fn prepare_work_dir(input: &Path, output: &Path, selected: &[&Detection]) -> Result<PathBuf> {
        let dir = work_dir(output);
        let job = job_fingerprint(input, selected)?;
        if fs::read_to_string(dir.join("job")).ok().as_deref() != Some(job.as_str()) {
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir)?;
            fs::write(dir.join("job"), &job)?;
        }
        Ok(dir)
    }

    /// What makes a work folder reusable: same input file (path, size, date), same selection,
    /// same aks version and chunk length.
    fn job_fingerprint(input: &Path, selected: &[&Detection]) -> Result<String> {
        let meta = fs::metadata(input)?;
        let modified = meta.modified()?.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let ids: Vec<&str> = selected.iter().map(|d| d.hash.as_str()).collect();
        Ok(format!("{}\n{}\n{modified}\n{}\n{CHUNK}\n{VERSION}\n", input.display(), meta.len(), ids.join(",")))
    }

    /// Clean the video chunk by chunk (skipping chunks already done), then join them.
    /// Returns the number of frames written.
    pub fn export(
        input: &Path,
        output: &Path,
        seconds: f64,
        dir: &Path,
        subtitles: &mut Option<Subtitles>,
        remover: &Remover,
        observer: &mut dyn ExportObserver,
    ) -> Result<usize> {
        let hardware = backend::hardware_encoder_responds();
        if !hardware {
            observer.on_software_encoder();
        }
        let count = (seconds / CHUNK).ceil().max(1.0) as usize;
        let already = (0..count).filter(|k| dir.join(format!("{k:05}.done")).exists()).count();
        observer.on_start(seconds, already, count);

        // `continuous`: subtitle removal has seen every frame up to this chunk, so no warm-up.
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
                    // Subtitles are filled from the scene just before and after them: fetch those
                    // frames for this chunk first (one quick pass over just this part).
                    if let Some(s) = subtitles.as_mut() {
                        s.load_views(&backend::frames_at(input, &s.views_needed(start - warmup, end))?);
                    }
                    let _ = fs::remove_file(&file); // a leftover from an attempt that failed checks
                    let n = backend::export_chunk(
                        input,
                        &file,
                        start,
                        end,
                        warmup,
                        hardware,
                        |f| {
                            if let Some(s) = subtitles.as_mut() {
                                s.apply(f);
                            }
                        },
                        |f| remover.apply(f),
                    )?;
                    // Trust but verify: Apple's encoder can drop frames without an error (seen
                    // when the Mac sleeps mid-chunk). A short chunk isn't marked done, so it's redone.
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

    const UNSUPPORTED: &str = "aks currently supports macOS only; a Linux backend is planned";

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
    pub fn find_text_boxes(_: &Gray) -> Result<Vec<(usize, usize, usize, usize)>> {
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
            bbox: (0, 0, 10, 10),
            frame: (100, 100),
            pixels: vec![],
            spans: vec![],
        }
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
    fn work_dir_sits_next_to_output() {
        assert_eq!(internal::work_dir(Path::new("/tmp/clean.mp4")), Path::new("/tmp/.clean.mp4.aks-work"));
        assert_eq!(internal::work_dir(Path::new("clean.mp4")), Path::new(".clean.mp4.aks-work"));
    }
}
