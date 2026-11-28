"""Self-supervised synthetic overlay & H.264 4:2:0 corruption generator.

Calibrated directly against docs/inpainter_overlay_catalog.md (60 visually inspected
Bodycam & Interrogation YouTube channels across 2,131 unique Trello links):

Batch mix:
- ~50% Opaque hole-fill (`C1/C2/C3/D1/D2/D4/E`):
  - `D1` Speaker-colored bold outlined subs (cyan/red/green/magenta/yellow + 2-5px black stroke)
  - `D2` Classic white/yellow outlined or wide drop-shadow captions
  - `D3` Solid dark-box captions (bottom, corner, upper-third)
  - `D4` Word-pop / karaoke captions with abrupt mid-stack geometry/presence jumps
  - `C1` Opaque CAM N / OFFICER N / agency banners with soft drop shadows
  - `C2` Opaque network corner bugs (Law&Crime style with dark radial drop-shadow)
  - `C3` Upstream-watermark horizontal Gaussian blur bars
  - `E`  Temporary 3-8s animated Like/Subscribe CTA cards/pills (white/red/dark rounded cards
         + icon + wide soft shadow + optional slide-in/out pop)
- ~40% Translucent watermarks & residual ghosts (`A1/A2/B/D3-translucent`):
  - `A1` Monochrome faint-medium static wordmarks/seals (12%-45% opacity)
  - `A2` Saturated colored (crimson/magenta/navy/cyan) & dark-multiply watermarks (15%-65% opacity)
  - `B`  Gliding/bouncing watermarks drifting 1-6 px/frame across the temporal stack
  - `D3` Translucent dark-box captions (60%-80% opacity box + text)
  - Partial-unblend analytic ghosts (8%-35% leftover halo/tint)
- ~10% Zero-mask identity pass-through (`F`):
  - Ensures untouched pixels & clean footage pass through losslessly.

Post-composite compression:
- Fast YUV 4:2:0 chroma subsampling + 8x8 block quantization by default (keeps RTX 4060 ~95-100%)
- Optional real ffmpeg libx264 yuv420p CRF 20-28 round-trip (`--real-h264`)
"""

from __future__ import annotations

import io
import random
import subprocess
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont


