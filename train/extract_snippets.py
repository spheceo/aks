"""Pre-extract short 7-frame clean clip snippets onto local SSD once (~10 min).

Avoids live 720p/1080p MP4 decoding during PyTorch training so an RTX 4060 stays
pinned near 95-100% GPU utilization. Reads docs/inpainter_dataset_manifest.json,
respects each clip's `usable_range` and `timestamp_exclude_zone`, and saves
320x320 uint8 RGB snippets (`(T, 320, 320, 3)`) + `index.json`.

Usage (from repo root):
  # Option A: pull directly from Google Drive via rclone using drive_id (deletes temp MP4 after each clip)
  python3 train/extract_snippets.py --rclone-remote gdrive: --out ~/datasets/aks_snippets

  # Option B: read already-downloaded MP4s from a local mirror folder
  python3 train/extract_snippets.py --source-dir ~/drive_mirror --out ~/datasets/aks_snippets
"""

from __future__ import annotations

import argparse
import json
import random
import subprocess
import tempfile
from pathlib import Path

import numpy as np
from tqdm import tqdm


def parse_mmss(token: str) -> float:
    parts = [float(p) for p in token.strip().split(":")]
    if len(parts) == 2:
        return parts[0] * 60.0 + parts[1]
    if len(parts) == 3:
        return parts[0] * 3600.0 + parts[1] * 60.0 + parts[2]
    return float(token)


def parse_usable_range(spec: str) -> tuple[float, float]:
    start_s, end_s = spec.split("-", 1)
    return parse_mmss(start_s), parse_mmss(end_s)


def safe_crop_bounds(w: int, h: int, exclude_zone: str) -> tuple[int, int, int, int]:
    """Return safe (x0, y0, x1, y1) region avoiding native camera timestamp zones."""
    x0, y0, x1, y1 = 0, 0, w, h
    zones = {z.strip() for z in exclude_zone.split("+") if z.strip() and z.strip() != "none"}
    if "top-strip" in zones or "top-right" in zones or "top-left" in zones:
        y0 = max(y0, int(h * 0.14))
    if "bottom-strip" in zones or "bottom-right" in zones or "bottom-left" in zones:
        y1 = min(y1, int(h * 0.86))
    return x0, y0, x1, y1


def probe_size(video: Path) -> tuple[int, int]:
    out = subprocess.check_output(
        [
            "ffprobe", "-v", "error", "-select_streams", "v:0",
            "-show_entries", "stream=width,height", "-of", "csv=p=0:s=x",
            str(video),
        ],
        text=True,
    ).strip()
    w_s, h_s = out.splitlines()[0].split("x")
    return int(w_s), int(h_s)


def extract_burst(
    video: Path,
    timestamp: float,
    num_frames: int,
    max_height: int,
) -> np.ndarray | None:
    """Fast-seek and decode `num_frames` consecutive RGB frames scaled to <= max_height."""
    vf = f"scale=-2:'min({max_height},ih)'"
    # Probe target size after scaling
    w, h = probe_size(video)
    if h > max_height:
        new_h = max_height
        new_w = int(round(w * (max_height / h)))
        new_w -= new_w % 2
    else:
        new_w, new_h = w, h

    cmd = [
        "ffmpeg", "-loglevel", "error",
        "-ss", f"{timestamp:.3f}",
        "-i", str(video),
        "-vf", vf,
        "-frames:v", str(num_frames),
        "-f", "rawvideo", "-pix_fmt", "rgb24", "-",
    ]
    res = subprocess.run(cmd, capture_output=True, check=False)
    expected = num_frames * new_h * new_w * 3
    if res.returncode != 0 or len(res.stdout) < expected:
        return None
    return np.frombuffer(res.stdout[:expected], dtype=np.uint8).reshape(num_frames, new_h, new_w, 3).copy()


