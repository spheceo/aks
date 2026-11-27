//! Reading frames with AVFoundation.

use std::path::Path;

use aks_core::{Frame, Result, Time};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2_av_foundation::{
    AVAssetReader, AVAssetReaderStatus, AVAssetReaderTrackOutput, AVAssetTrack, AVMediaType,
    AVMediaTypeVideo, AVURLAsset,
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
    unsafe {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        Ok(AVURLAsset::URLAssetWithURL_options(&url, None))
    }
}

pub(crate) fn track(asset: &AVURLAsset, kind: Option<&AVMediaType>) -> Option<Retained<AVAssetTrack>> {
    #[allow(deprecated)] // the async replacement needs a completion handler; this runs once
    unsafe {
        asset.tracksWithMediaType(kind?).firstObject()
    }
}

/// Length of the video in seconds.
pub fn duration(path: &Path) -> Result<f64> {
    #[allow(deprecated)]
    let d = unsafe { open(path)?.duration() };
    Ok(d.value as f64 / d.timescale as f64)
}

/// A reader that decodes the video track to NV12, optionally only within `range`.
pub(crate) fn video_reader(
    asset: &AVURLAsset,
    range: Option<CMTimeRange>,
) -> Result<(Retained<AVAssetReader>, Retained<AVAssetReaderTrackOutput>)> {
    let track = track(asset, unsafe { AVMediaTypeVideo }).ok_or("no video track")?;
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
    match unsafe { reader.status() } {
        AVAssetReaderStatus::Completed => Ok(()),
        _ => Err(unsafe { reader.error() }.map_or("reading video failed".into(), ns_error)),
    }
}

/// Copy a decoded sample into a `Frame`.
pub(crate) fn frame(sample: &CMSampleBuffer) -> Option<Frame> {
    autoreleasepool(|_| unsafe {
        let buf = sample.image_buffer()?;
        let pts = sample.presentation_time_stamp();
        CVPixelBufferLockBaseAddress(&buf, CVPixelBufferLockFlags::ReadOnly);
        let (w, h) = (CVPixelBufferGetWidth(&buf), CVPixelBufferGetHeight(&buf));
        let mut planes = [Vec::with_capacity(w * h), Vec::with_capacity(w * h / 2)];
        for (plane, (out, rows)) in planes.iter_mut().zip([h, h / 2]).enumerate() {
            let base = CVPixelBufferGetBaseAddressOfPlane(&buf, plane) as *const u8;
            let stride = CVPixelBufferGetBytesPerRowOfPlane(&buf, plane);
            for r in 0..rows {
                out.extend_from_slice(std::slice::from_raw_parts(base.add(r * stride), w));
            }
        }
        CVPixelBufferUnlockBaseAddress(&buf, CVPixelBufferLockFlags::ReadOnly);
        let [y, uv] = planes;
        Some(Frame { w, h, y, uv, pts: Time { value: pts.value, scale: pts.timescale } })
    })
}

/// Decode `n` keyframes spread evenly across the video. Keyframes are found from the file's
/// index (nothing decoded), and each is a full picture, so each read decodes one frame.
pub fn sample_keyframes(path: &Path, n: usize) -> Result<Vec<Frame>> {
    let asset = open(path)?;
    let track = track(&asset, unsafe { AVMediaTypeVideo }).ok_or("no video track")?;
    let mut keys = Vec::new();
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
        let range = CMTimeRange { start, duration: unsafe { CMTime::new(1, 1000) } };
        let (reader, output) = video_reader(&asset, Some(range))?;
        if let Some(f) = unsafe { output.copyNextSampleBuffer() }.as_deref().and_then(frame) {
            frames.push(f);
        }
        unsafe { reader.cancelReading() };
    }
    Ok(frames)
}

/// Decode the whole video and hand every `every`-th frame to `f`.
pub fn scan(path: &Path, every: usize, mut f: impl FnMut(&Frame) -> Result<()>) -> Result<()> {
    let asset = open(path)?;
    let (reader, output) = video_reader(&asset, None)?;
    let mut n = 0;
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

/// How many video frames a file actually contains, read from its index (nothing decoded).
pub fn count_frames(path: &Path) -> Result<usize> {
    let asset = open(path)?;
    let track = track(&asset, unsafe { AVMediaTypeVideo }).ok_or("no video track")?;
    unsafe {
        let Some(cursor) = track.makeSampleCursorAtFirstSampleInDecodeOrder() else { return Ok(0) };
        let mut n = 1;
        while cursor.stepInDecodeOrderByCount(1) == 1 {
            n += 1;
        }
        Ok(n)
    }
}
