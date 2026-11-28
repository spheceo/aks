"""Self-supervised trainer for aks's tiny temporal patch-inpainter.

Designed to keep an RTX 4060 (8 GB VRAM, bf16 + torch.compile) pinned near 95-100%
utilization by streaming pre-extracted 7-frame SSD snippets (`train/extract_snippets.py`).

Examples:
  # Train ~5 MB FP16 model
  python3 train/train.py --snippets ~/datasets/aks_snippets --preset small --compile --run runs/small_5mb

  # Train ~10 MB FP16 model
  python3 train/train.py --snippets ~/datasets/aks_snippets --preset medium --compile --run runs/medium_10mb

  # Fast 5-second environment sanity check (no dataset needed)
  python3 train/train.py --smoke-test --run /tmp/aks_smoke
"""

from __future__ import annotations

import argparse
import copy
import json
import math
import random
from pathlib import Path

import numpy as np
import torch
import torch.nn as nn
import torch.nn.functional as F
from PIL import Image
from torch.utils.data import DataLoader, Dataset, WeightedRandomSampler
from tqdm import tqdm

from corrupt import synthesize_pair, yuv_to_rgb_bt601
from model import PRESETS, TemporalPatchUNet, build_model, count_params


# Crop shapes matching logo boxes (128x128), subtitle bars (256x64), and Like/Subscribe cards (256x96)
CROP_SHAPES: list[tuple[int, int]] = [(128, 128), (64, 256), (96, 256)]


class SnippetDataset(Dataset):
    """Streams 7-frame SSD `.npy` snippets and yields consecutive (t, t+1) corrupted pairs."""

    def __init__(
        self,
        root: Path,
        records: list[dict],
        crop_hw: tuple[int, int] = (128, 128),
        temporal_frames: int = 5,
        real_h264: bool = False,
        augment: bool = True,
        seed: int = 42,
    ) -> None:
        self.root = root
        self.records = records
        self.crop_hw = crop_hw
        self.temporal_frames = temporal_frames
        self.real_h264 = real_h264
        self.augment = augment
        self.base_seed = seed

    def __len__(self) -> int:
        return len(self.records)

    def _crop_and_augment(self, clip: np.ndarray, rng: random.Random) -> np.ndarray:
        t, h, w, _ = clip.shape
        ch, cw = self.crop_hw

        # If snippet is smaller than requested crop on an axis (e.g. 480p safe zone), resize smoothly
        if h < ch or w < cw:
            scale = max(ch / h, cw / w)
            nh, nw = max(ch, int(math.ceil(h * scale))), max(cw, int(math.ceil(w * scale)))
            resized = np.empty((t, nh, nw, 3), dtype=np.uint8)
            for i in range(t):
                resized[i] = np.asarray(Image.fromarray(clip[i]).resize((nw, nh), Image.BILINEAR), dtype=np.uint8)
            clip = resized
            _, h, w, _ = clip.shape

        y0 = rng.randint(0, h - ch) if self.augment else (h - ch) // 2
        x0 = rng.randint(0, w - cw) if self.augment else (w - cw) // 2
        patch = clip[:, y0 : y0 + ch, x0 : x0 + cw, :]

        if self.augment:
            if rng.random() < 0.5:
                patch = patch[:, :, ::-1, :].copy()
            # Mild exposure/contrast jitter (covers dark night bodycam to bright daylight)
            if rng.random() < 0.5:
                gain = rng.uniform(0.85, 1.15)
                bias = rng.uniform(-12.0, 12.0)
                patch = np.clip(patch.astype(np.float32) * gain + bias, 0.0, 255.0).astype(np.uint8)

        return patch

    def __getitem__(self, idx: int) -> dict[str, torch.Tensor]:
        rec = self.records[idx]
        clip = np.load(self.root / rec["path"])  # (T_saved, H, W, 3) uint8
        rng = random.Random(self.base_seed + idx * 9973 + random.randint(0, 1_000_000)) if self.augment else random.Random(self.base_seed + idx)

        t_req = self.temporal_frames
        t_saved = clip.shape[0]
        if t_saved >= t_req + 1:
            start = rng.randint(0, t_saved - (t_req + 1)) if self.augment else 0
            window = clip[start : start + t_req + 1]
        else:
            pad = t_req + 1 - t_saved
            window = np.concatenate([clip, np.repeat(clip[-1:], pad, axis=0)], axis=0)

        window = self._crop_and_augment(window, rng)
        inp0, tgt0, mask0, inp1, tgt1, mask1 = synthesize_pair(
            window, rng, temporal_frames=t_req, real_h264=self.real_h264
        )
        return {
            "input0": torch.from_numpy(inp0),
            "target0": torch.from_numpy(tgt0),
            "mask0": torch.from_numpy(mask0),
            "input1": torch.from_numpy(inp1),
            "target1": torch.from_numpy(tgt1),
            "mask1": torch.from_numpy(mask1),
        }


