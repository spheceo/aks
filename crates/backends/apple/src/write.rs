//! Decode → clean → encode, on three threads at once.
//!
//! A long export can be written in chunks (`export_chunk`) and joined at the end (`join`),
//! which copies the chunks without re-encoding and adds the original audio once. Chunks make
//! exports resumable: a failure costs one chunk, not the whole video.
//!
//! Before an export, a tiny test encode checks that the hardware encoder answers. If it
//! doesn't (Apple's media engine can stop responding without erroring), the export uses
//! Apple's software H.265 encoder instead: slower, but it finishes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, channel, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use aks_core::{Frame, Result};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2_av_foundation::{
    AVAssetReader, AVAssetReaderTrackOutput, AVAssetWriter, AVAssetWriterInput,
    AVAssetWriterStatus,
    AVAssetWriterInputPixelBufferAdaptor, AVFileTypeMPEG4, AVMediaTypeAudio, AVMediaTypeVideo,
    AVURLAsset, AVVideoAllowFrameReorderingKey, AVVideoAverageBitRateKey, AVVideoCodecKey, AVVideoCodecTypeHEVC,
    AVVideoCompressionPropertiesKey, AVVideoEncoderSpecificationKey, AVVideoHeightKey, AVVideoWidthKey,
};
use objc2_core_foundation::CFRetained;
use objc2_core_media::{CMSampleBuffer, CMTime, CMTimeRange, kCMTimeZero};
use aks_core::Time;
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferPool,
    CVPixelBufferUnlockBaseAddress, kCVPixelBufferHeightKey, kCVPixelBufferPixelFormatTypeKey,
    kCVPixelBufferWidthKey, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};

use crate::read::{finished_ok, frame, open, track, video_reader};
use crate::{CANCELLED, beat, ns, ns_error};

/// H.265 bitrate, in bits per pixel per frame (≈3 Mbps at 1080p30, ≈350 kbps at 480p18).
const BITS_PER_PIXEL: f64 = 0.05;
/// Frames buffered between pipeline stages.
const QUEUE: usize = 16;
/// Chunks are read from at least this many seconds before their start (see `run`).
const LEAD_IN: f64 = 0.5;
/// How long the hardware encoder gets to finish a tiny test encode.
const PROBE_LIMIT: Duration = Duration::from_secs(10);
/// Threads cleaning frames in parallel (one is ~1,200 fps at 480p; the encoder ~1,100).
const CLEANERS: usize = 3;

pub struct Stats {
    pub frames: usize,
    /// True if the hardware encoder didn't answer and software encoding was used.
    pub software: bool,
    /// Wall-clock time for the whole decode → clean → encode.
    pub elapsed: Duration,
}

/// Re-encode `input` to `output` as H.265. Every video frame goes through `sequential` (one
/// at a time, in order, for work that tracks state across frames) and then `clean` (several
/// frames at once, in any order). Audio is copied across untouched. `output` must not exist.
pub fn transcode(
    input: &Path,
    output: &Path,
    mut sequential: impl FnMut(&mut Frame) + Send,
    clean: impl Fn(&mut Frame) + Sync,
) -> Result<Stats> {
    let started = Instant::now();
    let hardware = hardware_encoder_responds();
    let result = run(input, output, Part::Whole, hardware, &mut sequential, &clean);
    if result.is_err() {
        let _ = std::fs::remove_file(output); // never leave a half-written file behind
    }
    Ok(Stats { frames: result?, software: !hardware, elapsed: started.elapsed() })
}

/// Export the video between `start` and `end` seconds to `output` (video only, timestamps
/// kept as in the source), for joining later. The `warmup` seconds before `start` are decoded
/// and passed to `sequential` only, so stateful work catches up without being encoded.
/// Returns the number of frames written (0 if the range had none: no file is made).
#[allow(clippy::too_many_arguments)]
pub fn export_chunk(
    input: &Path,
    output: &Path,
    start: f64,
    end: f64,
    warmup: f64,
    hardware: bool,
    mut sequential: impl FnMut(&mut Frame) + Send,
    clean: impl Fn(&mut Frame) + Sync,
) -> Result<usize> {
    let result = run(input, output, Part::Range { start, end, warmup }, hardware, &mut sequential, &clean);
    if result.is_err() {
        let _ = std::fs::remove_file(output);
    }
    result
}

