//! aks-apple: the macOS backend.
//!
//! - Reading video with AVFoundation (hardware decoding), in the decoder's native NV12.
//! - Finding text with Vision OCR.
//! - Writing H.265 with AVAssetWriter (hardware encoding), audio copied as-is.
//!
//! Calling Apple's frameworks needs `unsafe`: Rust can't check code on the other side. Every
//! `unsafe` block says why it's sound in a `SAFETY:` comment, and clippy rejects one without.

#![deny(clippy::undocumented_unsafe_blocks)]

mod ocr;
mod read;
mod write;

pub use ocr::{find_text, find_text_boxes, text_on_cpu};
pub use read::{count_frames, duration, frames_at, sample_keyframes, scan};
pub use write::{Stats, export_chunk, hardware_encoder_responds, join, transcode};

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use aks_core::Error;
use objc2::rc::Retained;
use objc2_core_foundation::CFString;
use objc2_foundation::{NSError, NSString};

static CANCELLED: AtomicBool = AtomicBool::new(false);
static BEAT: AtomicUsize = AtomicUsize::new(0);

/// A counter that every long-running loop bumps as it makes progress. A caller can watch it:
/// if it stops changing, something is stuck (possibly inside an Apple call that never returns).
pub fn heartbeat() -> usize {
    BEAT.load(Ordering::Relaxed)
}

fn beat() {
    BEAT.fetch_add(1, Ordering::Relaxed);
}

/// Ask any running read, scan or export to stop cleanly (safe to call from a signal handler).
pub fn cancel() {
    CANCELLED.store(true, Ordering::Relaxed);
}

/// Error out if `cancel` has been called.
fn check_cancelled() -> aks_core::Result<()> {
    if CANCELLED.load(Ordering::Relaxed) { Err("cancelled".into()) } else { Ok(()) }
}

/// Turn an Apple error into ours.
fn ns_error(e: Retained<NSError>) -> Error {
    e.localizedDescription().to_string().into()
}

/// CoreFoundation strings and Foundation strings are the same object underneath.
fn ns(key: &CFString) -> &NSString {
    // SAFETY: CFString and NSString are "toll-free bridged": the same object in memory, so a
    // reference to one is a valid reference to the other, for the same lifetime.
    unsafe { &*(key as *const CFString as *const NSString) }
}
