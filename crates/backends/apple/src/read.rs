//! Reading frames with AVFoundation.

use std::path::Path;

use aks_core::{Frame, Result, Time};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2_av_foundation::{
    AVAssetReader, AVAssetReaderStatus, AVAssetReaderTrackOutput, AVAssetTrack, AVMediaType,
    AVMediaTypeAudio, AVMediaTypeVideo, AVURLAsset,
};
use objc2_core_media::{CMSampleBuffer, CMTime, CMTimeRange};
use objc2_core_video::{
    CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress, kCVPixelBufferPixelFormatTypeKey,
    kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};

use crate::{beat, check_cancelled, ns, ns_error};

pub(crate) fn open(path: &Path) -> Result<Retained<AVURLAsset>> {
    if !path.is_file() {
        return Err(format!("no such file: {}", path.display()).into());
    }
    let path = path.to_str().ok_or("file path is not valid UTF-8")?;
    // SAFETY: Foundation and AVFoundation constructors, given a valid string and URL.
    unsafe {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        Ok(AVURLAsset::URLAssetWithURL_options(&url, None))
    }
}

/// The media type of video tracks, and of audio tracks.
pub(crate) fn video_type() -> Option<&'static AVMediaType> {
    // SAFETY: an immutable constant AVFoundation sets up when it loads, before any of our code.
    unsafe { AVMediaTypeVideo }
}

pub(crate) fn audio_type() -> Option<&'static AVMediaType> {
    // SAFETY: as for `video_type`.
    unsafe { AVMediaTypeAudio }
}

pub(crate) fn track(asset: &AVURLAsset, kind: Option<&AVMediaType>) -> Option<Retained<AVAssetTrack>> {
    #[allow(deprecated)] // the async replacement needs a completion handler; this runs once
    // SAFETY: a valid asset and media type; the method returns an owned (retained) array.
    unsafe {
        asset.tracksWithMediaType(kind?).firstObject()
    }
}

/// Length of the video in seconds.
pub fn duration(path: &Path) -> Result<f64> {
    #[allow(deprecated)]
    // SAFETY: reads a property of a valid asset.
    let d = unsafe { open(path)?.duration() };
    Ok(d.value as f64 / d.timescale as f64)
}

/// A reader that decodes the video track to NV12, optionally only within `range`.
pub(crate) fn video_reader(
    asset: &AVURLAsset,
    range: Option<CMTimeRange>,
) -> Result<(Retained<AVAssetReader>, Retained<AVAssetReaderTrackOutput>)> {
    let track = track(asset, video_type()).ok_or("no video track")?;
    // SAFETY: AVFoundation calls with valid objects; the settings dictionary holds an NSNumber
    // for the pixel format key, as AVAssetReaderTrackOutput expects.
    unsafe {
        let format = NSNumber::new_u32(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange);
        let settings = NSDictionary::<NSString, AnyObject>::from_slices(
            &[ns(kCVPixelBufferPixelFormatTypeKey)],
            &[&*format],
        );
        let output = AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(&track, Some(&settings));
        output.setAlwaysCopiesSampleData(false);
        let reader = AVAssetReader::assetReaderWithAsset_error(asset).map_err(ns_error)?;
        if let Some(range) = range {
            reader.setTimeRange(range);
        }
        reader.addOutput(&output);
        if !reader.startReading() {
            return Err(reader.error().map_or("can't read video".into(), ns_error));
        }
        Ok((reader, output))
    }
}

/// Whether a reader that ran out of samples reached the end, or failed (which also ends
/// `copyNextSampleBuffer`).
pub(crate) fn finished_ok(reader: &AVAssetReader) -> Result<()> {
    // SAFETY: reads properties of a valid reader.
    let (status, error) = unsafe { (reader.status(), reader.error()) };
    match status {
        AVAssetReaderStatus::Completed => Ok(()),
        _ => Err(error.map_or("reading video failed".into(), ns_error)),
    }
}

/// Copy a decoded sample into a `Frame`.
pub(crate) fn frame(sample: &CMSampleBuffer) -> Option<Frame> {
    // SAFETY: the buffer is NV12 (the reader was asked for it): a luma plane of `h` rows and a
    // chroma plane of `h / 2` rows, each row `stride` bytes apart and at least `w` bytes long.
    // Its memory is only read while locked, and only if the lock succeeded and the planes
    // exist (non-null), so every slice below lies inside the buffer.
    autoreleasepool(|_| unsafe {
        let buf = sample.image_buffer()?;
        let pts = sample.presentation_time_stamp();
        if CVPixelBufferLockBaseAddress(&buf, CVPixelBufferLockFlags::ReadOnly) != 0 {
            return None;
        }
        let (w, h) = (CVPixelBufferGetWidth(&buf), CVPixelBufferGetHeight(&buf));
        let mut planes = [Vec::with_capacity(w * h), Vec::with_capacity(w * h / 2)];
        let mut ok = true;
        for (plane, (out, rows)) in planes.iter_mut().zip([h, h / 2]).enumerate() {
            let base = CVPixelBufferGetBaseAddressOfPlane(&buf, plane) as *const u8;
            let stride = CVPixelBufferGetBytesPerRowOfPlane(&buf, plane);
            if base.is_null() || stride < w {
                ok = false;
                break;
            }
            for r in 0..rows {
                out.extend_from_slice(std::slice::from_raw_parts(base.add(r * stride), w));
            }
        }
        CVPixelBufferUnlockBaseAddress(&buf, CVPixelBufferLockFlags::ReadOnly);
        let [y, uv] = planes;
        ok.then_some(Frame { w, h, y, uv, pts: Time { value: pts.value, scale: pts.timescale } })
    })
}