def fetch_clip(clip: dict, source_dir: Path | None, rclone_remote: str | None, tmp_dir: Path) -> Path | None:
    if source_dir is not None:
        direct = source_dir / clip["case_folder"] / clip["filename"]
        if direct.exists():
            return direct
        flat = source_dir / clip["filename"]
        if flat.exists():
            return flat
        return None

    if rclone_remote is not None:
        dest = tmp_dir / f"{clip['clip_id']}.mp4"
        remote = rclone_remote.rstrip(":") + ":"
        res = subprocess.run(
            ["rclone", "backend", "copyid", remote, clip["drive_id"], str(dest)],
            capture_output=True,
            text=True,
            check=False,
        )
        if res.returncode == 0 and dest.exists():
            return dest
        # Fallback to remote path if remote includes a root folder prefix
        remote_path = f"{rclone_remote.rstrip('/')}/{clip['case_folder']}/{clip['filename']}"
        res2 = subprocess.run(["rclone", "copyto", remote_path, str(dest)], capture_output=True, text=True, check=False)
        if res2.returncode == 0 and dest.exists():
            return dest
    return None


def main() -> None:
    ap = argparse.ArgumentParser(description="Extract 7-frame clean SSD snippets from manifest")
    ap.add_argument("--manifest", type=Path, default=Path("docs/inpainter_dataset_manifest.json"))
    ap.add_argument("--out", type=Path, required=True, help="Output directory on fast local SSD (use ~/ on WSL2)")
    ap.add_argument("--source-dir", type=Path, default=None, help="Local directory containing the Drive clips")
    ap.add_argument("--rclone-remote", type=str, default=None, help="rclone Google Drive remote (e.g. 'gdrive:')")
    ap.add_argument("--snippets-per-clip", type=int, default=60)
    ap.add_argument("--frames", type=int, default=7, help="Consecutive frames per snippet (default 7)")
    ap.add_argument("--patch-size", type=int, default=320, help="Square patch size saved to SSD")
    ap.add_argument("--max-height", type=int, default=720)
    ap.add_argument("--seed", type=int, default=42)
    args = ap.parse_args()

    if args.source_dir is None and args.rclone_remote is None:
        ap.error("provide either --source-dir or --rclone-remote")

    manifest = json.loads(args.manifest.read_text())
    clips = manifest["clips"]
    args.out.mkdir(parents=True, exist_ok=True)
    rng = random.Random(args.seed)

    records: list[dict] = []
    index_path = args.out / "index.json"
    if index_path.exists():
        records = json.loads(index_path.read_text())
    done_clips = {r["clip_id"] for r in records}

    for clip in tqdm(clips, desc="Clips"):
        cid = clip["clip_id"]
        if cid in done_clips:
            continue

        with tempfile.TemporaryDirectory() as tmp:
            video = fetch_clip(clip, args.source_dir, args.rclone_remote, Path(tmp))
            if video is None:
                print(f"[skip] could not locate/fetch {cid} ({clip['filename']})")
                continue

            t_start, t_end = parse_usable_range(clip["usable_range"])
            span = max(1.0, (t_end - t_start) - 1.5)
            timestamps = [
                t_start + (i + rng.uniform(0.15, 0.85)) * (span / args.snippets_per_clip)
                for i in range(args.snippets_per_clip)
            ]

            clip_dir = args.out / cid
            clip_dir.mkdir(parents=True, exist_ok=True)
            domain = "bodycam" if clip["primary_category"].startswith("bodycam_") else "other"

            for idx, ts in enumerate(timestamps):
                burst = extract_burst(video, ts, args.frames, args.max_height)
                if burst is None:
                    continue
                _, bh, bw, _ = burst.shape
                sx0, sy0, sx1, sy1 = safe_crop_bounds(bw, bh, clip["timestamp_exclude_zone"])
                sw, sh = sx1 - sx0, sy1 - sy0
                ps = min(args.patch_size, sw, sh)
                if ps < 128:
                    continue
                cx = rng.randint(sx0, sx1 - ps)
                cy = rng.randint(sy0, sy1 - ps)
                patch = burst[:, cy : cy + ps, cx : cx + ps, :]

                rel = f"{cid}/{idx:04d}.npy"
                np.save(args.out / rel, patch)
                records.append({
                    "path": rel,
                    "clip_id": cid,
                    "case_folder": clip["case_folder"],
                    "category": clip["primary_category"],
                    "domain": domain,
                    "quality_tier": clip["quality_tier"],
                    "shape": list(patch.shape),
                })

        # Checkpoint index after every clip so interrupted runs resume cleanly
        index_path.write_text(json.dumps(records, indent=2))

    print(f"Done: {len(records)} snippets saved to {args.out}")


if __name__ == "__main__":
    main()
