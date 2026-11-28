# `aks` Patch-Inpainter Training Pipeline

Self-supervised PyTorch training pipeline for the tiny temporal crop inpainter described in [`docs/inpainter.md`](../docs/inpainter.md).

## Environment (RTX 4060 — Native Ubuntu or WSL2)

- Prefer **native Ubuntu** or **WSL2** (store extracted snippets on Linux SSD `~/datasets/...`, **never** `/mnt/c/...`).
- Install `ffmpeg`, `rclone` (logged into Google Drive), and PyTorch with CUDA:

```bash
python3 -m venv .venv
source .venv/bin/activate
pip install -r train/requirements.txt
```

Verify the pipeline in ~5 seconds before pulling any footage:

```bash
python3 train/model.py
python3 train/train.py --smoke-test --run /tmp/aks_smoke
python3 train/export_weights.py --ckpt /tmp/aks_smoke/best.pt --out /tmp/aks_smoke/model.aksin --verify
```

## 1. Pre-extract Clean SSD Snippets Once (~10 min)

Avoids live 720p/1080p MP4 decoding during training so the RTX 4060 stays pinned near 95–100% utilization. Reads [`docs/inpainter_dataset_manifest.json`](../docs/inpainter_dataset_manifest.json), skips native camera timestamp zones, and saves 7-frame `320×320` snippets (~5–6 GB total):

```bash
# Directly from Google Drive via rclone (fetches one clip at a time into /tmp, deletes it right after)
python3 train/extract_snippets.py \
  --rclone-remote gdrive: \
  --out ~/datasets/aks_snippets

# Or from an already-downloaded local folder
python3 train/extract_snippets.py \
  --source-dir ~/drive_mirror \
  --out ~/datasets/aks_snippets
```

Interrupted runs resume automatically at the last finished clip.

## 2. Train (~5 MB & ~10 MB FP16 Variants)

Training supervises **consecutive frame pairs (`t` and `t+1`)** with masked L1 + 4 px seam-ring L1 + Sobel luminance edge loss + **temporal continuity loss** (`--temporal-weight`, matching `(pred1 - pred0)` to true motion `(tgt1 - tgt0)` so static regions don't boil and moving scenes track smoothly):

```bash
# ~2.54M params (~5.08 MB FP16) — ~2–3h on RTX 4060
python3 train/train.py \
  --snippets ~/datasets/aks_snippets \
  --preset small \
  --compile \
  --epochs 80 \
  --batch-size 24 \
  --temporal-weight 3.0 \
  --run runs/small_5mb

# ~4.88M params (~9.76 MB FP16) — ~4–6h on RTX 4060
python3 train/train.py \
  --snippets ~/datasets/aks_snippets \
  --preset medium \
  --compile \
  --epochs 80 \
  --batch-size 16 \
  --temporal-weight 3.0 \
  --run runs/medium_10mb
```

Epoch metrics (`train_loss`, `val_loss`, `val_flicker`) are logged to `runs/<name>/metrics.json` and side-by-side still previews (`corrupted | mask | pred | target`) are saved every 5 epochs to `runs/<name>/samples/`.

## 3. Export Raw `.aksin` FP16 Weights

Exports EMA weights into the minimal `AKSIN001` raw binary format (JSON header + 16-byte-aligned flat FP16 tensors) for `aks`'s pure-Rust runner:

```bash
python3 train/export_weights.py \
  --ckpt runs/small_5mb/best.pt \
  --out runs/small_5mb/aks_inpainter_small.aksin \
  --verify
```

## 4. Watch Real Video Results & Iterate on Continuity

Never judge a video inpainter on still PNGs alone. After every run, run `train/infer_video.py` on blind holdout MP4s (works on both `.pt` checkpoints and exported `.aksin` FP16 weights):

```bash
python3 train/infer_video.py \
  --ckpt runs/small_5mb/best.pt \
  --video /path/to/holdout.mp4 --start 20 --duration 10 \
  --box 0.02,0.02,0.22,0.12 --mode translucent \
  --out runs/small_5mb/eval/clean.mp4 \
  --side-by-side runs/small_5mb/eval/compare.mp4 \
  --zoom-out runs/small_5mb/eval/zoom_compare.mp4 \
  --contact-strip runs/small_5mb/eval/strip.png \
  --metrics-json runs/small_5mb/eval/metrics.json
```

For temporary overlays like subtitles or **Like/Subscribe pop-ups**, add `--mode opaque --active-range 4.0-9.5`.

### Agent Watch-and-Iterate Checklist

Inspect `zoom_compare.mp4`, `compare.mp4`, `strip.png`, and `metrics.json` after each training run and iterate based on what the video actually shows:

- **Boiling / shimmer in motion (`flicker_ratio > 1.4`):** Increase `--temporal-weight` (e.g. `3.0` → `5.0`) or widen temporal stack (`--temporal-frames 7`).
- **Leftover translucent H.264 halos / chroma ghosts:** Fine-tune with `--real-h264` enabled so post-composite corruption uses real `libx264` 4:2:0 CRF 20–28 instead of fast JPEG approximation.
- **Visible box seam (`seam_ratio > 1.3`):** Tune `--feather` or widen the border ring loss in `train/train.py`.
- **Blurry/plastic texture inside large opaque boxes (subtitles, Like/Subscribe cards):** Compare `small` (~5 MB) vs. `medium` (~10 MB) on the same holdout clips and verify `train/corrupt.py` matches the real styles in `docs/inpainter_overlay_catalog.json`.

