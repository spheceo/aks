"""Self-supervised synthetic overlay & H.264 4:2:0 corruption generator.

Generates realistic training pairs on clean 5-frame clips covering:
1. Opaque overlays:
   - Burned-in subtitles (1-2 lines of outlined/shadowed text, optional backing plate)
   - Editorial banners (OFFICER 1, CAM 2, BODYCAM, DASHCAM)
   - Corner opaque badges/icons (circles, shields, pills + text)
   - Animated Like/Subscribe CTA cards/pills (white/red/dark rounded cards with
     thumbs-up / bell icons, SUBSCRIBE / LIKE text, drop shadow, optional slide drift)
2. Translucent watermarks & residual ghosts:
   - Semi-transparent logos/text (10%-70% opacity, sRGB-blended, static or +/-1 px jitter)
   - Partial-unblend ghosts (8%-25% leftover halo/tint simulating imperfect pure-math removal)
3. Post-composite compression:
   - Fast YUV 4:2:0 chroma subsampling + JPEG/8x8 block quantization (default, GPU stays 95-100%)
   - Optional real ffmpeg libx264 4:2:0 CRF 20-28 round-trip (--real-h264)
"""

from __future__ import annotations

import io
import random
import subprocess
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont


SAMPLE_PHRASES = [
    "OFFICER 1",
    "OFFICER 2",
    "CAM 1",
    "CAM 2",
    "BODYCAM",
    "DASHCAM",
    "BODYCAMTUBE",
    "ARRESTFLIX",
    "POLICE ACTIVITY",
    "CODE BLUE CAM",
    "LAW & CRIME",
    "EXPLORE WITH US",
    "MIDWEST SAFETY",
    "REAL WORLD POLICE",
    "PUT YOUR HANDS UP",
    "STEP OUT OF THE CAR",
    "WHAT IS YOUR NAME?",
    "I DIDN'T DO ANYTHING",
    "TURN AROUND SLOWLY",
    "DO YOU HAVE ANY WEAPONS?",
    "SUBSCRIBE",
    "LIKE & SUBSCRIBE",
    "DON'T FORGET TO LIKE",
]

_FONT_CANDIDATES = [
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/truetype/freefont/FreeSansBold.ttf",
    "/System/Library/Fonts/Helvetica.ttc",
    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    "/System/Library/Fonts/SFNS.ttf",
]
_FONT_CACHE: dict[int, ImageFont.FreeTypeFont | ImageFont.ImageFont] = {}


def _get_font(size: int) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    size = max(10, int(size))
    if size in _FONT_CACHE:
        return _FONT_CACHE[size]
    for path in _FONT_CANDIDATES:
        if Path(path).exists():
            try:
                font = ImageFont.truetype(path, size=size)
                _FONT_CACHE[size] = font
                return font
            except OSError:
                continue
    font = ImageFont.load_default()
    _FONT_CACHE[size] = font
    return font


def rgb_to_yuv_bt601(rgb: np.ndarray) -> np.ndarray:
    """Convert float32 RGB in [0, 1] (..., H, W, 3) -> YUV in [0, 1] matching NV12 BT.601."""
    r = rgb[..., 0]
    g = rgb[..., 1]
    b = rgb[..., 2]
    y = 0.299 * r + 0.587 * g + 0.114 * b
    u = -0.168736 * r - 0.331264 * g + 0.5 * b + 0.5
    v = 0.5 * r - 0.418688 * g - 0.081312 * b + 0.5
    return np.clip(np.stack([y, u, v], axis=-1), 0.0, 1.0).astype(np.float32)


def yuv_to_rgb_bt601(yuv: np.ndarray) -> np.ndarray:
    """Convert float32 YUV in [0, 1] (..., H, W, 3) -> RGB in [0, 1]."""
    y = yuv[..., 0]
    u = yuv[..., 1] - 0.5
    v = yuv[..., 2] - 0.5
    r = y + 1.402 * v
    g = y - 0.344136 * u - 0.714136 * v
    b = y + 1.772 * u
    return np.clip(np.stack([r, g, b], axis=-1), 0.0, 1.0).astype(np.float32)


