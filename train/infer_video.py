"""Run a trained aks inpainter checkpoint (.pt or .aksin) on real video clips.

Produces playable H.264 (yuv420p) before/after MP4s, a zoomed overlay comparison MP4
for inspecting boiling/flicker/chroma ghosts in motion, an optional contact strip PNG,
and numerical video continuity metrics (temporal flicker ratio + seam discontinuity).

Examples:
  # Clean a translucent corner watermark on a 10-second bodycam test clip
  python3 train/infer_video.py \
    --ckpt runs/small_5mb/best.pt \
    --video holdout.mp4 --start 30 --duration 10 \
    --box 0.02,0.02,0.22,0.12 --mode translucent \
    --out eval/clean.mp4 \
    --side-by-side eval/compare.mp4 \
    --zoom-out eval/zoom_compare.mp4 \
    --contact-strip eval/strip.png \
    --metrics-json eval/metrics.json

  # Clean an opaque Like/Subscribe pop-up active from 4.0s to 9.5s inside the clip
  python3 train/infer_video.py \
    --ckpt runs/small_5mb/aks_inpainter_small.aksin \
    --video holdout.mp4 --start 0 --duration 15 \
    --box 420,560,860,670 --mode opaque --active-range 4.0-9.5 \
    --side-by-side eval/cta_compare.mp4 \
    --zoom-out eval/cta_zoom.mp4
"""

from __future__ import annotations

import argparse
import json
import subprocess
import time
from pathlib import Path

import numpy as np
import torch
from PIL import Image, ImageDraw, ImageFilter

from corrupt import rgb_to_yuv_bt601, yuv_to_rgb_bt601
from export_weights import load_aksin
from model import TemporalPatchUNet


def probe_video(video: Path) -> tuple[int, int, float]:
    out = subprocess.check_output(
        [
            "ffprobe", "-v", "error", "-select_streams", "v:0",
            "-show_entries", "stream=width,height,r_frame_rate",
            "-of", "json", str(video),
        ],
        text=True,
    )
    stream = json.loads(out)["streams"][0]
    w, h = int(stream["width"]), int(stream["height"])
    num, den = stream["r_frame_rate"].split("/")
    fps = float(num) / max(1.0, float(den))
    return w, h, fps


def decode_segment(
    video: Path,
    start: float,
    duration: float | None,
    max_height: int,
) -> tuple[np.ndarray, float]:
    orig_w, orig_h, fps = probe_video(video)
    if max_height > 0 and orig_h > max_height:
        h = max_height
        w = int(round(orig_w * (max_height / orig_h)))
        w -= w % 2
        vf = [f"scale={w}:{h}"]
    else:
        w, h = orig_w - (orig_w % 2), orig_h - (orig_h % 2)
        vf = [f"scale={w}:{h}"] if (w != orig_w or h != orig_h) else []

    cmd = ["ffmpeg", "-loglevel", "error"]
    if start > 0:
        cmd += ["-ss", f"{start:.3f}"]
    cmd += ["-i", str(video)]
    if duration is not None and duration > 0:
        cmd += ["-t", f"{duration:.3f}"]
    if vf:
        cmd += ["-vf", ",".join(vf)]
    cmd += ["-f", "rawvideo", "-pix_fmt", "rgb24", "-"]

    res = subprocess.run(cmd, capture_output=True, check=True)
    frame_bytes = h * w * 3
    n_frames = len(res.stdout) // frame_bytes
    if n_frames == 0:
        raise RuntimeError(f"decoded 0 frames from {video}")
    frames = np.frombuffer(res.stdout[: n_frames * frame_bytes], dtype=np.uint8).reshape(n_frames, h, w, 3).copy()
    return frames, fps


def encode_mp4(frames_u8: np.ndarray, fps: float, out_path: Path, crf: int = 18) -> None:
    _, h, w, _ = frames_u8.shape
    # Ensure even dimensions for yuv420p
    if h % 2 != 0 or w % 2 != 0:
        frames_u8 = frames_u8[:, : h - (h % 2), : w - (w % 2), :]
        _, h, w, _ = frames_u8.shape
    out_path.parent.mkdir(parents=True, exist_ok=True)
    cmd = [
        "ffmpeg", "-y", "-loglevel", "error",
        "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{w}x{h}", "-r", f"{fps:.3f}",
        "-i", "-",
        "-c:v", "libx264", "-preset", "medium", "-crf", str(crf),
        "-pix_fmt", "yuv420p", "-movflags", "+faststart",
        str(out_path),
    ]
    subprocess.run(cmd, input=frames_u8.tobytes(), check=True)


