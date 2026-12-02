//! `aks remove`: a supervisor and a worker.
//!
//! The supervisor starts the real work in a child process (the worker) and waits. If the
//! worker gets stuck (its heartbeat stops for `STALL`, e.g. inside an Apple call that never
//! returns) it exits, and the supervisor starts a fresh one, up to `ATTEMPTS` times.
//!
//! The worker exports the video in one-minute chunks into a hidden work folder next to the
//! output, recording each finished chunk, then joins them (copying, not re-encoding) and adds
//! the original audio. A fresh worker, or simply running the same command again after a
//! Ctrl-C or a crash, skips the chunks already done: a failure costs a minute, not the job.

use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use aks::internal::{self, ExportObserver};
use aks::{FramePipeline, load_model_for_plan};
use aks_core::{Detection, Result};

use super::{CANCELLED_EXIT, analyse, clock};
use crate::cli::Remove;
use crate::style;

/// How long the worker's heartbeat may stop before it counts as stuck.
const STALL: Duration = Duration::from_secs(60);
/// How many workers in a row may fail without finishing any more of the video.
const ATTEMPTS: usize = 3;
/// Worker exit code meaning "try again": stuck, or a failure once cleaning had started.
const RETRY_EXIT: i32 = 3;

/// Remove detections from the video and save a clean copy.
pub fn remove(args: Remove) -> Result<()> {
    let output = args.output.clone().unwrap_or_else(|| args.video.with_extension("clean.mp4"));
    let input = args.video.canonicalize().map_err(|_| format!("no such file: {}", args.video.display()))?;
    if output.canonicalize().is_ok_and(|o| o == input) {
        return Err("refusing to overwrite the input video".into());
    }
    if args.worker {
        return match work(&args, &input, &output) {
            Err(e) if e.to_string().contains("stopped responding") => {
                eprintln!("\n{e}");
                std::process::exit(RETRY_EXIT);
            }
            result => result,
        };
    }
    if output.exists() && !args.options.overwrite {
        return Err(format!("{} already exists (use -y to overwrite)", output.display()).into());
    }
    supervise(&output)
}

fn supervise(output: &Path) -> Result<()> {
    let finished = || {
        fs::read_dir(internal::work_dir(output))
            .map_or(0, |d| d.filter(|e| e.as_ref().is_ok_and(|e| e.path().extension().is_some_and(|x| x == "done"))).count())
    };
    let _awake = Command::new("/usr/bin/caffeinate")
        .args(["-i", "-m", "-s", "-w", &std::process::id().to_string()])
        .spawn();
    let exe = env::current_exe()?;
    let argv: Vec<String> = env::args().skip(1).chain(["--worker".into()]).collect();
    let mut failures = 0;
    loop {
        let before = finished();
        let status = Command::new(&exe).args(&argv).status()?;
        match status.code() {
            Some(0) => return Ok(()),
            Some(code) if code == CANCELLED_EXIT as i32 => std::process::exit(code),
            Some(RETRY_EXIT) | None => {
                failures = if finished() > before { 1 } else { failures + 1 };
                if failures >= ATTEMPTS {
                    break;
                }
                eprintln!("{}", style::gray("restarting and resuming…"));
            }
            Some(code) => std::process::exit(code),
        }
    }
    Err(format!("still stuck after {ATTEMPTS} attempts; the finished part is kept, so running again resumes").into())
}