/// Decode `n` keyframes spread evenly across the video. Keyframes are found from the file's
/// index (nothing decoded), and each is a full picture, so each read decodes one frame.
pub fn sample_keyframes(path: &Path, n: usize) -> Result<Vec<Frame>> {
    let asset = open(path)?;
    let track = track(&asset, video_type()).ok_or("no video track")?;
    let mut keys = Vec::new();
    // SAFETY: AVFoundation calls on a valid track and the cursor it made; nothing is decoded.
    unsafe {
        if !track.canProvideSampleCursors() {
            return Err("video has no sample index".into());
        }
        let cursor = track.makeSampleCursorAtFirstSampleInDecodeOrder().ok_or("video has no frames")?;
        loop {
            if cursor.currentSampleSyncInfo().sampleIsFullSync.as_bool() {
                keys.push(cursor.presentationTimeStamp());
            }
            if cursor.stepInDecodeOrderByCount(1) == 0 {
                break;
            }
        }
    }
    keys.sort_by(|a, b| (a.value as f64 / a.timescale as f64).total_cmp(&(b.value as f64 / b.timescale as f64)));
    if keys.len() > n {
        keys = (0..n).map(|i| keys[i * keys.len() / n]).collect();
    }

    let mut frames = Vec::with_capacity(keys.len());
    for start in keys {
        check_cancelled()?;
        beat();
        // SAFETY: builds a plain value struct.
        let range = CMTimeRange { start, duration: unsafe { CMTime::new(1, 1000) } };
        let (reader, output) = video_reader(&asset, Some(range))?;
        // SAFETY: reads from a reader that's started (by `video_reader`), then stops it.
        let sample = unsafe { output.copyNextSampleBuffer() };
        if let Some(f) = sample.as_deref().and_then(frame) {
            frames.push(f);
        }
        // SAFETY: as above.
        unsafe { reader.cancelReading() };
    }
    Ok(frames)
}

/// Decode the whole video and hand every `every`-th frame to `f`.
pub fn scan(path: &Path, every: usize, mut f: impl FnMut(&Frame) -> Result<()>) -> Result<()> {
    let asset = open(path)?;
    let (reader, output) = video_reader(&asset, None)?;
    let mut n = 0;
    // SAFETY: reads from a reader that's started (by `video_reader`).
    while let Some(sample) = unsafe { output.copyNextSampleBuffer() } {
        check_cancelled()?;
        beat();
        if n % every == 0
            && let Some(frame) = frame(&sample)
        {
            f(&frame)?;
        }
        n += 1;
    }
    finished_ok(&reader)
}

/// The frames at `times` (seconds, ascending): for each, the first frame at or after it, from
/// one pass over just that part of the video. Times past the end get no frame, so fewer frames
/// may come back.
pub fn frames_at(path: &Path, times: &[f64]) -> Result<Vec<Frame>> {
    let (Some(&first), Some(&last)) = (times.first(), times.last()) else { return Ok(vec![]) };
    let asset = open(path)?;
    // SAFETY: builds plain value structs.
    let range = unsafe { CMTimeRange { start: CMTime::with_seconds(first.max(0.0), 600), duration: CMTime::with_seconds(last - first + 1.0, 600) } };
    let (reader, output) = video_reader(&asset, Some(range))?;
    let (mut frames, mut next) = (Vec::with_capacity(times.len()), 0);
    // SAFETY: reads from a reader that's started (by `video_reader`).
    while let Some(sample) = unsafe { output.copyNextSampleBuffer() } {
        check_cancelled()?;
        beat();
        // SAFETY: reads the timestamp of a valid sample.
        let pts = unsafe { sample.presentation_time_stamp() };
        if (pts.value as f64 / pts.timescale as f64) + 1e-6 < times[next] {
            continue; // not needed: decoded, never copied out
        }
        let Some(f) = frame(&sample) else { continue };
        while next < times.len() && f.pts.seconds() + 1e-6 >= times[next] {
            frames.push(f.clone());
            next += 1;
        }
        if next == times.len() {
            // SAFETY: stops the reader started above.
            unsafe { reader.cancelReading() };
            return Ok(frames);
        }
    }
    finished_ok(&reader)?;
    Ok(frames)
}

/// How many video frames a file actually contains, read from its index (nothing decoded).
pub fn count_frames(path: &Path) -> Result<usize> {
    let asset = open(path)?;
    let track = track(&asset, video_type()).ok_or("no video track")?;
    // SAFETY: AVFoundation calls on a valid track and the cursor it made; nothing is decoded.
    unsafe {
        let Some(cursor) = track.makeSampleCursorAtFirstSampleInDecodeOrder() else { return Ok(0) };
        let mut n = 1;
        while cursor.stepInDecodeOrderByCount(1) == 1 {
            n += 1;
        }
        Ok(n)
    }
}
