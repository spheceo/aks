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

```bash
# ~2.5M params (~5.0 MB FP16) — ~2–3h on RTX 4060
python3 train/train.py \
  --snippets ~/datasets/aks_snippets \
  --preset small \
  --compile \
  --epochs 80 \
  --batch-size 32 \
  --run runs/small_5mb

# ~4.8M params (~9.6 MB FP16) — ~4–6h on RTX 4060
python3 train/train.py \
  --snippets ~/datasets/aks_snippets \
  --preset medium \
  --compile \
  --epochs 80 \
  --batch-size 24 \
  --run runs/medium_10mb
```

Visual side-by-side strips (`corrupted | mask | pred | target`) are written every 5 epochs to `runs/<name>/samples/`.

## 3. Export Raw `.aksin` FP16 Weights

Exports EMA weights into the minimal `AKSIN001` raw binary format (JSON header + 16-byte-aligned flat FP16 tensors) for `aks`'s pure-Rust runner:

```bash
python3 train/export_weights.py \
  --ckpt runs/small_5mb/best.pt \
  --out runs/small_5mb/aks_inpainter_small.aksin \
  --verify
```
