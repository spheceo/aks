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
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use aks_core::{Detection, Remover, Result, Subtitles};

use super::{CANCELLED_EXIT, analyse, clock};
use crate::cli::Remove;
use crate::style;

/// Length of each exported chunk, in seconds.
const CHUNK: f64 = 60.0;
/// When resuming mid-video, seconds decoded before a chunk so subtitle removal catches up.
const WARMUP: f64 = 10.0;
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
    let finished = || fs::read_dir(work_dir(output)).map_or(0, |d| d.filter(|e| e.as_ref().is_ok_and(|e| e.path().extension().is_some_and(|x| x == "done"))).count());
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
        let (mut last, mut since) = (aks_apple::heartbeat(), Instant::now());
        loop {
            thread::sleep(Duration::from_secs(1));
            let now = aks_apple::heartbeat();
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
    let selected = select(&found, args)?;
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
    let seconds = aks_apple::duration(input)?;

    // Work folder, reused only if it belongs to this exact job.
    let dir = work_dir(output);
    let job = job_fingerprint(input, &selected)?;
    if fs::read_to_string(dir.join("job")).ok().as_deref() != Some(job.as_str()) {
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("job"), &job)?;
    }

    // From here on, any failure (except a deliberate Ctrl-C) is worth retrying: the finished
    // minutes are kept, and a fresh worker resumes after them.
    let total = match export(input, output, seconds, &dir, &mut subtitles, &remover) {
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

/// Clean the video chunk by chunk (skipping chunks already done), then join them. Returns
/// the number of frames written.
fn export(
    input: &Path,
    output: &Path,
    seconds: f64,
    dir: &Path,
    subtitles: &mut Option<Subtitles>,
    remover: &Remover,
) -> Result<usize> {
    let hardware = aks_apple::hardware_encoder_responds();
    if !hardware {
        eprintln!("{}", style::gray("note: the hardware encoder didn't respond, so software encoding is used (slower)"));
    }
    let count = (seconds / CHUNK).ceil().max(1.0) as usize;
    let already = (0..count).filter(|k| dir.join(format!("{k:05}.done")).exists()).count();
    let resuming = if already > 0 { format!(", resuming: {already} of {count} minutes already done") } else { String::new() };
    println!("{}", style::gray(&format!("cleaning {} of video{resuming}…", clock(seconds))));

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
                test_hooks(dir, k)?;
                let warmup = if continuous { 0.0 } else { WARMUP };
                let _ = fs::remove_file(&file); // a leftover from an attempt that failed checks
                let n = aks_apple::export_chunk(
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
                let n = n + test_drop(dir, k);
                let actual = if n > 0 { aks_apple::count_frames(&file)? } else { 0 };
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
        eprint!("\r{}", style::gray(&format!("  {} of {} minutes", k + 1, count)));
    }
    eprintln!();

    if output.exists() {
        fs::remove_file(output)?; // -y was given (checked before the worker started)
    }
    aks_apple::join(&chunks, input, output)?;
    let joined = aks_apple::count_frames(output)?;
    if joined != total {
        fs::remove_file(output)?;
        return Err(format!("the joined video has {joined} of {total} frames").into());
    }
    fs::remove_dir_all(dir)?;
    Ok(total)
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

/// Hidden work folder next to the output: `.<name>.aks-work`.
fn work_dir(output: &Path) -> PathBuf {
    let name = output.file_name().map_or("output".into(), |n| n.to_string_lossy().into_owned());
    output.parent().unwrap_or(Path::new(".")).join(format!(".{name}.aks-work"))
}

/// What makes a work folder reusable: same input file (path, size, date), same selection,
/// same aks version and chunk length.
fn job_fingerprint(input: &Path, selected: &[&Detection]) -> Result<String> {
    let meta = fs::metadata(input)?;
    let modified = meta.modified()?.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let ids: Vec<&str> = selected.iter().map(|d| d.hash.as_str()).collect();
    Ok(format!("{}\n{}\n{modified}\n{}\n{CHUNK}\n{}\n", input.display(), meta.len(), ids.join(","), super::VERSION))
}

/// Apply `--only` and `--keep`. Every selector must match something, so typos don't pass silently.
fn select<'a>(found: &'a [Detection], args: &Remove) -> Result<Vec<&'a Detection>> {
    for s in args.only.iter().chain(&args.keep) {
        if !found.iter().any(|d| d.matches(s)) {
            return Err(format!("nothing matches '{s}' (run detect to see ids)").into());
        }
    }
    let wanted = |d: &Detection| args.only.is_empty() || args.only.iter().any(|s| d.matches(s));
    let kept = |d: &Detection| args.keep.iter().any(|s| d.matches(s));
    Ok(found.iter().filter(|d| wanted(d) && !kept(d)).collect())
}