def load_model(ckpt_path: Path, device: torch.device, use_ema: bool = True) -> TemporalPatchUNet:
    if ckpt_path.suffix == ".aksin":
        header, state = load_aksin(ckpt_path)
        model = TemporalPatchUNet(temporal_frames=int(header["temporal_frames"]), channels=tuple(header["channels"]))
        model.load_state_dict(state)
    else:
        ckpt = torch.load(ckpt_path, map_location="cpu", weights_only=False)
        model = TemporalPatchUNet(temporal_frames=int(ckpt["temporal_frames"]), channels=tuple(ckpt["channels"]))
        state = ckpt["ema"] if (use_ema and "ema" in ckpt) else ckpt["model"]
        model.load_state_dict(state)
    return model.to(device).eval()


def parse_box(spec: str, frame_w: int, frame_h: int) -> tuple[int, int, int, int]:
    vals = [float(v.strip()) for v in spec.split(",")]
    if len(vals) != 4:
        raise ValueError(f"--box must be x0,y0,x1,y1, got {spec!r}")
    if all(0.0 <= v <= 1.0 for v in vals):
        x0, y0, x1, y1 = int(vals[0] * frame_w), int(vals[1] * frame_h), int(vals[2] * frame_w), int(vals[3] * frame_h)
    else:
        x0, y0, x1, y1 = (int(round(v)) for v in vals)
    x0, x1 = max(0, min(x0, frame_w - 2)), max(0, min(x1, frame_w))
    y0, y1 = max(0, min(y0, frame_h - 2)), max(0, min(y1, frame_h))
    if x1 <= x0 or y1 <= y0:
        raise ValueError(f"degenerate box {(x0, y0, x1, y1)} for frame {frame_w}x{frame_h}")
    return x0, y0, x1, y1


