"""Export a trained PyTorch checkpoint to aks's minimal raw `.aksin` FP16 weight file.

Binary format (`AKSIN001`):
  - Bytes 0..8:   ASCII magic `b"AKSIN001"`
  - Bytes 8..12:  Header JSON byte length (uint32 little-endian)
  - Bytes 12..:   UTF-8 JSON metadata with architecture fields + ordered tensor descriptors
                  (`name`, `shape`, `dtype`, `offset`, `nbytes`), padded to 16-byte alignment
  - Payload:      Contiguous little-endian FP16 (or FP32) tensor buffers, each 16-byte aligned

Usage:
  python3 train/export_weights.py --ckpt runs/small_5mb/best.pt --out runs/small_5mb/aks_inpainter_small.aksin --verify
"""

from __future__ import annotations

import argparse
import json
import struct
from pathlib import Path

import numpy as np
import torch

from model import TemporalPatchUNet


MAGIC = b"AKSIN001"
ALIGN = 16


def _pad(n: int) -> int:
    return (ALIGN - (n % ALIGN)) % ALIGN


def export_aksin(ckpt_path: Path, out_path: Path, dtype: str = "f16", use_ema: bool = True) -> Path:
    ckpt = torch.load(ckpt_path, map_location="cpu", weights_only=False)
    state = ckpt["ema"] if (use_ema and "ema" in ckpt) else ckpt["model"]

    np_dtype = np.float16 if dtype == "f16" else np.float32
    tensors_meta: list[dict] = []
    payload = bytearray()

    for name, tensor in state.items():
        arr = np.ascontiguousarray(tensor.detach().cpu().numpy().astype(np_dtype))
        raw = arr.tobytes()
        offset = len(payload)
        payload.extend(raw)
        payload.extend(b"\x00" * _pad(len(payload)))
        tensors_meta.append({
            "name": name,
            "shape": list(arr.shape),
            "dtype": dtype,
            "offset": offset,
            "nbytes": len(raw),
        })

    header_obj = {
        "format": "aksin",
        "version": 1,
        "preset": ckpt.get("preset", "custom"),
        "channels": list(ckpt["channels"]),
        "temporal_frames": int(ckpt["temporal_frames"]),
        "color_space": "bt601_yuv_0_1",
        "dtype": dtype,
        "tensors": tensors_meta,
    }
    header_bytes = json.dumps(header_obj, separators=(",", ":")).encode("utf-8")
    header_pad = _pad(len(MAGIC) + 4 + len(header_bytes))

    out_path.parent.mkdir(parents=True, exist_ok=True)
    with out_path.open("wb") as f:
        f.write(MAGIC)
        f.write(struct.pack("<I", len(header_bytes) + header_pad))
        f.write(header_bytes)
        f.write(b" " * header_pad)
        f.write(payload)

    size_mb = out_path.stat().st_size / 1e6
    print(f"Exported {out_path} ({len(tensors_meta)} tensors, {dtype}, {size_mb:.2f} MB)")
    return out_path


def load_aksin(path: Path) -> tuple[dict, dict[str, torch.Tensor]]:
    raw = path.read_bytes()
    assert raw[:8] == MAGIC, f"bad magic: {raw[:8]!r}"
    header_len = struct.unpack("<I", raw[8:12])[0]
    header = json.loads(raw[12 : 12 + header_len].decode("utf-8"))
    data_start = 12 + header_len

    state: dict[str, torch.Tensor] = {}
    for t in header["tensors"]:
        np_dt = np.float16 if t["dtype"] == "f16" else np.float32
        s = data_start + t["offset"]
        arr = np.frombuffer(raw[s : s + t["nbytes"]], dtype=np_dt).reshape(t["shape"]).copy()
        state[t["name"]] = torch.from_numpy(arr.astype(np.float32))
    return header, state


@torch.no_grad()
def verify_roundtrip(ckpt_path: Path, aksin_path: Path, use_ema: bool = True) -> None:
    ckpt = torch.load(ckpt_path, map_location="cpu", weights_only=False)
    ref = TemporalPatchUNet(temporal_frames=int(ckpt["temporal_frames"]), channels=tuple(ckpt["channels"]))
    ref.load_state_dict(ckpt["ema"] if (use_ema and "ema" in ckpt) else ckpt["model"])
    ref.eval()

    header, state = load_aksin(aksin_path)
    reloaded = TemporalPatchUNet(temporal_frames=header["temporal_frames"], channels=tuple(header["channels"]))
    reloaded.load_state_dict(state)
    reloaded.eval()

    torch.manual_seed(0)
    x = torch.rand(1, ref.in_channels, 128, 128)
    y_ref = ref(x)
    y_new = reloaded(x)
    max_err = float((y_ref - y_new).abs().max().item())
    mean_err = float((y_ref - y_new).abs().mean().item())
    print(f"Round-trip check: max_abs_diff={max_err:.6f}, mean_abs_diff={mean_err:.6f}")


def main() -> None:
    ap = argparse.ArgumentParser(description="Export PyTorch checkpoint to raw .aksin weights")
    ap.add_argument("--ckpt", type=Path, required=True)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--dtype", choices=["f16", "f32"], default="f16")
    ap.add_argument("--no-ema", action="store_true")
    ap.add_argument("--verify", action="store_true")
    args = ap.parse_args()

    export_aksin(args.ckpt, args.out, dtype=args.dtype, use_ema=not args.no_ema)
    if args.verify:
        verify_roundtrip(args.ckpt, args.out, use_ema=not args.no_ema)


if __name__ == "__main__":
    main()
