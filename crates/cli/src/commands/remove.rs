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
//!
//! While it runs, the Mac is kept from idle sleep (like an export in a video editor). If it
//! sleeps anyway (lid closed), anything that fails after waking is retried and resumes.

use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use aks::internal::{self, ExportObserver};
use aks_core::{Detection, Remover, Result, Subtitles};

use super::{CANCELLED_EXIT, analyse, clock};
use crate::cli::Remove;
use crate::style;

/// How long the worker's heartbeat may stop before it counts as stuck.
const STALL: Duration = Duration::from_secs(60);
/// How many workers in a row may fail without finishing any more of the video.
const ATTEMPTS: usize = 3;
/// Worker exit code meaning "try again": stuck, or a failure once cleaning had started
/// (e.g. the encoder's session lost to sleep). The supervisor starts a fresh worker.
const RETRY_EXIT: i32 = 3;

/// Remove detections from the video and save a clean H.265 copy.
pub fn remove(args: Remove) -> Result<()> {
    let output = args.output.clone().unwrap_or_else(|| args.video.with_extension("clean.mp4"));
    let input = args.video.canonicalize().map_err(|_| format!("no such file: {}", args.video.display()))?;
    if output.canonicalize().is_ok_and(|o| o == input) {
        return Err("refusing to overwrite the input video".into());
    }
    if args.worker {
        return match work(&args, &input, &output) {
            // An Apple service stopped answering: the supervisor's fresh worker should retry.
            Err(e) if e.to_string().contains("stopped responding") => {
                eprintln!("\n{e}");
                std::process::exit(RETRY_EXIT);
            }
            result => result,
        };
    }
    if output.exists() && !args.yes {
        return Err(format!("{} already exists (use -y to overwrite)", output.display()).into());
    }
    supervise(&output)
}

/// Run the worker, restarting it when it gets stuck or fails mid-export. Only attempts that
/// made no progress count toward the limit: a laptop that sleeps several times overnight
/// keeps going as long as each run finishes more of the video.
fn supervise(output: &Path) -> Result<()> {
    let finished = || {
        fs::read_dir(internal::work_dir(output))
            .map_or(0, |d| d.filter(|e| e.as_ref().is_ok_and(|e| e.path().extension().is_some_and(|x| x == "done"))).count())
    };
    // Keep the Mac awake until this process exits (macOS's own tool; ends with us). Optional:
    // if it can't start, the run still works, it just may pause during idle sleep.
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
            Some(code) if code == CANCELLED_EXIT as i32 => std::process::exit(code), // worker said why
            Some(RETRY_EXIT) | None => {
                failures = if finished() > before { 1 } else { failures + 1 };
                if failures >= ATTEMPTS {
                    break;
                }
                eprintln!("{}", style::gray("restarting and resuming…"));
            }
            Some(code) => std::process::exit(code), // a real error: the worker already printed it
        }
    }
    Err(format!("still stuck after {ATTEMPTS} attempts; the finished part is kept, so running again resumes").into())
}

/// The actual export, resumable, in chunks.
fn work(args: &Remove, input: &Path, output: &Path) -> Result<()> {
    // If no progress is made for `STALL`, exit so the supervisor can start a fresh worker.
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
    let (frames, found) = analyse(input)?;
    let selected = aks::select(&found, &args.only, &args.keep)?;
    if selected.is_empty() {
        println!("nothing to remove");
        return Ok(());
    }
    let names = |ds: &mut dyn Iterator<Item = &Detection>| ds.map(|d| d.id.as_str()).collect::<Vec<_>>().join(", ");
    let kept = found.iter().filter(|d| !selected.iter().any(|s| s.id == d.id));
    println!("removing {}{}", names(&mut selected.iter().copied()), match names(&mut kept.clone()) {
        k if k.is_empty() => String::new(),
        k => style::gray(&format!(" · keeping {k}")),
    });
    let remover = Remover::fit(&frames, &selected);
    let mut subtitles = Subtitles::fit(&frames, &selected);
    let seconds = internal::duration(input)?;
    let dir = internal::prepare_work_dir(input, output, &selected)?;

    // From here on, any failure (except a deliberate Ctrl-C) is worth retrying: the finished
    // minutes are kept, and a fresh worker resumes after them.
    let mut observer = CliObserver;
    let total = match internal::export(input, output, seconds, &dir, &mut subtitles, &remover, &mut observer) {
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

/// Test hooks, each firing once per work folder at chunk N, to prove the supervisor recovers:
/// - `AKS_TEST_STALL_AT_CHUNK=N`: freeze, like an Apple call that never returns.
/// - `AKS_TEST_FAIL_AT_CHUNK=N`: fail, like an encoder session lost when the Mac sleeps.
/// - `AKS_TEST_DROP_AT_CHUNK=N`: report one frame more than was written, like the encoder
///   silently dropping frames as the Mac sleeps (caught by the frame-count check).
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

/// Whether to pretend this chunk lost a frame (see `AKS_TEST_DROP_AT_CHUNK`), once.
fn test_drop(dir: &Path, chunk: usize) -> usize {
    let at = env::var("AKS_TEST_DROP_AT_CHUNK").ok().and_then(|v| v.parse::<usize>().ok());
    let marker = dir.join("dropped-once");
    if at == Some(chunk) && !marker.exists() {
        let _ = fs::write(&marker, "");
        return 1;
    }
    0
}