class SyntheticSmokeDataset(Dataset):
    """In-memory synthetic dataset for quick `--smoke-test` checks without Drive clips."""

    def __init__(self, count: int = 16, crop_hw: tuple[int, int] = (128, 128), temporal_frames: int = 5) -> None:
        self.count = count
        self.crop_hw = crop_hw
        self.temporal_frames = temporal_frames

    def __len__(self) -> int:
        return self.count

    def __getitem__(self, idx: int) -> dict[str, torch.Tensor]:
        rng = random.Random(1000 + idx)
        h, w = self.crop_hw
        yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
        frames = np.empty((self.temporal_frames + 1, h, w, 3), dtype=np.uint8)
        for t in range(self.temporal_frames + 1):
            r = ((xx + t * 3) / w * 220 + 20) % 255
            g = ((yy + t * 2) / h * 200 + 30) % 255
            b = (((xx + yy) * 0.5 + t * 4) / (w + h) * 240) % 255
            frames[t] = np.stack([r, g, b], axis=-1).astype(np.uint8)
        inp0, tgt0, mask0, inp1, tgt1, mask1 = synthesize_pair(
            frames, rng, temporal_frames=self.temporal_frames, real_h264=False
        )
        return {
            "input0": torch.from_numpy(inp0),
            "target0": torch.from_numpy(tgt0),
            "mask0": torch.from_numpy(mask0),
            "input1": torch.from_numpy(inp1),
            "target1": torch.from_numpy(tgt1),
            "mask1": torch.from_numpy(mask1),
        }


def sobel_grad_l1(pred_y: torch.Tensor, target_y: torch.Tensor, mask: torch.Tensor) -> torch.Tensor:
    """L1 difference of horizontal & vertical luminance gradients inside the mask for crisp edges."""
    kx = torch.tensor([[-1.0, 0.0, 1.0], [-2.0, 0.0, 2.0], [-1.0, 0.0, 1.0]], device=pred_y.device, dtype=pred_y.dtype).view(1, 1, 3, 3)
    ky = kx.transpose(2, 3)
    px, py = F.conv2d(pred_y, kx, padding=1), F.conv2d(pred_y, ky, padding=1)
    tx, ty = F.conv2d(target_y, kx, padding=1), F.conv2d(target_y, ky, padding=1)
    denom = mask.sum().clamp_min(1.0)
    return ((px - tx).abs() * mask + (py - ty).abs() * mask).sum() / denom


def compute_spatial_loss(pred: torch.Tensor, target: torch.Tensor, mask: torch.Tensor) -> torch.Tensor:
    """Masked L1 + dilated border-seam L1 + Sobel luminance edge sharpness."""
    diff = (pred - target).abs()

    # Interior pixel accuracy (normalized by masked area)
    mask_area = mask.sum().clamp_min(1.0) * 3.0
    l1_hole = (diff * mask).sum() / mask_area

    # 4-pixel seam ring immediately around the mask for invisible blending
    dilated = F.max_pool2d(mask, kernel_size=9, stride=1, padding=4)
    ring = (dilated - mask).clamp_min(0.0)
    ring_area = ring.sum().clamp_min(1.0) * 3.0
    l1_ring = (diff * ring).sum() / ring_area

    # Edge sharpness on Y plane inside mask
    l1_edge = sobel_grad_l1(pred[:, :1], target[:, :1], dilated)

    return 6.0 * l1_hole + 2.0 * l1_ring + 1.5 * l1_edge