SAMPLE_PHRASES = [
    "OFFICER 1",
    "OFFICER 2",
    "CAM 1",
    "CAM 3",
    "REARSEAT CAM",
    "BODYCAM",
    "DASHCAM",
    "BODYCAMTUBE",
    "ARRESTFLIX",
    "UNPOPULAR",
    "CODE BLUE CAM",
    "LAW&CRIME",
    "DAILY DOSE OF CRIME",
    "POLICE WATCH",
    "LENS OF LAW",
    "DEAD END",
    "CRIME TIME CAM",
    "PUT YOUR HANDS UP",
    "STEP OUT OF THE CAR",
    "WHAT IS YOUR NAME?",
    "I DIDN'T DO ANYTHING",
    "TURN AROUND SLOWLY",
    "[OVER COMMS]",
    "OFFICER: STAY RIGHT THERE",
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


def _dilate_mask(alpha_img: Image.Image, thresh: int, rng: random.Random) -> Image.Image:
    """Threshold alpha and randomly dilate 1-5 px to match real aks mask padding + shadow halos."""
    radius = rng.choice([3, 5, 7])
    return alpha_img.point(lambda a: 255 if a > thresh else 0).filter(ImageFilter.MaxFilter(radius))


def _draw_cta_card(w: int, h: int, rng: random.Random) -> tuple[Image.Image, Image.Image]:
    """Archetype E: Temporary 3-8s animated Like/Subscribe rounded CTA card/pill + wide drop shadow."""
    overlay = Image.new("RGBA", (w, h), (0, 0, 0, 0))

    card_w = rng.randint(int(w * 0.46), int(w * 0.86))
    card_h = rng.randint(max(22, int(h * 0.34)), max(28, int(h * 0.66)))
    x0 = rng.randint(6, max(6, w - card_w - 6))
    y0 = rng.randint(6, max(6, h - card_h - 6))
    x1, y1 = x0 + card_w, y0 + card_h
    radius = rng.randint(8, max(8, card_h // 2))

    # Wide soft drop shadow (8-14px blur like YouTube animated CTA cards)
    shadow = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle(
        [x0 + 2, y0 + 4, x1 + 2, y1 + 4], radius=radius, fill=(0, 0, 0, rng.randint(100, 165))
    )
    shadow = shadow.filter(ImageFilter.GaussianBlur(radius=rng.randint(4, 9)))
    overlay = Image.alpha_composite(overlay, shadow)
    draw = ImageDraw.Draw(overlay)

    theme = rng.choice(["white_card", "youtube_red", "dark_card"])
    if theme == "youtube_red":
        bg, fg, accent = (218, 22, 22, 255), (255, 255, 255, 255), (255, 255, 255, 255)
    elif theme == "white_card":
        bg, fg, accent = (248, 248, 248, 252), (24, 24, 24, 255), (220, 22, 22, 255)
    else:
        bg, fg, accent = (28, 28, 32, 245), (250, 250, 250, 255), (230, 30, 30, 255)

    draw.rounded_rectangle([x0, y0, x1, y1], radius=radius, fill=bg)

    # Thumbs-up / bell circle on left + optional red Subscribe pill on right
    icon_r = max(5, int(card_h * 0.26))
    cx = x0 + icon_r + 8
    cy = (y0 + y1) // 2
    draw.ellipse([cx - icon_r, cy - icon_r, cx + icon_r, cy + icon_r], fill=accent)

    if theme == "white_card" and card_w > 72:
        pill_x0 = cx + icon_r + 6
        pill_pad = max(3, int(card_h * 0.14))
        draw.rounded_rectangle(
            [pill_x0, y0 + pill_pad, x1 - 6, y1 - pill_pad],
            radius=max(4, (card_h - 2 * pill_pad) // 2),
            fill=(220, 22, 22, 255),
        )
        text_x = pill_x0 + 6
        text_col = (255, 255, 255, 255)
    else:
        text_x = cx + icon_r + 7
        text_col = fg

    label = rng.choice(["SUBSCRIBE", "LIKE & SUB", "SUBSCRIBED", "LIKE"])
    font = _get_font(int(card_h * 0.42))
    draw.text((text_x, y0 + int(card_h * 0.25)), label, font=font, fill=text_col)

    mask = _dilate_mask(overlay.split()[3], thresh=10, rng=rng)
    return overlay, mask


def _draw_subtitle_or_banner(
    w: int,
    h: int,
    rng: random.Random,
    translucent_box: bool = False,
) -> tuple[Image.Image, Image.Image]:
    """Archetypes C1/D1/D2/D3/D4: Speaker-colored outlined subs, drop-shadow subs, or boxed captions."""
    overlay = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    draw = ImageDraw.Draw(overlay)

    text = rng.choice(SAMPLE_PHRASES)
    font_size = rng.randint(max(12, int(h * 0.18)), max(16, int(h * 0.42)))
    font = _get_font(font_size)

    bbox = draw.textbbox((0, 0), text, font=font)
    tw, th = bbox[2] - bbox[0], bbox[3] - bbox[1]
    x0 = rng.randint(4, max(4, w - tw - 8))
    y0 = rng.randint(4, max(4, h - th - 8))

    has_plate = translucent_box or (rng.random() < 0.35)
    if has_plate:
        pad_x, pad_y = rng.randint(5, 14), rng.randint(3, 8)
        plate_alpha = rng.randint(150, 205) if translucent_box else rng.randint(225, 255)
        plate_col = rng.choice([(8, 8, 10, plate_alpha), (18, 22, 30, plate_alpha), (25, 45, 95, plate_alpha)])
        draw.rounded_rectangle(
            [max(0, x0 - pad_x), max(0, y0 - pad_y), min(w - 1, x0 + tw + pad_x), min(h - 1, y0 + th + pad_y)],
            radius=rng.randint(2, 6),
            fill=plate_col,
        )
    elif rng.random() < 0.45:
        # Wide soft drop-shadow behind non-boxed text (Patrol Stories / Beyond Evil / Law&Crime)
        shadow = Image.new("RGBA", (w, h), (0, 0, 0, 0))
        ImageDraw.Draw(shadow).text((x0 + 2, y0 + 2), text, font=font, fill=(0, 0, 0, rng.randint(140, 220)))
        shadow = shadow.filter(ImageFilter.GaussianBlur(radius=rng.randint(3, 6)))
        overlay = Image.alpha_composite(overlay, shadow)
        draw = ImageDraw.Draw(overlay)

    # Catalog D1/D2 speaker-color palette (cyan, coral-red, lime-green, magenta, broadcast yellow, white)
    text_col = rng.choice([
        (255, 255, 255, 255),
        (255, 226, 52, 255),
        (55, 215, 255, 255),   # cyan officer
        (255, 68, 68, 255),    # coral-red suspect
        (95, 240, 95, 255),    # lime green
        (245, 85, 210, 255),   # magenta
    ])
    stroke_w = rng.randint(2, 4) if not has_plate else rng.randint(0, 1)
    draw.text(
        (x0, y0),
        text,
        font=font,
        fill=text_col,
        stroke_width=stroke_w,
        stroke_fill=(0, 0, 0, 255),
    )

    mask = _dilate_mask(overlay.split()[3], thresh=12, rng=rng)
    return overlay, mask


def _draw_corner_bug_or_logo(
    w: int,
    h: int,
    rng: random.Random,
    opaque: bool,
) -> tuple[Image.Image, Image.Image, bool]:
    """Archetypes A1/A2/B/C2: Opaque corner bug (with optional dark radial halo) or translucent/colored/multiply logo.

    Returns (overlay_rgba, mask_l, is_multiply).
    """
    overlay = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    is_multiply = (not opaque) and (rng.random() < 0.18)

    alpha_val = rng.randint(235, 255) if opaque else rng.randint(30, 170)  # ~12%-67% opacity
    if is_multiply:
        color = (18, 18, 18, rng.randint(50, 120))
    elif opaque:
        color = rng.choice([
            (255, 255, 255, alpha_val),
            (240, 240, 240, alpha_val),
            (225, 32, 32, alpha_val),
            (40, 120, 235, alpha_val),
            (245, 200, 40, alpha_val),
        ])
    else:
        # A1 monochrome + A2 saturated magenta/crimson/navy/gold for 4:2:0 chroma bleed
        color = rng.choice([
            (255, 255, 255, alpha_val),
            (215, 215, 215, alpha_val),
            (217, 38, 75, alpha_val),   # crimson/magenta (Daily Dose / Unpopular / ArrestFlix)
            (29, 63, 166, alpha_val),   # navy blue (Code Blue Cam / Blueline)
            (205, 180, 95, alpha_val),  # gold seal (No BS / Dead End)
            (235, 40, 40, alpha_val),   # bright red (Red Crime)
        ])

    # C2 opaque network bugs often sit on a wide dark radial drop shadow (Law&Crime)
    if opaque and rng.random() < 0.55:
        halo = Image.new("RGBA", (w, h), (0, 0, 0, 0))
        hw, hh = rng.randint(int(w * 0.35), int(w * 0.72)), rng.randint(int(h * 0.35), int(h * 0.72))
        hx0 = rng.randint(4, max(4, w - hw - 4))
        hy0 = rng.randint(4, max(4, h - hh - 4))
        ImageDraw.Draw(halo).ellipse([hx0, hy0, hx0 + hw, hy0 + hh], fill=(0, 0, 0, rng.randint(120, 195)))
        halo = halo.filter(ImageFilter.GaussianBlur(radius=rng.randint(6, 12)))
        overlay = Image.alpha_composite(overlay, halo)

    draw = ImageDraw.Draw(overlay)

    # Optional emblem (circle, shield/rect, ring)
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

    text = rng.choice(SAMPLE_PHRASES[:17])
    font = _get_font(rng.randint(max(11, int(h * 0.14)), max(16, int(h * 0.34))))
    bbox = draw.textbbox((0, 0), text, font=font)
    tw, th = bbox[2] - bbox[0], bbox[3] - bbox[1]
    tx = rng.randint(4, max(4, w - tw - 4))
    ty = rng.randint(4, max(4, h - th - 4))
    stroke_w = rng.randint(0, 2) if not is_multiply else 0
    draw.text(
        (tx, ty),
        text,
        font=font,
        fill=color,
        stroke_width=stroke_w,
        stroke_fill=(0, 0, 0, min(255, int(alpha_val * 0.9))),
    )

    mask = _dilate_mask(overlay.split()[3], thresh=8, rng=rng)
    return overlay, mask, is_multiply


def _apply_blur_bar(frame_img: Image.Image, box: tuple[int, int, int, int], radius: int) -> Image.Image:
    """Archetype C3: Horizontal frosted Gaussian blur bar covering an upstream watermark."""
    x0, y0, x1, y1 = box
    out = frame_img.copy()
    region = out.crop((x0, y0, x1, y1)).filter(ImageFilter.GaussianBlur(radius=radius))
    out.paste(region, (x0, y0))
    return out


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
    quality = rng.randint(45, 82)
    out = np.empty_like(frames_u8)
    for i in range(t):
        buf = io.BytesIO()
        Image.fromarray(frames_u8[i], mode="RGB").save(buf, format="JPEG", quality=quality, subsampling=2)
        buf.seek(0)
        out[i] = np.asarray(Image.open(buf).convert("RGB"), dtype=np.uint8)
    return out


def _composite_overlay(base_rgb: Image.Image, ov_rgba: Image.Image, is_multiply: bool) -> Image.Image:
    if not is_multiply:
        return Image.alpha_composite(base_rgb.convert("RGBA"), ov_rgba).convert("RGB")
    # Dark-multiply watermark (e.g. Lens of Law): darkens underlying pixels proportionally to alpha
    alpha = ov_rgba.split()[3]
    dark = ImageChops.multiply(base_rgb, ov_rgba.convert("RGB"))
    return Image.composite(dark, base_rgb, alpha)


def synthesize_pair(
    clean_rgb_u8: np.ndarray,
    rng: random.Random,
    temporal_frames: int = 5,
    real_h264: bool = False,
) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    """Create two consecutive training windows (t and t+1) from a clean (T+1, H, W, 3) uint8 clip.

    Applies one consistent catalog-matched overlay + post-composite 4:2:0 compression across
    all T+1 frames so the training loop can directly supervise temporal continuity.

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

    # Catalog ratio: ~50% opaque, ~40% translucent/ghost, ~10% zero-mask identity
    roll = rng.random()
    if roll < 0.10:
        clean_yuv = rgb_to_yuv_bt601(clip.astype(np.float32) / 255.0)
        zero_m = np.zeros((1, h, w), dtype=np.float32)

        def build_noop(start: int, center: int) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
            stack = np.transpose(clean_yuv[start : start + temporal_frames], (0, 3, 1, 2)).reshape(temporal_frames * 3, h, w)
            inp = np.concatenate([stack, zero_m, zero_m], axis=0).astype(np.float32)
            tgt = np.transpose(clean_yuv[center], (2, 0, 1)).astype(np.float32)
            return inp, tgt, zero_m.copy()

        return (*build_noop(0, c0), *build_noop(1, c1))

    is_opaque = roll < 0.60  # 50% of total
    is_multiply = False
    blur_bar: tuple[tuple[int, int, int, int], int] | None = None
    ov: Image.Image | None = None
    mask_img: Image.Image | None = None

    if is_opaque:
        kind = rng.choices(["subs", "cta", "bug", "blur_bar"], weights=[0.44, 0.24, 0.22, 0.10])[0]
        if kind == "subs":
            ov, mask_img = _draw_subtitle_or_banner(w, h, rng, translucent_box=False)
        elif kind == "cta":
            ov, mask_img = _draw_cta_card(w, h, rng)
        elif kind == "bug":
            ov, mask_img, _ = _draw_corner_bug_or_logo(w, h, rng, opaque=True)
        else:
            bw = rng.randint(int(w * 0.45), int(w * 0.88))
            bh = rng.randint(max(12, int(h * 0.16)), max(18, int(h * 0.36)))
            bx0 = rng.randint(4, max(4, w - bw - 4))
            by0 = rng.randint(4, max(4, h - bh - 4))
            blur_bar = ((bx0, by0, bx0 + bw, by0 + bh), rng.randint(5, 10))
            mask_img = Image.new("L", (w, h), 0)
            ImageDraw.Draw(mask_img).rectangle(blur_bar[0], fill=255)
            mask_img = mask_img.filter(ImageFilter.MaxFilter(5))
    else:
        if rng.random() < 0.22:
            # Archetype D3 translucent dark-box captions (60%-80% box + text)
            ov, mask_img = _draw_subtitle_or_banner(w, h, rng, translucent_box=True)
        else:
            # Archetypes A1 / A2 / B translucent watermarks
            ov, mask_img, is_multiply = _draw_corner_bug_or_logo(w, h, rng, opaque=False)
            # 45% simulate a residual ghost left after partial pure-math un-blend
            if not is_multiply and rng.random() < 0.45:
                r_c, g_c, b_c, a_c = ov.split()
                scale = rng.uniform(0.15, 0.42)
                a_c = a_c.point(lambda v: int(v * scale))
                ov = Image.merge("RGBA", (r_c, g_c, b_c, a_c))

    # Temporal motion patterns matching catalog Section 3:
    # (1) static over shaky scene, (2) moving/bouncing 1-6 px/frame (B), (3) abrupt pop-in/out (D4/E)
    drift_x, drift_y = 0, 0
    if not is_opaque and rng.random() < 0.35:
        drift_x = rng.choice([-5, -4, -3, -2, -1, 1, 2, 3, 4, 5])
        drift_y = rng.choice([-3, -2, -1, 0, 0, 1, 2, 3])
    elif is_opaque and rng.random() < 0.15:
        drift_x = rng.choice([-3, -2, 0, 2, 3])
        drift_y = rng.choice([-2, 0, 2])

    # Optional abrupt mid-stack pop-in or pop-out (word-pop captions & sliding Like/Subscribe CTAs)
    pop_active = [True] * (temporal_frames + 1)
    if is_opaque and rng.random() < 0.18:
        cut = rng.randint(1, temporal_frames)
        if rng.random() < 0.5:
            pop_active = [i >= cut for i in range(temporal_frames + 1)]
        else:
            pop_active = [i < cut for i in range(temporal_frames + 1)]

    corrupted_u8 = np.empty_like(clip)
    masks = np.zeros((temporal_frames + 1, h, w), dtype=np.float32)

    for i in range(temporal_frames + 1):
        base = Image.fromarray(clip[i], mode="RGB")
        if not pop_active[i]:
            corrupted_u8[i] = clip[i]
            continue

        if blur_bar is not None:
            comp = _apply_blur_bar(base, blur_bar[0], blur_bar[1])
            masks[i] = np.asarray(mask_img, dtype=np.float32) / 255.0
        else:
            assert ov is not None and mask_img is not None
            dx = drift_x * (i - c0)
            dy = drift_y * (i - c0)
            if dx != 0 or dy != 0:
                shifted_ov = Image.new("RGBA", (w, h), (0, 0, 0, 0))
                shifted_ov.paste(ov, (dx, dy))
                comp = _composite_overlay(base, shifted_ov, is_multiply)
                shifted_m = Image.new("L", (w, h), 0)
                shifted_m.paste(mask_img, (dx, dy))
                masks[i] = np.asarray(shifted_m, dtype=np.float32) / 255.0
            else:
                comp = _composite_overlay(base, ov, is_multiply)
                masks[i] = np.asarray(mask_img, dtype=np.float32) / 255.0
        corrupted_u8[i] = np.asarray(comp, dtype=np.uint8)

    # Post-composite compression so the model learns to erase real H.264 chroma halos & ringing
    if rng.random() < 0.88:
        corrupted_u8 = _simulate_420_compression(corrupted_u8, rng, real_h264=real_h264)

    clean_yuv = rgb_to_yuv_bt601(clip.astype(np.float32) / 255.0)
    corrupted_yuv = rgb_to_yuv_bt601(corrupted_u8.astype(np.float32) / 255.0)

    def build_window(start: int, center: int) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        win = corrupted_yuv[start : start + temporal_frames].copy()
        m = masks[center]
        # For opaque hole-fill, zero out masked pixels on center frame while keeping neighbors
        # intact so the network can borrow revealed background across camera/watermark motion.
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