/// The actual export, resumable, in chunks.
fn work(args: &Remove, input: &Path, output: &Path) -> Result<()> {
    thread::spawn(|| {
        let (mut last, mut since) = (internal::heartbeat(), Instant::now());
        loop {
            thread::sleep(Duration::from_secs(1));
            let now = internal::heartbeat();
            if now != last {
                (last, since) = (now, Instant::now());
            } else if since.elapsed() > STALL {
                eprintln!("\nsomething stopped responding for {} s", STALL.as_secs());
                std::process::exit(RETRY_EXIT);
            }
        }
    });

    let started = Instant::now();
    let opts = &args.options;
    let (frames, found) = analyse(input)?;
    let selected = aks::select(&found, &opts.only, &opts.keep)?;
    if selected.is_empty() {
        println!("nothing to remove");
        return Ok(());
    }
    let plan = opts.build_plan(&selected)?;
    let loaded = load_model_for_plan(&plan, opts.model.as_deref())?;
    let (model_path, inpainter) = match loaded {
        Some((p, m)) => (Some(p), Some(m)),
        None => (None, None),
    };

    let removed_summary: Vec<String> = selected
        .iter()
        .enumerate()
        .map(|(i, d)| format!("{} ({})", d.id, plan.base_method(i)))
        .collect();
    let kept: Vec<&str> = found
        .iter()
        .filter(|d| !selected.iter().any(|s| s.id == d.id))
        .map(|d: &Detection| d.id.as_str())
        .collect();
    println!(
        "removing {}{}",
        removed_summary.join(", "),
        if kept.is_empty() { String::new() } else { style::gray(&format!(" · keeping {}", kept.join(", "))) },
    );
    if let Some(p) = &model_path {
        println!("{}", style::gray(&format!("model: {}", p.display())));
    }

    let frame_size = frames
        .first()
        .map(|f| (f.w, f.h))
        .or_else(|| selected.first().map(|d| d.frame))
        .unwrap_or((0, 0));
    let mut pipeline = FramePipeline::new(frame_size, &frames, &selected, plan.clone(), opts.smooth, inpainter)?;
    let seconds = internal::duration(input)?;
    let dir = internal::prepare_work_dir(input, output, &selected, &plan, opts.smooth, model_path.as_deref())?;

    let mut observer = CliObserver;
    let total = match internal::export(input, output, seconds, &dir, &mut pipeline, &mut observer) {
        Ok(total) => total,
        Err(e) if e.to_string() == "cancelled" => return Err(e),
        Err(e) => {
            eprintln!("\n{e}");
            std::process::exit(RETRY_EXIT);
        }
    };

    let took = started.elapsed().as_secs_f64();
    println!(
        "✓ saved {} {}",
        output.display(),
        style::gray(&format!("({total} frames in {}, {:.0}× real time)", clock(took), seconds / took)),
    );
    Ok(())
}

struct CliObserver;

impl ExportObserver for CliObserver {
    fn on_software_encoder(&mut self) {
        eprintln!("{}", style::gray("note: the hardware encoder didn't respond, so software encoding is used (slower)"));
    }

    fn on_start(&mut self, seconds: f64, already: usize, count: usize) {
        let resuming = if already > 0 { format!(", resuming: {already} of {count} minutes already done") } else { String::new() };
        println!("{}", style::gray(&format!("cleaning {} of video{resuming}…", clock(seconds))));
    }

    fn before_chunk(&mut self, dir: &Path, chunk: usize) -> Result<()> {
        test_hooks(dir, chunk)
    }

    fn dropped_frames_hook(&mut self, dir: &Path, chunk: usize) -> usize {
        test_drop(dir, chunk)
    }

    fn on_chunk_done(&mut self, done: usize, count: usize) {
        eprint!("\r{}", style::gray(&format!("  {done} of {count} minutes")));
    }

    fn on_finish(&mut self) {
        eprintln!();
    }
}

fn test_hooks(dir: &Path, chunk: usize) -> Result<()> {
    let fires = |var: &str, marker: &str| {
        let at = env::var(var).ok().and_then(|v| v.parse::<usize>().ok());
        let marker = dir.join(marker);
        let fire = at == Some(chunk) && !marker.exists();
        if fire {
            let _ = fs::write(&marker, "");
        }
        fire
    };
    if fires("AKS_TEST_STALL_AT_CHUNK", "stalled-once") {
        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    }
    if fires("AKS_TEST_FAIL_AT_CHUNK", "failed-once") {
        return Err("simulated encoder failure (as after the Mac sleeps)".into());
    }
    Ok(())
}

fn test_drop(dir: &Path, chunk: usize) -> usize {
    let at = env::var("AKS_TEST_DROP_AT_CHUNK").ok().and_then(|v| v.parse::<usize>().ok());
    let marker = dir.join("dropped-once");
    if at == Some(chunk) && !marker.exists() {
        let _ = fs::write(&marker, "");
        return 1;
    }
    0
}