def compute_temporal_loss(
    pred0: torch.Tensor,
    pred1: torch.Tensor,
    tgt0: torch.Tensor,
    tgt1: torch.Tensor,
    mask0: torch.Tensor,
    mask1: torch.Tensor,
) -> torch.Tensor:
    """Match predicted frame-to-frame motion (pred1 - pred0) to true motion (tgt1 - tgt0).

    Directly penalizes boiling/flicker on static regions (where tgt1 - tgt0 ≈ 0) while
    preserving natural camera/hand motion when the scene moves behind the overlay.
    """
    union = torch.maximum(mask0, mask1)
    dilated = F.max_pool2d(union, kernel_size=5, stride=1, padding=2)
    motion_err = ((pred1 - pred0) - (tgt1 - tgt0)).abs()
    denom = dilated.sum().clamp_min(1.0) * 3.0
    return (motion_err * dilated).sum() / denom


@torch.no_grad()
def save_preview(model: nn.Module, batch: dict[str, torch.Tensor], out_path: Path, device: torch.device) -> None:
    """Save a visual strip: [corrupted center | mask | predicted clean | ground truth]."""
    model.eval()
    inp = batch["input0"][:4].to(device)
    tgt = batch["target0"][:4].to(device)
    mask = batch["mask0"][:4].to(device)
    pred = model(inp)

    center_off = (model.temporal_frames // 2) * 3
    corrupted = inp[:, center_off : center_off + 3]

    rows = []
    for i in range(inp.shape[0]):
        c_rgb = yuv_to_rgb_bt601(corrupted[i].permute(1, 2, 0).cpu().numpy())
        p_rgb = yuv_to_rgb_bt601(pred[i].permute(1, 2, 0).cpu().numpy())
        t_rgb = yuv_to_rgb_bt601(tgt[i].permute(1, 2, 0).cpu().numpy())
        m_rgb = np.repeat(mask[i].permute(1, 2, 0).cpu().numpy(), 3, axis=-1)
        row = np.concatenate([c_rgb, m_rgb, p_rgb, t_rgb], axis=1)
        rows.append(row)

    grid = (np.clip(np.concatenate(rows, axis=0), 0.0, 1.0) * 255.0).astype(np.uint8)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray(grid, mode="RGB").save(out_path)


def split_by_case(records: list[dict], val_ratio: float = 0.12, seed: int = 42) -> tuple[list[dict], list[dict]]:
    """Split train/val by `case_folder` so clips from the same case never leak across splits."""
    cases = sorted({r["case_folder"] for r in records})
    rng = random.Random(seed)
    rng.shuffle(cases)
    n_val = max(1, int(round(len(cases) * val_ratio)))
    val_cases = set(cases[:n_val])
    train_recs = [r for r in records if r["case_folder"] not in val_cases]
    val_recs = [r for r in records if r["case_folder"] in val_cases]
    return train_recs, val_recs


def make_domain_sampler(records: list[dict], bodycam_weight: float = 0.65) -> WeightedRandomSampler:
    """Balance sampling at ~65% bodycam / ~35% dashcam + rear-cabin + interrogation."""
    n_body = sum(1 for r in records if r.get("domain") == "bodycam")
    n_other = max(1, len(records) - n_body)
    w_body = bodycam_weight / max(1, n_body)
    w_other = (1.0 - bodycam_weight) / n_other
    weights = [w_body if r.get("domain") == "bodycam" else w_other for r in records]
    return WeightedRandomSampler(weights, num_samples=len(records), replacement=True)


@torch.no_grad()
def update_ema(ema: nn.Module, model: nn.Module, decay: float = 0.995) -> None:
    for p_ema, p in zip(ema.parameters(), model.parameters()):
        p_ema.lerp_(p, 1.0 - decay)


def main() -> None:
    ap = argparse.ArgumentParser(description="Train aks temporal patch-inpainter")
    ap.add_argument("--snippets", type=Path, default=None, help="Directory created by extract_snippets.py")
    ap.add_argument("--preset", choices=list(PRESETS), default="small")
    ap.add_argument("--temporal-frames", type=int, default=5)
    ap.add_argument("--crop", choices=["128x128", "256x64", "256x96"], default="128x128")
    ap.add_argument("--epochs", type=int, default=80)
    ap.add_argument("--batch-size", type=int, default=24)
    ap.add_argument("--lr", type=float, default=3e-4)
    ap.add_argument("--temporal-weight", type=float, default=3.0, help="Weight on consecutive-frame continuity loss")
    ap.add_argument("--workers", type=int, default=6)
    ap.add_argument("--real-h264", action="store_true", help="Use real ffmpeg libx264 4:2:0 CRF 20-28 corruption")
    ap.add_argument("--compile", action="store_true", help="Enable torch.compile (best on Linux/WSL2 CUDA)")
    ap.add_argument("--run", type=Path, default=Path("runs/small_5mb"))
    ap.add_argument("--smoke-test", action="store_true", help="Run a 2-step synthetic smoke test on any device")
    args = ap.parse_args()

    w_str, h_str = args.crop.split("x")
    crop_hw = (int(h_str), int(w_str))

    device = torch.device("cuda" if torch.cuda.is_available() else ("mps" if torch.backends.mps.is_available() else "cpu"))
    use_bf16 = device.type == "cuda" and torch.cuda.is_bf16_supported()
    print(f"Device: {device} | bf16: {use_bf16} | preset: {args.preset} | temporal_weight: {args.temporal_weight}")

    base_model = build_model(args.preset, temporal_frames=args.temporal_frames).to(device)
    n_params = count_params(base_model)
    print(f"Model params: {n_params:,} ({n_params * 2 / 1e6:.2f} MB FP16)")

    ema_model = copy.deepcopy(base_model).eval()
    train_model: nn.Module = torch.compile(base_model) if (args.compile and device.type == "cuda") else base_model

    if args.smoke_test:
        train_ds: Dataset = SyntheticSmokeDataset(count=8, crop_hw=crop_hw, temporal_frames=args.temporal_frames)
        val_ds: Dataset = SyntheticSmokeDataset(count=4, crop_hw=crop_hw, temporal_frames=args.temporal_frames)
        train_loader = DataLoader(train_ds, batch_size=4, shuffle=True, num_workers=0)
        val_loader = DataLoader(val_ds, batch_size=4, shuffle=False, num_workers=0)
        args.epochs = 1
    else:
        if args.snippets is None:
            ap.error("--snippets is required unless --smoke-test is set")
        records = json.loads((args.snippets / "index.json").read_text())
        train_recs, val_recs = split_by_case(records)
        print(f"Snippets: {len(train_recs)} train / {len(val_recs)} val")
        train_ds = SnippetDataset(args.snippets, train_recs, crop_hw=crop_hw, temporal_frames=args.temporal_frames, real_h264=args.real_h264, augment=True)
        val_ds = SnippetDataset(args.snippets, val_recs, crop_hw=crop_hw, temporal_frames=args.temporal_frames, real_h264=False, augment=False)
        sampler = make_domain_sampler(train_recs, bodycam_weight=0.65)
        pin = device.type == "cuda"
        train_loader = DataLoader(train_ds, batch_size=args.batch_size, sampler=sampler, num_workers=args.workers, pin_memory=pin, persistent_workers=args.workers > 0)
        val_loader = DataLoader(val_ds, batch_size=args.batch_size, shuffle=False, num_workers=max(1, args.workers // 2), pin_memory=pin)

    opt = torch.optim.AdamW(base_model.parameters(), lr=args.lr, weight_decay=1e-4)
    sched = torch.optim.lr_scheduler.CosineAnnealingLR(opt, T_max=max(1, args.epochs), eta_min=args.lr * 0.05)

    args.run.mkdir(parents=True, exist_ok=True)
    best_val = float("inf")
    history: list[dict] = []

    for epoch in range(1, args.epochs + 1):
        train_model.train()
        running_loss = 0.0
        running_temp = 0.0
        for batch in tqdm(train_loader, desc=f"Epoch {epoch}/{args.epochs}", leave=False):
            inp0 = batch["input0"].to(device, non_blocking=True)
            tgt0 = batch["target0"].to(device, non_blocking=True)
            mask0 = batch["mask0"].to(device, non_blocking=True)
            inp1 = batch["input1"].to(device, non_blocking=True)
            tgt1 = batch["target1"].to(device, non_blocking=True)
            mask1 = batch["mask1"].to(device, non_blocking=True)

            opt.zero_grad(set_to_none=True)
            with torch.amp.autocast(device_type=device.type, dtype=torch.bfloat16, enabled=use_bf16):
                preds = train_model(torch.cat([inp0, inp1], dim=0))
                pred0, pred1 = preds.chunk(2, dim=0)
                spatial = 0.5 * (
                    compute_spatial_loss(pred0, tgt0, mask0) + compute_spatial_loss(pred1, tgt1, mask1)
                )
                temporal = compute_temporal_loss(pred0, pred1, tgt0, tgt1, mask0, mask1)
                loss = spatial + args.temporal_weight * temporal
            loss.backward()
            torch.nn.utils.clip_grad_norm_(base_model.parameters(), 1.0)
            opt.step()
            update_ema(ema_model, base_model, decay=0.995)
            running_loss += float(loss.item())
            running_temp += float(temporal.item())

        sched.step()
        train_loss = running_loss / max(1, len(train_loader))
        train_temp = running_temp / max(1, len(train_loader))

        # Validation on EMA weights (tracks both total loss and temporal flicker error)
        ema_model.eval()
        val_sum = 0.0
        val_temp_sum = 0.0
        sample_batch = None
        with torch.no_grad():
            for batch in val_loader:
                if sample_batch is None:
                    sample_batch = batch
                inp0 = batch["input0"].to(device, non_blocking=True)
                tgt0 = batch["target0"].to(device, non_blocking=True)
                mask0 = batch["mask0"].to(device, non_blocking=True)
                inp1 = batch["input1"].to(device, non_blocking=True)
                tgt1 = batch["target1"].to(device, non_blocking=True)
                mask1 = batch["mask1"].to(device, non_blocking=True)
                with torch.amp.autocast(device_type=device.type, dtype=torch.bfloat16, enabled=use_bf16):
                    preds = ema_model(torch.cat([inp0, inp1], dim=0))
                    pred0, pred1 = preds.chunk(2, dim=0)
                    spatial = 0.5 * (
                        compute_spatial_loss(pred0, tgt0, mask0) + compute_spatial_loss(pred1, tgt1, mask1)
                    )
                    temporal = compute_temporal_loss(pred0, pred1, tgt0, tgt1, mask0, mask1)
                    val_sum += float((spatial + args.temporal_weight * temporal).item())
                    val_temp_sum += float(temporal.item())

        val_loss = val_sum / max(1, len(val_loader))
        val_flicker = val_temp_sum / max(1, len(val_loader))
        lr_now = sched.get_last_lr()[0]
        print(
            f"epoch {epoch:03d} | train={train_loss:.4f} (temp={train_temp:.4f}) "
            f"| val={val_loss:.4f} (flicker={val_flicker:.4f}) | lr={lr_now:.2e}"
        )

        history.append({
            "epoch": epoch,
            "train_loss": train_loss,
            "train_temp": train_temp,
            "val_loss": val_loss,
            "val_flicker": val_flicker,
            "lr": lr_now,
        })
        (args.run / "metrics.json").write_text(json.dumps(history, indent=2))

        ckpt = {
            "preset": args.preset,
            "channels": list(base_model.channels),
            "temporal_frames": args.temporal_frames,
            "epoch": epoch,
            "val_loss": val_loss,
            "val_flicker": val_flicker,
            "model": base_model.state_dict(),
            "ema": ema_model.state_dict(),
        }
        torch.save(ckpt, args.run / "latest.pt")
        if val_loss < best_val:
            best_val = val_loss
            torch.save(ckpt, args.run / "best.pt")

        if sample_batch is not None and (epoch == 1 or epoch % 5 == 0 or epoch == args.epochs):
            save_preview(ema_model, sample_batch, args.run / "samples" / f"epoch_{epoch:03d}.png", device)

    print(f"Finished. Best val loss: {best_val:.4f} -> {args.run / 'best.pt'}")


if __name__ == "__main__":
    main()