def _draw_cta_card(w: int, h: int, rng: random.Random) -> tuple[Image.Image, Image.Image]:
    """Draw a realistic Like/Subscribe rounded CTA pill/card with icon + drop shadow."""
    overlay = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    draw = ImageDraw.Draw(overlay)

    card_w = rng.randint(int(w * 0.48), int(w * 0.86))
    card_h = rng.randint(max(22, int(h * 0.36)), max(28, int(h * 0.68)))
    x0 = rng.randint(4, max(4, w - card_w - 4))
    y0 = rng.randint(4, max(4, h - card_h - 4))
    x1, y1 = x0 + card_w, y0 + card_h
    radius = rng.randint(6, max(6, card_h // 2))

    # Drop shadow
    shadow = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    sdraw = ImageDraw.Draw(shadow)
    sdraw.rounded_rectangle([x0 + 2, y0 + 3, x1 + 2, y1 + 3], radius=radius, fill=(0, 0, 0, 150))
    shadow = shadow.filter(ImageFilter.GaussianBlur(radius=3))
    overlay = Image.alpha_composite(overlay, shadow)
    draw = ImageDraw.Draw(overlay)

    theme = rng.choice(["youtube_red", "white_card", "dark_card"])
    if theme == "youtube_red":
        bg = (218, 25, 25, 255)
        fg = (255, 255, 255, 255)
        accent = (255, 255, 255, 255)
    elif theme == "white_card":
        bg = (248, 248, 248, 250)
        fg = (25, 25, 25, 255)
        accent = (218, 25, 25, 255)
    else:
        bg = (24, 24, 28, 240)
        fg = (250, 250, 250, 255)
        accent = (230, 35, 35, 255)

    draw.rounded_rectangle([x0, y0, x1, y1], radius=radius, fill=bg)

    # Thumbs-up or bell icon circle on the left + red pill on right
    icon_r = max(5, int(card_h * 0.28))
    cx = x0 + icon_r + 8
    cy = (y0 + y1) // 2
    draw.ellipse([cx - icon_r, cy - icon_r, cx + icon_r, cy + icon_r], fill=accent)

    label = rng.choice(["SUBSCRIBE", "LIKE & SUB", "SUBSCRIBED", "LIKE"])
    font = _get_font(int(card_h * 0.44))
    draw.text((cx + icon_r + 7, y0 + int(card_h * 0.24)), label, font=font, fill=fg)

    # Mask covers the full card + drop shadow (dilated slightly like aks mask expansion)
    alpha = overlay.split()[3]
    mask = alpha.point(lambda a: 255 if a > 12 else 0).filter(ImageFilter.MaxFilter(5))
    return overlay, mask


def _draw_subtitle_or_banner(w: int, h: int, rng: random.Random) -> tuple[Image.Image, Image.Image]:
    """Draw 1-2 lines of burned-in subtitles or an OFFICER/CAM banner."""
    overlay = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    draw = ImageDraw.Draw(overlay)

    has_plate = rng.random() < 0.55
    text = rng.choice(SAMPLE_PHRASES)
    font_size = rng.randint(max(12, int(h * 0.20)), max(16, int(h * 0.42)))
    font = _get_font(font_size)

    bbox = draw.textbbox((0, 0), text, font=font)
    tw, th = bbox[2] - bbox[0], bbox[3] - bbox[1]
    x0 = rng.randint(4, max(4, w - tw - 8))
    y0 = rng.randint(4, max(4, h - th - 8))

    if has_plate:
        pad_x, pad_y = rng.randint(5, 12), rng.randint(3, 8)
        plate_alpha = rng.randint(170, 255)
        plate_col = rng.choice([(12, 12, 14, plate_alpha), (25, 45, 95, plate_alpha), (180, 25, 25, plate_alpha)])
        draw.rounded_rectangle(
            [max(0, x0 - pad_x), max(0, y0 - pad_y), min(w - 1, x0 + tw + pad_x), min(h - 1, y0 + th + pad_y)],
            radius=rng.randint(2, 6),
            fill=plate_col,
        )

    text_col = rng.choice([(255, 255, 255, 255), (255, 232, 60, 255), (240, 240, 240, 255)])
    stroke_w = rng.randint(1, 3) if not has_plate else rng.randint(0, 1)
    draw.text(
        (x0, y0),
        text,
        font=font,
        fill=text_col,
        stroke_width=stroke_w,
        stroke_fill=(0, 0, 0, 255),
    )

    alpha = overlay.split()[3]
    mask = alpha.point(lambda a: 255 if a > 15 else 0).filter(ImageFilter.MaxFilter(5))
    return overlay, mask


def _draw_corner_logo(w: int, h: int, rng: random.Random, opaque: bool) -> tuple[Image.Image, Image.Image]:
    """Draw a channel logo/badge (icon + text), either opaque or translucent."""
    overlay = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    draw = ImageDraw.Draw(overlay)

    alpha_val = 255 if opaque else rng.randint(30, 185)  # ~12% - 72% opacity for translucent
    color = rng.choice([
        (255, 255, 255, alpha_val),
        (235, 235, 235, alpha_val),
        (235, 45, 45, alpha_val),
        (55, 145, 245, alpha_val),
        (255, 210, 40, alpha_val),
    ])

    # Optional geometric emblem (circle/shield/box)
    if rng.random() < 0.7:
        ew = rng.randint(max(16, int(min(w, h) * 0.22)), max(24, int(min(w, h) * 0.55)))
        eh = rng.randint(max(16, int(min(w, h) * 0.22)), max(24, int(min(w, h) * 0.55)))
        ex0 = rng.randint(6, max(6, w - ew - 6))
        ey0 = rng.randint(6, max(6, h - eh - 6))
        shape = rng.choice(["ellipse", "rect", "ring"])
        if shape == "ellipse":
            draw.ellipse([ex0, ey0, ex0 + ew, ey0 + eh], fill=color)
        elif shape == "rect":
            draw.rounded_rectangle([ex0, ey0, ex0 + ew, ey0 + eh], radius=6, fill=color)
        else:
            draw.ellipse([ex0, ey0, ex0 + ew, ey0 + eh], outline=color, width=rng.randint(3, 6))

    text = rng.choice(SAMPLE_PHRASES[:14])
    font = _get_font(rng.randint(max(12, int(h * 0.16)), max(16, int(h * 0.34))))
    bbox = draw.textbbox((0, 0), text, font=font)
    tw, th = bbox[2] - bbox[0], bbox[3] - bbox[1]
    tx = rng.randint(4, max(4, w - tw - 4))
    ty = rng.randint(4, max(4, h - th - 4))
    stroke_w = rng.randint(0, 2)
    draw.text(
        (tx, ty),
        text,
        font=font,
        fill=color,
        stroke_width=stroke_w,
        stroke_fill=(0, 0, 0, min(255, int(alpha_val * 0.9))),
    )

    alpha = overlay.split()[3]
    mask = alpha.point(lambda a: 255 if a > 8 else 0).filter(ImageFilter.MaxFilter(5))
    return overlay, mask


def _draw_random_blob_mask(w: int, h: int, rng: random.Random) -> tuple[Image.Image, Image.Image]:
    """Random rectangular/brush opaque cutout so the model generalizes to arbitrary mask shapes."""
    overlay = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    draw = ImageDraw.Draw(overlay)
    col = (rng.randint(0, 255), rng.randint(0, 255), rng.randint(0, 255), 255)
    for _ in range(rng.randint(1, 3)):
        bw = rng.randint(max(12, w // 6), max(16, int(w * 0.65)))
        bh = rng.randint(max(10, h // 6), max(14, int(h * 0.55)))
        x0 = rng.randint(4, max(4, w - bw - 4))
        y0 = rng.randint(4, max(4, h - bh - 4))
        draw.rounded_rectangle([x0, y0, x0 + bw, y0 + bh], radius=rng.randint(2, 12), fill=col)
    alpha = overlay.split()[3]
    mask = alpha.point(lambda a: 255 if a > 10 else 0).filter(ImageFilter.MaxFilter(3))
    return overlay, mask


def _simulate_420_compression(frames_u8: np.ndarray, rng: random.Random, real_h264: bool = False) -> np.ndarray:
    """Apply post-composite 4:2:0 chroma blur + block compression (fast Pillow JPEG or real libx264)."""
    t, h, w, _ = frames_u8.shape
    if real_h264:
        crf = str(rng.randint(20, 28))
        with tempfile.TemporaryDirectory() as tmp:
            mp4 = Path(tmp) / "clip.mp4"
            enc = subprocess.run(
                [
                    "ffmpeg", "-y", "-loglevel", "error",
                    "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{w}x{h}", "-r", "30",
                    "-i", "-",
                    "-c:v", "libx264", "-preset", "ultrafast", "-crf", crf, "-pix_fmt", "yuv420p",
                    str(mp4),
                ],
                input=frames_u8.tobytes(),
                capture_output=True,
                check=False,
            )
            if enc.returncode == 0 and mp4.exists():
                dec = subprocess.run(
                    [
                        "ffmpeg", "-loglevel", "error", "-i", str(mp4),
                        "-f", "rawvideo", "-pix_fmt", "rgb24", "-",
                    ],
                    capture_output=True,
                    check=False,
                )
                if dec.returncode == 0 and len(dec.stdout) == frames_u8.nbytes:
                    return np.frombuffer(dec.stdout, dtype=np.uint8).reshape(t, h, w, 3).copy()

    # Fast 4:2:0 chroma subsampling + 8x8 DCT quantization via JPEG (Q=45..82)
    quality = rng.randint(48, 84)
    out = np.empty_like(frames_u8)
    for i in range(t):
        buf = io.BytesIO()
        Image.fromarray(frames_u8[i], mode="RGB").save(buf, format="JPEG", quality=quality, subsampling=2)
        buf.seek(0)
        out[i] = np.asarray(Image.open(buf).convert("RGB"), dtype=np.uint8)
    return out


def synthesize_pair(
    clean_rgb_u8: np.ndarray,
    rng: random.Random,
    temporal_frames: int = 5,
    real_h264: bool = False,
) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    """Create two consecutive training windows (t and t+1) from a clean (T+1, H, W, 3) uint8 clip.

    Applies one consistent overlay + post-composite compression across all T+1 frames so the
    training loop can directly supervise temporal stability `(pred1 - pred0)` vs `(tgt1 - tgt0)`.

    Returns:
      - inp0, tgt0, mask0: window `0..T` (center = t)
      - inp1, tgt1, mask1: window `1..T+1` (center = t+1)
    """
    n_total, h, w, _ = clean_rgb_u8.shape
    if n_total < temporal_frames + 1:
        raise ValueError(f"need at least {temporal_frames + 1} frames, got {n_total}")
    clip = clean_rgb_u8[: temporal_frames + 1]
    c0 = temporal_frames // 2
    c1 = c0 + 1

    is_opaque = rng.random() < 0.55
    if is_opaque:
        kind = rng.choices(["subtitle", "cta", "logo", "blob"], weights=[0.38, 0.24, 0.24, 0.14])[0]
        if kind == "subtitle":
            ov, mask_img = _draw_subtitle_or_banner(w, h, rng)
        elif kind == "cta":
            ov, mask_img = _draw_cta_card(w, h, rng)
        elif kind == "logo":
            ov, mask_img = _draw_corner_logo(w, h, rng, opaque=True)
        else:
            ov, mask_img = _draw_random_blob_mask(w, h, rng)
    else:
        ov, mask_img = _draw_corner_logo(w, h, rng, opaque=False)
        # 50% of translucent cases: simulate a residual ghost left after partial pure-math un-blend
        if rng.random() < 0.5:
            r, g, b, a = ov.split()
            scale = rng.uniform(0.18, 0.45)
            a = a.point(lambda v: int(v * scale))
            ov = Image.merge("RGBA", (r, g, b, a))

    # Optional subtle sub-pixel / 1-2 px motion across frames (moving watermarks or sliding CTA)
    drift_x = rng.choice([0, 0, 0, -1, 1]) if not is_opaque else rng.choice([0, 0, 0, 0, -2, 2])
    drift_y = rng.choice([0, 0, 0, -1, 1])

    corrupted_u8 = np.empty_like(clip)
    masks = np.empty((temporal_frames + 1, h, w), dtype=np.float32)

    for i in range(temporal_frames + 1):
        base = Image.fromarray(clip[i], mode="RGB").convert("RGBA")
        dx = drift_x * (i - c0)
        dy = drift_y * (i - c0)
        if dx != 0 or dy != 0:
            shifted = Image.new("RGBA", (w, h), (0, 0, 0, 0))
            shifted.paste(ov, (dx, dy))
            comp = Image.alpha_composite(base, shifted)
            shifted_m = Image.new("L", (w, h), 0)
            shifted_m.paste(mask_img, (dx, dy))
            masks[i] = np.asarray(shifted_m, dtype=np.float32) / 255.0
        else:
            comp = Image.alpha_composite(base, ov)
            masks[i] = np.asarray(mask_img, dtype=np.float32) / 255.0
        corrupted_u8[i] = np.asarray(comp.convert("RGB"), dtype=np.uint8)

    # Post-composite compression so the model learns to erase real H.264 chroma halos & ringing
    if rng.random() < 0.85:
        corrupted_u8 = _simulate_420_compression(corrupted_u8, rng, real_h264=real_h264)

    clean_yuv = rgb_to_yuv_bt601(clip.astype(np.float32) / 255.0)
    corrupted_yuv = rgb_to_yuv_bt601(corrupted_u8.astype(np.float32) / 255.0)

    def build_window(start: int, center: int) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        win = corrupted_yuv[start : start + temporal_frames].copy()
        m = masks[center]
        # For opaque hole-fill, zero out masked pixels on center frame while keeping neighbors
        # intact so the network can borrow revealed background across camera motion.
        if is_opaque:
            win[temporal_frames // 2] = win[temporal_frames // 2] * (1.0 - m[..., None])
        stack_chw = np.transpose(win, (0, 3, 1, 2)).reshape(temporal_frames * 3, h, w)
        mask_chw = m[None, :, :]
        task_chw = mask_chw if is_opaque else np.zeros_like(mask_chw)
        inp = np.concatenate([stack_chw, mask_chw, task_chw], axis=0).astype(np.float32)
        tgt = np.transpose(clean_yuv[center], (2, 0, 1)).astype(np.float32)
        return inp, tgt, mask_chw.astype(np.float32)

    inp0, tgt0, mask0 = build_window(0, c0)
    inp1, tgt1, mask1 = build_window(1, c1)
    return inp0, tgt0, mask0, inp1, tgt1, mask1


def synthesize_sample(
    clean_rgb_u8: np.ndarray,
    rng: random.Random,
    real_h264: bool = False,
) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Create a single (model_input, target_yuv, mask) triplet from a clean (T, H, W, 3) uint8 clip."""
    t = clean_rgb_u8.shape[0]
    padded = np.concatenate([clean_rgb_u8, clean_rgb_u8[-1:]], axis=0)
    inp0, tgt0, mask0, _, _, _ = synthesize_pair(padded, rng, temporal_frames=t, real_h264=real_h264)
    return inp0, tgt0, mask0
