//! Finding text with Apple's Vision framework.
//!
//! Vision normally runs on the Neural Engine, which can stop answering (the request is
//! accepted but never completes). Every request therefore runs on its own thread with a
//! time limit; if the Neural Engine doesn't answer, the request is retried on the CPU, and
//! the rest of the run stays on the CPU. Slower, but it finishes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use aks_core::{Gray, Result, TextBox};
use objc2::AnyThread;
use objc2_core_foundation::CGRect;
use objc2_core_graphics::{CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGImageAlphaInfo};
use objc2_foundation::{NSArray, NSDictionary};
use objc2_vision::{
    VNDetectTextRectanglesRequest, VNImageRequestHandler, VNRecognizeTextRequest, VNRequest,
    VNRequestTextRecognitionLevel,
};

use crate::ns_error;

/// Set once the Neural Engine has failed to answer: everything after runs on the CPU.
static ON_CPU: AtomicBool = AtomicBool::new(false);
/// Set once any request has completed: the first can be slow while macOS prepares the model.
static WARM: AtomicBool = AtomicBool::new(false);
const FIRST_LIMIT: Duration = Duration::from_secs(120);
const LIMIT: Duration = Duration::from_secs(15);

/// Whether text recognition had to fall back to the CPU during this run.
pub fn text_on_cpu() -> bool {
    ON_CPU.load(Ordering::Relaxed)
}

#[derive(Clone, Copy)]
enum Mode {
    /// Read the text (about 70 ms at 480p): used once per video, on the median frame.
    Read,
    /// Only box it (about 5 ms at 480p): cheap enough to scan a whole video.
    Boxes,
}

/// All text found in a grayscale image, read and boxed in pixels (origin top-left).
pub fn find_text(img: &Gray) -> Result<Vec<TextBox>> {
    guarded(img, Mode::Read)
}

/// Boxes around text in a grayscale image, without reading it.
pub fn find_text_boxes(img: &Gray) -> Result<Vec<TextBox>> {
    guarded(img, Mode::Boxes)
}

/// Run a request with a time limit; if the Neural Engine doesn't answer, retry on the CPU.
fn guarded(img: &Gray, mode: Mode) -> Result<Vec<TextBox>> {
    if std::env::var_os("AKS_TEXT_ON_CPU").is_some() {
        ON_CPU.store(true, Ordering::Relaxed); // forced, for testing the fallback
    }
    loop {
        let cpu = ON_CPU.load(Ordering::Relaxed);
        let (tx, rx) = channel();
        let img = img.clone();
        // A request that never returns leaves this thread blocked; it's abandoned, not joined.
        thread::spawn(move || {
            let _ = tx.send(run(&img, mode, cpu).map_err(|e| e.to_string()));
        });
        let limit = if WARM.load(Ordering::Relaxed) { LIMIT } else { FIRST_LIMIT };
        // Wait in one-second steps, beating the heartbeat: this wait has its own time limit.
        let started = std::time::Instant::now();
        let result = loop {
            match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(r) => break Some(r),
                Err(_) if started.elapsed() < limit => crate::beat(),
                Err(_) => break None,
            }
        };
        match result {
            Some(result) => {
                WARM.store(true, Ordering::Relaxed);
                return result.map_err(Into::into);
            }
            None if !cpu => ON_CPU.store(true, Ordering::Relaxed),
            None => return Err("text recognition stopped responding, even on the CPU".into()),
        }
    }
}

fn run(img: &Gray, mode: Mode, cpu: bool) -> Result<Vec<TextBox>> {
    // SAFETY: the bitmap context draws on `px`: `w * h` bytes, one byte per pixel, rows `w`
    // bytes apart, exactly as described to CoreGraphics. `px` is declared first, so it's
    // dropped last, after the context and image that point into it. The rest are Vision calls
    // with valid objects.
    unsafe {
        let mut px = img.px.clone();
        let space = CGColorSpace::new_device_gray();
        let ctx = CGBitmapContextCreate(px.as_mut_ptr().cast(), img.w, img.h, 8, img.w, space.as_deref(), CGImageAlphaInfo::None.0)
            .ok_or("can't create image for OCR")?;
        let image = CGBitmapContextCreateImage(Some(&ctx)).ok_or("can't create image for OCR")?;
        let handler = VNImageRequestHandler::initWithCGImage_options(VNImageRequestHandler::alloc(), &image, &NSDictionary::new());
        let perform = |request: &VNRequest| -> Result<()> {
            #[allow(deprecated)] // the replacement needs per-stage device lists; this is enough
            request.setUsesCPUOnly(cpu);
            handler.performRequests_error(&NSArray::from_slice(&[request])).map_err(ns_error)
        };
        match mode {
            Mode::Read => {
                let request = VNRecognizeTextRequest::init(VNRecognizeTextRequest::alloc());
                request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
                perform(&request)?;
                Ok(request
                    .results()
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|obs| {
                        let best = obs.topCandidates(1).firstObject()?;
                        let mut b = text_box(img, obs.boundingBox());
                        (b.text, b.confidence) = (best.string().to_string(), best.confidence());
                        Some(b)
                    })
                    .collect())
            }
            Mode::Boxes => {
                let request = VNDetectTextRectanglesRequest::init(VNDetectTextRectanglesRequest::alloc());
                perform(&request)?;
                Ok(request.results().unwrap_or_default().iter().map(|obs| text_box(img, obs.boundingBox())).collect())
            }
        }
    }
}

/// Vision boxes are 0–1 with the origin at the bottom-left; convert to pixels, top-left.
fn text_box(img: &Gray, b: CGRect) -> TextBox {
    let (w, h) = (img.w as f64, img.h as f64);
    TextBox {
        text: String::new(),
        confidence: 1.0,
        x0: (b.origin.x * w).max(0.0) as usize,
        x1: ((b.origin.x + b.size.width) * w).min(w) as usize,
        y0: ((1.0 - b.origin.y - b.size.height) * h).max(0.0) as usize,
        y1: ((1.0 - b.origin.y) * h).min(h) as usize,
    }
}