/// Which part of the video an export covers.
#[derive(Clone, Copy)]
enum Part {
    /// All of it, with audio.
    Whole,
    /// A chunk, video only, for `join`.
    Range { start: f64, end: f64, warmup: f64 },
}

fn run(
    input: &Path,
    output: &Path,
    part: Part,
    hardware: bool,
    sequential: &mut (impl FnMut(&mut Frame) + Send),
    clean: &(impl Fn(&mut Frame) + Sync),
) -> Result<usize> {
    let (decoded_tx, decoded_rx) = sync_channel::<(usize, Frame)>(QUEUE);
    let (cleaned_tx, cleaned_rx) = sync_channel::<(usize, Frame)>(QUEUE);
    // Shared by the cleaners and dropped with the last of them, so if the encoder stops
    // early (and the cleaners with it), the decoder's next send fails instead of blocking.
    let decoded_rx = Arc::new(Mutex::new(decoded_rx));
    let range = match part {
        Part::Whole => None,
        Part::Range { start, end, warmup } => {
            // Always start a little early: the reader trims the frame straddling the range
            // start to the start time, which would duplicate the previous chunk's last frame.
            // Starting early puts that trimmed copy before `start`, where it's skipped.
            let from = (start - warmup.max(LEAD_IN)).max(0.0);
            Some(unsafe { CMTimeRange { start: CMTime::with_seconds(from, 600), duration: CMTime::with_seconds(end - from, 600) } })
        }
    };

    let frames = thread::scope(|s| -> Result<usize> {
        let decoder = s.spawn(move || -> Result<()> {
            let asset = open(input)?;
            let (reader, out) = video_reader(&asset, range)?;
            let mut n = 0;
            while let Some(sample) = unsafe { out.copyNextSampleBuffer() } {
                if CANCELLED.load(Ordering::Relaxed) {
                    unsafe { reader.cancelReading() };
                    return Ok(()); // the encoder sees the end, notices the cancel, and stops cleanly
                }
                beat();
                if let Some(mut f) = frame(&sample) {
                    let t = f.pts.seconds();
                    if let Part::Range { end, .. } = part
                        && t >= end
                    {
                        continue; // belongs to the next chunk
                    }
                    sequential(&mut f);
                    if let Part::Range { start, .. } = part
                        && t < start
                    {
                        continue; // warm-up only: seen, not encoded
                    }
                    if decoded_tx.send((n, f)).is_err() {
                        // Encoder stopped early: its error is the one to report.
                        unsafe { reader.cancelReading() };
                        return Ok(());
                    }
                    n += 1;
                }
            }
            finished_ok(&reader)
        });
        // Several cleaners share the work; each owns a sender, so the channel closes (and the
        // encoder knows the video has ended) once they're all done.
        for _ in 0..CLEANERS {
            let (rx, tx) = (Arc::clone(&decoded_rx), cleaned_tx.clone());
            s.spawn(move || {
                loop {
                    // Take a frame and release the lock *before* cleaning, so cleaners overlap.
                    let next = rx.lock().unwrap().recv();
                    let Ok((n, mut f)) = next else { break };
                    clean(&mut f);
                    if tx.send((n, f)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(cleaned_tx);
        drop(decoded_rx);
        // Off the main thread: AVAssetWriter warns when finishing there.
        let encoder = s.spawn(|| encode(input, output, part, hardware, in_order(cleaned_rx)));
        let frames = encoder.join().map_err(|_| "encoder crashed");
        decoder.join().map_err(|_| "decoder crashed")??;
        frames?
    })?;
    Ok(frames)
}

/// Frames arrive from several cleaners slightly out of order; hand them on in order.
fn in_order(rx: Receiver<(usize, Frame)>) -> impl Iterator<Item = Frame> {
    let (mut next, mut waiting) = (0, HashMap::new());
    std::iter::from_fn(move || {
        while !waiting.contains_key(&next) {
            let (n, f) = rx.recv().ok()?;
            waiting.insert(n, f);
        }
        next += 1;
        waiting.remove(&(next - 1))
    })
}

/// Write frames as H.265 with the input's audio. Returns how many frames were written.
fn encode(input: &Path, output: &Path, part: Part, hardware: bool, mut frames: impl Iterator<Item = Frame>) -> Result<usize> {
    let chunk = matches!(part, Part::Range { .. });
    let Some(first) = frames.next() else {
        return if chunk { Ok(0) } else { Err("video has no frames".into()) };
    };
    let asset = open(input)?;
    let fps = track(&asset, unsafe { AVMediaTypeVideo }).map_or(30.0, |t| unsafe { t.nominalFrameRate() } as f64);
    let (writer, video, adaptor) = video_writer(output, first.w, first.h, fps, hardware)?;

    unsafe {
        // Audio: copied as-is, if there is any (chunks are video only: `join` adds it).
        let mut audio = if chunk { None } else { Audio::open(&asset)? };
        if let Some(a) = &audio {
            writer.addInput(&a.input);
        }

        if !writer.startWriting() {
            return Err(writer.error().map_or("can't start writing".into(), ns_error));
        }
        // Chunks start their timeline at zero so their frames keep the source's timestamps.
        writer.startSessionAtSourceTime(if chunk { kCMTimeZero } else { cm(&first) });
        let pool = adaptor.pixelBufferPool().ok_or("no pixel buffer pool")?;

        let mut count = 0;
        for f in std::iter::once(first).chain(frames) {
            let t = f.pts.seconds();
            // Wait for the encoder; meanwhile give the writer the audio it needs to interleave.
            while !video.isReadyForMoreMediaData() {
                // A failed writer never becomes ready again: report it instead of hanging.
                if writer.status() != AVAssetWriterStatus::Writing {
                    return Err(writer.error().map_or("the video encoder stopped".into(), ns_error));
                }
                if let Some(a) = &mut audio {
                    a.feed(f64::INFINITY, None);
                }
                thread::sleep(Duration::from_micros(100));
            }
            if let Some(a) = &mut audio {
                a.feed(t + 0.5, None);
            }
            autoreleasepool(|_| -> Result<()> {
                let buf = pixel_buffer(&pool)?;
                copy_in(&f, &buf);
                if !adaptor.appendPixelBuffer_withPresentationTime(&buf, cm(&f)) {
                    return Err(writer.error().map_or("writing a frame failed".into(), ns_error));
                }
                Ok(())
            })?;
            count += 1;
            beat();
        }

        if CANCELLED.load(Ordering::Relaxed) {
            writer.cancelWriting();
            return Err("cancelled".into());
        }
        video.markAsFinished();
        if let Some(a) = &mut audio {
            a.feed(f64::INFINITY, Some(&writer));
        }
        #[allow(deprecated)] // the async version needs a completion handler
        if !writer.finishWriting() {
            return Err(writer.error().map_or("finishing the file failed".into(), ns_error));
        }
        Ok(count)
    }
}

/// Join exported chunks (in order) into `output` without re-encoding, adding the audio of
/// `audio_from` (the source video) once, untouched. `output` must not exist.
pub fn join(chunks: &[PathBuf], audio_from: &Path, output: &Path) -> Result<()> {
    // Off the main thread: AVAssetWriter warns when finishing there.
    let result = thread::scope(|s| s.spawn(|| join_inner(chunks, audio_from, output)).join()).map_err(|_| "join crashed")?;
    if result.is_err() {
        let _ = std::fs::remove_file(output);
    }
    result
}

fn join_inner(chunks: &[PathBuf], audio_from: &Path, output: &Path) -> Result<()> {
    let readers = chunks
        .iter()
        .map(|c| {
            let asset = open(c)?;
            let track = track(&asset, unsafe { AVMediaTypeVideo }).ok_or("chunk has no video")?;
            unsafe {
                let out = AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(&track, None);
                let reader = AVAssetReader::assetReaderWithAsset_error(&asset).map_err(ns_error)?;
                reader.addOutput(&out);
                Ok((reader, out))
            }
        })
        .collect::<Result<Vec<_>>>()?;
    // Compressed samples, skipping marker-only buffers (they carry no frames).
    let mut samples = readers.into_iter().flat_map(|(reader, out)| {
        let started = unsafe { reader.startReading() };
        std::iter::from_fn(move || unsafe { out.copyNextSampleBuffer() }.filter(|_| started).map(|s| (s, reader.clone())))
            .filter(|(s, _)| unsafe { s.num_samples() } > 0)
    });
    let Some((first, _)) = samples.next() else { return Err("nothing to join".into()) };

    let path = output.to_str().ok_or("output path is not valid UTF-8")?;
    unsafe {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        let writer = AVAssetWriter::assetWriterWithURL_fileType_error(&url, AVFileTypeMPEG4.unwrap()).map_err(ns_error)?;
        let hint = first.format_description();
        let video = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings_sourceFormatHint(
            AVMediaTypeVideo.unwrap(),
            None,
            hint.as_deref(),
        );
        video.setExpectsMediaDataInRealTime(false);
        objc2::exception::catch(std::panic::AssertUnwindSafe(|| writer.addInput(&video)))
            .map_err(|e| format!("can't join chunks: {e:?}"))?;
        let source = open(audio_from)?;
        let mut audio = Audio::open(&source)?;
        if let Some(a) = &audio {
            writer.addInput(&a.input);
        }
        if !writer.startWriting() {
            return Err(writer.error().map_or("can't start writing".into(), ns_error));
        }
        writer.startSessionAtSourceTime(kCMTimeZero);
        for sample in std::iter::once(first).chain(samples.map(|(s, _)| s)) {
            let t = sample.presentation_time_stamp();
            while !video.isReadyForMoreMediaData() {
                if writer.status() != AVAssetWriterStatus::Writing {
                    return Err(writer.error().map_or("joining failed".into(), ns_error));
                }
                if let Some(a) = &mut audio {
                    a.feed(f64::INFINITY, None);
                }
                thread::sleep(Duration::from_micros(100));
            }
            if let Some(a) = &mut audio {
                a.feed(t.value as f64 / t.timescale as f64 + 0.5, None);
            }
            if !video.appendSampleBuffer(&sample) {
                return Err(writer.error().map_or("joining failed".into(), ns_error));
            }
            beat();
        }
        video.markAsFinished();
        if let Some(a) = &mut audio {
            a.feed(f64::INFINITY, Some(&writer));
        }
        #[allow(deprecated)]
        if !writer.finishWriting() {
            return Err(writer.error().map_or("finishing the file failed".into(), ns_error));
        }
        Ok(())
    }
}

/// An MP4 writer with one H.265 video input fed NV12 frames through a pixel buffer pool.
/// `hardware` requires Apple's hardware encoder; otherwise its software encoder is used.
fn video_writer(
    output: &Path,
    w: usize,
    h: usize,
    fps: f64,
    hardware: bool,
) -> Result<(Retained<AVAssetWriter>, Retained<AVAssetWriterInput>, Retained<AVAssetWriterInputPixelBufferAdaptor>)> {
    let path = output.to_str().ok_or("output path is not valid UTF-8")?;
    unsafe {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        let writer = AVAssetWriter::assetWriterWithURL_fileType_error(&url, AVFileTypeMPEG4.unwrap()).map_err(ns_error)?;
        let bitrate = (w * h) as f64 * fps.max(1.0) * BITS_PER_PIXEL;
        // Speed priority: ~1.7x faster hardware encode, visually identical (SSIM 0.9936 vs
        // 0.9940), ~9% bigger files. VideoToolbox keys, passed through by AVFoundation.
        // Only the hardware encoder supports it; the software one rejects the key.
        let speed_first = NSString::from_str("PrioritizeEncodingSpeedOverQuality");
        let (rate, yes) = (NSNumber::new_f64(bitrate), NSNumber::new_bool(true));
        // No frame reordering: decode order = display order, so chunks join without overlap.
        let no = NSNumber::new_bool(false);
        let mut properties: Vec<(&NSString, &AnyObject)> = vec![
            (AVVideoAverageBitRateKey.unwrap(), &*rate),
            (AVVideoAllowFrameReorderingKey.unwrap(), &*no),
        ];
        if hardware {
            properties.push((&speed_first, &*yes));
        }
        let compression = dict(&properties);
        let encoder = dict(&[
            (&NSString::from_str("RequireHardwareAcceleratedVideoEncoder"), &*NSNumber::new_bool(hardware)),
            (&NSString::from_str("EnableHardwareAcceleratedVideoEncoder"), &*NSNumber::new_bool(hardware)),
        ]);
        let settings = dict(&[
            (AVVideoCodecKey.unwrap(), AVVideoCodecTypeHEVC.unwrap() as &AnyObject),
            (AVVideoWidthKey.unwrap(), &*NSNumber::new_usize(w)),
            (AVVideoHeightKey.unwrap(), &*NSNumber::new_usize(h)),
            (AVVideoCompressionPropertiesKey.unwrap(), &*compression),
            (AVVideoEncoderSpecificationKey.unwrap(), &*encoder),
        ]);
        // AVFoundation throws (rather than erroring) on settings it can't use: catch it.
        let video = objc2::exception::catch(std::panic::AssertUnwindSafe(|| {
            AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(AVMediaTypeVideo.unwrap(), Some(&settings))
        }))
        .map_err(|e| format!("the video encoder refused its settings: {e:?}"))?;
        video.setExpectsMediaDataInRealTime(false);
        let pool_attrs = dict(&[
            (ns(kCVPixelBufferPixelFormatTypeKey), &*NSNumber::new_u32(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange)),
            (ns(kCVPixelBufferWidthKey), &*NSNumber::new_usize(w)),
            (ns(kCVPixelBufferHeightKey), &*NSNumber::new_usize(h)),
        ]);
        let adaptor = AVAssetWriterInputPixelBufferAdaptor::assetWriterInputPixelBufferAdaptorWithAssetWriterInput_sourcePixelBufferAttributes(
            &video,
            Some(&pool_attrs),
        );
        objc2::exception::catch(std::panic::AssertUnwindSafe(|| writer.addInput(&video)))
            .map_err(|e| format!("the video encoder refused its settings: {e:?}"))?;
        Ok((writer, video, adaptor))
    }
}

/// Whether the hardware encoder answers: a tiny test encode on its own thread, with a time
/// limit. A stuck encoder leaves that thread blocked forever; it's abandoned, not joined.
pub fn hardware_encoder_responds() -> bool {
    if std::env::var_os("AKS_SOFTWARE_ENCODER").is_some() {
        return false; // forced, for testing the fallback
    }
    let (tx, rx) = channel();
    thread::spawn(move || {
        let _ = tx.send(probe().is_ok());
    });
    rx.recv_timeout(PROBE_LIMIT).unwrap_or(false)
}

/// Encode a few grey frames with the hardware encoder to a temporary file.
fn probe() -> Result<()> {
    let path = std::env::temp_dir().join(format!("aks-encoder-check-{}.mp4", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let (w, h) = (256, 144);
    let (writer, video, adaptor) = video_writer(&path, w, h, 30.0, true)?;
    let result = unsafe {
        (|| -> Result<()> {
            if !writer.startWriting() {
                return Err("can't start".into());
            }
            writer.startSessionAtSourceTime(CMTime::new(0, 30));
            let pool = adaptor.pixelBufferPool().ok_or("no pool")?;
            for n in 0..3 {
                while !video.isReadyForMoreMediaData() {
                    thread::sleep(Duration::from_millis(1));
                }
                let f = Frame { w, h, y: vec![128; w * h], uv: vec![128; w * h / 2], pts: Time { value: n, scale: 30 } };
                let buf = pixel_buffer(&pool)?;
                copy_in(&f, &buf);
                if !adaptor.appendPixelBuffer_withPresentationTime(&buf, cm(&f)) {
                    return Err("append failed".into());
                }
            }
            video.markAsFinished();
            #[allow(deprecated)]
            if writer.finishWriting() { Ok(()) } else { Err("finish failed".into()) }
        })()
    };
    let _ = std::fs::remove_file(&path);
    result
}

fn dict(pairs: &[(&NSString, &AnyObject)]) -> Retained<NSDictionary<NSString, AnyObject>> {
    let (keys, values): (Vec<_>, Vec<_>) = pairs.iter().copied().unzip();
    NSDictionary::from_slices(&keys, &values)
}

fn cm(f: &Frame) -> CMTime {
    unsafe { CMTime::new(f.pts.value, f.pts.scale) }
}

fn pixel_buffer(pool: &CVPixelBufferPool) -> Result<CFRetained<CVPixelBuffer>> {
    let mut raw: *mut CVPixelBuffer = std::ptr::null_mut();
    unsafe {
        CVPixelBufferPool::create_pixel_buffer(None, pool, NonNull::from(&mut raw));
        Ok(CFRetained::from_raw(NonNull::new(raw).ok_or("out of pixel buffers")?))
    }
}

fn copy_in(f: &Frame, buf: &CVPixelBuffer) {
    unsafe {
        CVPixelBufferLockBaseAddress(buf, CVPixelBufferLockFlags::empty());
        for (plane, (src, rows)) in [(&f.y, f.h), (&f.uv, f.h / 2)].into_iter().enumerate() {
            let base = CVPixelBufferGetBaseAddressOfPlane(buf, plane) as *mut u8;
            let stride = CVPixelBufferGetBytesPerRowOfPlane(buf, plane);
            for r in 0..rows {
                std::ptr::copy_nonoverlapping(src[r * f.w..].as_ptr(), base.add(r * stride), f.w);
            }
        }
        CVPixelBufferUnlockBaseAddress(buf, CVPixelBufferLockFlags::empty());
    }
}

/// The input's compressed audio, copied into the output as the video progresses.
struct Audio {
    _reader: Retained<AVAssetReader>,
    output: Retained<AVAssetReaderTrackOutput>,
    input: Retained<AVAssetWriterInput>,
    next: Option<Retained<CMSampleBuffer>>,
}

impl Audio {
    fn open(asset: &AVURLAsset) -> Result<Option<Audio>> {
        let Some(track) = track(asset, unsafe { AVMediaTypeAudio }) else { return Ok(None) };
        unsafe {
            let output = AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(&track, None);
            let reader = AVAssetReader::assetReaderWithAsset_error(asset).map_err(ns_error)?;
            reader.addOutput(&output);
            if !reader.startReading() {
                return Ok(None);
            }
            let next = output.copyNextSampleBuffer();
            if next.is_none() {
                return Ok(None); // an audio track with no samples: write the video alone
            }
            let hint = next.as_ref().and_then(|s| s.format_description());
            let input = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings_sourceFormatHint(
                AVMediaTypeAudio.unwrap(),
                None,
                hint.as_deref(),
            );
            input.setExpectsMediaDataInRealTime(false);
            Ok(Some(Audio { _reader: reader, output, input, next }))
        }
    }

    /// Append audio up to `until` seconds. If the input isn't ready, return (`wait` None)
    /// or wait for it while `wait`'s writer is still writing (at the end). Marks the audio
    /// finished when it runs out, otherwise the writer keeps waiting for more before
    /// accepting video.
    fn feed(&mut self, until: f64, wait: Option<&AVAssetWriter>) {
        unsafe {
            while let Some(sample) = &self.next {
                let t = sample.presentation_time_stamp();
                if (t.value as f64 / t.timescale as f64) > until {
                    return;
                }
                if !self.input.isReadyForMoreMediaData() {
                    // A failed writer never becomes ready again; finishing reports its error.
                    match wait {
                        Some(writer) if writer.status() == AVAssetWriterStatus::Writing => {}
                        _ => return,
                    }
                    thread::sleep(Duration::from_micros(100));
                    continue;
                }
                self.input.appendSampleBuffer(sample);
                self.next = self.output.copyNextSampleBuffer();
                if self.next.is_none() {
                    self.input.markAsFinished();
                }
            }
        }
    }
}