def padded_crop_box(box: tuple[int, int, int, int], frame_w: int, frame_h: int, pad: int) -> tuple[int, int, int, int]:
    """Expand `box` by `pad` and snap dimensions to multiples of 8 (required by 3-level U-Net)."""
    x0, y0, x1, y1 = box
    cx0, cy0 = max(0, x0 - pad), max(0, y0 - pad)
    cx1, cy1 = min(frame_w, x1 + pad), min(frame_h, y1 + pad)

    def snap8(a: int, b: int, limit: int) -> tuple[int, int]:
        size = max(32, ((b - a + 7) // 8) * 8)
        size = min(size, (limit // 8) * 8)
        mid = (a + b) // 2
        na = max(0, min(mid - size // 2, limit - size))
        return na, na + size

    cx0, cx1 = snap8(cx0, cx1, frame_w)
    cy0, cy1 = snap8(cy0, cy1, frame_h)
    return cx0, cy0, cx1, cy1


def make_soft_mask(crop_w: int, crop_h: int, box_rel: tuple[int, int, int, int], feather: int) -> tuple[np.ndarray, np.ndarray]:
    """Return (hard_mask, soft_mask) float32 in [0, 1] of shape (crop_h, crop_w)."""
    hard = Image.new("L", (crop_w, crop_h), 0)
    ImageDraw.Draw(hard).rectangle(box_rel, fill=255)
    hard_arr = np.asarray(hard, dtype=np.float32) / 255.0
    if feather > 0:
        soft_img = hard.filter(ImageFilter.GaussianBlur(radius=feather))
        soft_arr = np.asarray(soft_img, dtype=np.float32) / 255.0
    else:
        soft_arr = hard_arr
    return hard_arr, soft_arr


def compute_continuity_metrics(
    cleaned_crop_f32: np.ndarray,
    hard_mask: np.ndarray,
) -> dict[str, float]:
    """Measure video temporal stability inside the mask vs. the untouched surrounding border ring.

    `flicker_ratio` close to 1.0 means the inpainted patch moves/holds as smoothly as real pixels.
    Values significantly > 1.5 indicate visible boiling/flicker inside the mask.
    """
    t, h, w, _ = cleaned_crop_f32.shape
    mask_img = Image.fromarray((hard_mask * 255).astype(np.uint8), mode="L")
    outer = np.asarray(mask_img.filter(ImageFilter.MaxFilter(15)), dtype=np.float32) / 255.0
    border = np.clip(outer - hard_mask, 0.0, 1.0)

    # Frame-to-frame L1 delta (in [0, 255] scale for intuitive reading)
    if t > 1:
        dt = np.abs(cleaned_crop_f32[1:] - cleaned_crop_f32[:-1]).mean(axis=-1) * 255.0
        inside_denom = max(1.0, float(hard_mask.sum())) * (t - 1)
        border_denom = max(1.0, float(border.sum())) * (t - 1)
        flicker_inside = float((dt * hard_mask[None]).sum() / inside_denom)
        flicker_border = float((dt * border[None]).sum() / border_denom)
    else:
        flicker_inside, flicker_border = 0.0, 0.0

    # Spatial seam jump right along the 2-pixel mask perimeter vs surrounding border
    seam_outer = np.asarray(mask_img.filter(ImageFilter.MaxFilter(5)), dtype=np.float32) / 255.0
    seam_inner = np.asarray(mask_img.filter(ImageFilter.MinFilter(5)), dtype=np.float32) / 255.0
    seam = np.clip(seam_outer - seam_inner, 0.0, 1.0)

    gx = np.abs(cleaned_crop_f32[:, :, 1:, :] - cleaned_crop_f32[:, :, :-1, :]).mean(axis=-1) * 255.0
    gy = np.abs(cleaned_crop_f32[:, 1:, :, :] - cleaned_crop_f32[:, :-1, :, :]).mean(axis=-1) * 255.0
    grad = np.zeros((t, h, w), dtype=np.float32)
    grad[:, :, :-1] += gx
    grad[:, :-1, :] += gy
    seam_grad = float((grad * seam[None]).sum() / max(1.0, float(seam.sum()) * t))
    border_grad = float((grad * border[None]).sum() / max(1.0, float(border.sum()) * t))

    return {
        "flicker_inside_l1": round(flicker_inside, 3),
        "flicker_border_l1": round(flicker_border, 3),
        "flicker_ratio": round(flicker_inside / max(0.25, flicker_border), 3),
        "seam_grad_l1": round(seam_grad, 3),
        "border_grad_l1": round(border_grad, 3),
        "seam_grad_ratio": round(seam_grad / max(0.25, border_grad), 3),
    }


def stamp_label(frame_u8: np.ndarray, text: str) -> np.ndarray:
    img = Image.fromarray(frame_u8, mode="RGB")
    draw = ImageDraw.Draw(img)
    draw.rectangle([8, 8, 8 + len(text) * 8 + 12, 28], fill=(0, 0, 0))
    draw.text((14, 12), text, fill=(255, 255, 255))
    return np.asarray(img, dtype=np.uint8)


@torch.no_grad()
def run_crop_inference(
    model: TemporalPatchUNet,
    crop_u8: np.ndarray,
    hard_mask: np.ndarray,
    soft_mask: np.ndarray,
    opaque: bool,
    active_flags: np.ndarray,
    batch_size: int,
    device: torch.device,
) -> tuple[np.ndarray, float]:
    """Run sliding-window temporal inpainting on a (N, H, W, 3) crop."""
    n, ch, cw, _ = crop_u8.shape
    t_win = model.temporal_frames
    half = t_win // 2

    yuv = rgb_to_yuv_bt601(crop_u8.astype(np.float32) / 255.0)
    out_u8 = crop_u8.copy()

    active_indices = [i for i in range(n) if active_flags[i]]
    if not active_indices:
        return out_u8, 0.0

    mask_chw = hard_mask[None, :, :].astype(np.float32)
    task_chw = mask_chw if opaque else np.zeros_like(mask_chw)
    soft3 = soft_mask[..., None]

    t0 = time.perf_counter()
    for b_start in range(0, len(active_indices), batch_size):
        idxs = active_indices[b_start : b_start + batch_size]
        batch_np = np.empty((len(idxs), model.in_channels, ch, cw), dtype=np.float32)
        for bi, fi in enumerate(idxs):
            win_ids = [min(max(fi + off, 0), n - 1) for off in range(-half, half + 1)]
            win = yuv[win_ids].copy()
            if opaque:
                win[half] = win[half] * (1.0 - hard_mask[..., None])
            batch_np[bi, : t_win * 3] = np.transpose(win, (0, 3, 1, 2)).reshape(t_win * 3, ch, cw)
            batch_np[bi, t_win * 3] = mask_chw[0]
            batch_np[bi, t_win * 3 + 1] = task_chw[0]

        inp = torch.from_numpy(batch_np).to(device)
        pred_yuv = model(inp).permute(0, 2, 3, 1).cpu().numpy()  # (B, H, W, 3)

        for bi, fi in enumerate(idxs):
            blended_yuv = yuv[fi] * (1.0 - soft3) + pred_yuv[bi] * soft3
            rgb = yuv_to_rgb_bt601(blended_yuv)
            out_u8[fi] = np.clip(rgb * 255.0 + 0.5, 0.0, 255.0).astype(np.uint8)

    elapsed_ms = (time.perf_counter() - t0) * 1000.0
    return out_u8, elapsed_ms / max(1, len(active_indices))


def main() -> None:
    ap = argparse.ArgumentParser(description="Run aks inpainter on real MP4 clips and emit before/after videos")
    ap.add_argument("--ckpt", type=Path, required=True, help="Trained .pt checkpoint or exported .aksin file")
    ap.add_argument("--video", type=Path, required=True, help="Input video file")
    ap.add_argument("--box", type=str, required=True, help="Overlay box x0,y0,x1,y1 (pixels or normalized 0..1)")
    ap.add_argument("--mode", choices=["opaque", "translucent"], default="opaque")
    ap.add_argument("--start", type=float, default=0.0, help="Start offset in input video (seconds)")
    ap.add_argument("--duration", type=float, default=10.0, help="Segment duration to process (seconds, <=0 for full)")
    ap.add_argument("--active-range", type=str, default=None, help="Optional active overlay range within segment, e.g. '2.0-8.5'")
    ap.add_argument("--max-height", type=int, default=720)
    ap.add_argument("--pad", type=int, default=32, help="Context padding around overlay box in pixels")
    ap.add_argument("--feather", type=int, default=4, help="Soft feather radius in pixels at mask border")
    ap.add_argument("--batch-size", type=int, default=16)
    ap.add_argument("--zoom-scale", type=int, default=3, help="Upscale factor for --zoom-out comparison video")
    ap.add_argument("--out", type=Path, default=None, help="Save cleaned full MP4")
    ap.add_argument("--side-by-side", type=Path, default=None, help="Save BEFORE | AFTER full-frame MP4")
    ap.add_argument("--zoom-out", type=Path, default=None, help="Save zoomed BEFORE | AFTER crop MP4 (best for spotting flicker/ghosts)")
    ap.add_argument("--contact-strip", type=Path, default=None, help="Save 6-frame zoomed BEFORE/AFTER PNG strip")
    ap.add_argument("--metrics-json", type=Path, default=None, help="Save continuity & timing metrics JSON")
    ap.add_argument("--no-ema", action="store_true")
    args = ap.parse_args()

    device = torch.device("cuda" if torch.cuda.is_available() else ("mps" if torch.backends.mps.is_available() else "cpu"))
    model = load_model(args.ckpt, device, use_ema=not args.no_ema)

    dur = args.duration if args.duration and args.duration > 0 else None
    frames, fps = decode_segment(args.video, args.start, dur, args.max_height)
    n_frames, fh, fw, _ = frames.shape

    box = parse_box(args.box, fw, fh)
    cx0, cy0, cx1, cy1 = padded_crop_box(box, fw, fh, args.pad)
    cw, ch = cx1 - cx0, cy1 - cy0
    box_rel = (box[0] - cx0, box[1] - cy0, box[2] - cx0, box[3] - cy0)
    hard_mask, soft_mask = make_soft_mask(cw, ch, box_rel, args.feather)

    active_flags = np.ones(n_frames, dtype=bool)
    if args.active_range:
        s_str, e_str = args.active_range.split("-", 1)
        t_axis = np.arange(n_frames) / fps
        active_flags = (t_axis >= float(s_str)) & (t_axis <= float(e_str))

    orig_crop = frames[:, cy0:cy1, cx0:cx1, :]
    clean_crop, ms_per_crop = run_crop_inference(
        model=model,
        crop_u8=orig_crop,
        hard_mask=hard_mask,
        soft_mask=soft_mask,
        opaque=(args.mode == "opaque"),
        active_flags=active_flags,
        batch_size=args.batch_size,
        device=device,
    )

    cleaned = frames.copy()
    cleaned[:, cy0:cy1, cx0:cx1, :] = clean_crop

    active_clean_f32 = clean_crop[active_flags].astype(np.float32) / 255.0
    metrics = compute_continuity_metrics(active_clean_f32, hard_mask)
    metrics.update({
        "frames": int(n_frames),
        "active_frames": int(active_flags.sum()),
        "fps": round(fps, 3),
        "frame_size": [fw, fh],
        "crop_size": [cw, ch],
        "mode": args.mode,
        "ms_per_crop": round(ms_per_crop, 2),
        "device": str(device),
    })

    if args.out:
        encode_mp4(cleaned, fps, args.out)
        print(f"Saved cleaned video:      {args.out}")

    if args.side_by_side:
        sbs = np.empty((n_frames, fh, fw * 2, 3), dtype=np.uint8)
        for i in range(n_frames):
            sbs[i, :, :fw, :] = stamp_label(frames[i], "BEFORE")
            sbs[i, :, fw:, :] = stamp_label(cleaned[i], "AFTER")
        encode_mp4(sbs, fps, args.side_by_side)
        print(f"Saved side-by-side video: {args.side_by_side}")

    if args.zoom_out:
        zw, zh = cw * args.zoom_scale, ch * args.zoom_scale
        zoom_sbs = np.empty((n_frames, zh, zw * 2, 3), dtype=np.uint8)
        for i in range(n_frames):
            before_z = np.asarray(Image.fromarray(orig_crop[i]).resize((zw, zh), Image.NEAREST), dtype=np.uint8)
            after_z = np.asarray(Image.fromarray(clean_crop[i]).resize((zw, zh), Image.NEAREST), dtype=np.uint8)
            zoom_sbs[i, :, :zw, :] = stamp_label(before_z, "BEFORE (ZOOM)")
            zoom_sbs[i, :, zw:, :] = stamp_label(after_z, "AFTER (ZOOM)")
        encode_mp4(zoom_sbs, fps, args.zoom_out)
        print(f"Saved zoomed video:       {args.zoom_out}")

    if args.contact_strip:
        pick = np.linspace(0, max(0, n_frames - 1), min(6, n_frames)).astype(int)
        top_row = np.concatenate([orig_crop[i] for i in pick], axis=1)
        bot_row = np.concatenate([clean_crop[i] for i in pick], axis=1)
        strip = np.concatenate([top_row, bot_row], axis=0)
        args.contact_strip.parent.mkdir(parents=True, exist_ok=True)
        Image.fromarray(strip, mode="RGB").save(args.contact_strip)
        print(f"Saved contact strip:      {args.contact_strip}")

    if args.metrics_json:
        args.metrics_json.parent.mkdir(parents=True, exist_ok=True)
        args.metrics_json.write_text(json.dumps(metrics, indent=2))

    print(
        f"Metrics: {metrics['active_frames']}/{metrics['frames']} frames @ {metrics['ms_per_crop']:.2f} ms/crop "
        f"| flicker_ratio={metrics['flicker_ratio']:.2f} (in={metrics['flicker_inside_l1']:.2f}, border={metrics['flicker_border_l1']:.2f}) "
        f"| seam_ratio={metrics['seam_grad_ratio']:.2f}"
    )


if __name__ == "__main__":
    main()
