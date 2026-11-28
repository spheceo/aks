//! Removing overlays. Each kind of overlay has its own method, in its own module:
//!
//! - `overlay`: logos and watermarks that stay put for the whole video. See-through ones are
//!   undone with math; solid ones are filled from the pixels around them.
//! - `subtitles`: text that comes and goes, on a static camera. Filled from the scene just
//!   before and just after it, lined up with how things moved; `subtitles::plate` finds the
//!   solid box some sit on.
//! - `fill`: ways to fill a hole, shared by the methods above.

mod fill;
mod overlay;
mod subtitles;

pub use overlay::Remover;
pub use subtitles::Subtitles;
