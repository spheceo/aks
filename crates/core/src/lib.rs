//! aks-core: the object removal engine.
//!
//! Platform-free: it works on decoded frames and never touches files, codecs or the
//! terminal. Backends (such as `aks-apple`) decode and encode video and read text;
//! frontends (such as `aks-cli`) decide what to do with the results.
//!
//! It has no `unsafe` code, and can't gain any: the compiler checks all of it.

#![forbid(unsafe_code)]

pub mod detect;
pub mod frame;
mod mask;
pub mod remove;

pub use detect::{Detection, Kind, Span, TextBox, detect, detect_text};
pub use frame::{Frame, Gray, Time};
pub use remove::{
    Method, RemovePlan, Remover, SmoothOptions, SmoothQueue, SmoothRemover, Subtitles, TimeRangeOverride,
    parse_override, parse_range_override, parse_time, smooth_fill_region, smooth_fill_temporal,
    texture_fill_region, texture_fill_temporal,
};

/// Any error, with a human-readable message.
pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;
