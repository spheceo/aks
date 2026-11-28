"""Tiny temporal patch-inpainter U-Net designed for a ~300-line pure-Rust runner.

Allowed ops only:
- Conv2d (3x3 and 1x1, with bias — no BatchNorm/GroupNorm)
- SiLU
- Nearest-neighbor 2x Upsample
- Concat and residual Add

Input contract (native YUV [0, 1] matching aks-core::Frame NV12 planes):
- T * 3 channels: temporal stack [t-2, t-1, t, t+1, t+2] in BT.601 YUV
- 1 channel: mask M in [0, 1] (1 inside overlay region)
- 1 channel: task_opaque in [0, 1] (1 inside mask for opaque hole-fill, 0 for translucent/ghost cleanup)
Total in_channels = T * 3 + 2 (17 for T=5).

Output:
- 3 channels: cleaned center frame t in YUV [0, 1], blended outside the mask with frame t.
"""

from __future__ import annotations

import torch
import torch.nn as nn
import torch.nn.functional as F


PRESETS: dict[str, tuple[int, int, int, int]] = {
    # 2,541,363 params -> 5.08 MB FP16 / 2.54 MB INT8
    "small": (32, 64, 128, 176),
    # 4,882,027 params -> 9.76 MB FP16 / 4.88 MB INT8
    "medium": (48, 96, 168, 248),
}


class ResBlock(nn.Module):
    """Two 3x3 convs with SiLU and an optional 1x1 projection skip."""

    def __init__(self, in_ch: int, out_ch: int) -> None:
        super().__init__()
        self.conv1 = nn.Conv2d(in_ch, out_ch, kernel_size=3, padding=1, bias=True)
        self.conv2 = nn.Conv2d(out_ch, out_ch, kernel_size=3, padding=1, bias=True)
        self.skip = nn.Conv2d(in_ch, out_ch, kernel_size=1, bias=True) if in_ch != out_ch else None

    def forward(self, x: torch.Tensor) -> torch.Tensor:
        h = F.silu(self.conv1(x))
        h = self.conv2(h)
        s = self.skip(x) if self.skip is not None else x
        return F.silu(h + s)


class TemporalPatchUNet(nn.Module):
    """3-level encoder-decoder U-Net operating on arbitrary (H, W) divisible by 8."""

    def __init__(
        self,
        temporal_frames: int = 5,
        channels: tuple[int, int, int, int] = PRESETS["small"],
    ) -> None:
        super().__init__()
        if temporal_frames % 2 != 1 or temporal_frames < 1:
            raise ValueError(f"temporal_frames must be odd and >= 1, got {temporal_frames}")
        self.temporal_frames = temporal_frames
        self.channels = tuple(channels)
        self.in_channels = temporal_frames * 3 + 2
        self.center_offset = (temporal_frames // 2) * 3

        c0, c1, c2, c3 = self.channels

        # Encoder (downsample via stride-2 3x3 convs: no pooling ops needed)
        self.stem = nn.Conv2d(self.in_channels, c0, kernel_size=3, padding=1, bias=True)
        self.enc0 = ResBlock(c0, c0)

        self.down1 = nn.Conv2d(c0, c1, kernel_size=3, stride=2, padding=1, bias=True)
        self.enc1 = ResBlock(c1, c1)

        self.down2 = nn.Conv2d(c1, c2, kernel_size=3, stride=2, padding=1, bias=True)
        self.enc2 = ResBlock(c2, c2)

        self.down3 = nn.Conv2d(c2, c3, kernel_size=3, stride=2, padding=1, bias=True)
        self.mid1 = ResBlock(c3, c3)
        self.mid2 = ResBlock(c3, c3)

        # Decoder (nearest 2x upsample + skip concat + ResBlock)
        self.dec2 = ResBlock(c3 + c2, c2)
        self.dec1 = ResBlock(c2 + c1, c1)
        self.dec0 = ResBlock(c1 + c0, c0)

        self.head = nn.Conv2d(c0, 3, kernel_size=3, padding=1, bias=True)

    def forward(self, x: torch.Tensor) -> torch.Tensor:
        """Predict cleaned YUV center frame, composited inside the input mask."""
        center_yuv = x[:, self.center_offset : self.center_offset + 3]
        mask = x[:, -2:-1]

        e0 = self.enc0(F.silu(self.stem(x)))
        e1 = self.enc1(F.silu(self.down1(e0)))
        e2 = self.enc2(F.silu(self.down2(e1)))

        m = self.mid2(self.mid1(F.silu(self.down3(e2))))

        d2 = self.dec2(torch.cat([F.interpolate(m, scale_factor=2, mode="nearest"), e2], dim=1))
        d1 = self.dec1(torch.cat([F.interpolate(d2, scale_factor=2, mode="nearest"), e1], dim=1))
        d0 = self.dec0(torch.cat([F.interpolate(d1, scale_factor=2, mode="nearest"), e0], dim=1))

        # Predict residual over center frame (clamped to valid [0, 1] YUV range)
        pred = torch.clamp(center_yuv + self.head(d0), 0.0, 1.0)
        return center_yuv * (1.0 - mask) + pred * mask


def build_model(preset: str = "small", temporal_frames: int = 5) -> TemporalPatchUNet:
    if preset not in PRESETS:
        raise ValueError(f"unknown preset '{preset}', expected one of {list(PRESETS)}")
    return TemporalPatchUNet(temporal_frames=temporal_frames, channels=PRESETS[preset])


def count_params(model: nn.Module) -> int:
    return sum(p.numel() for p in model.parameters())


if __name__ == "__main__":
    for name in PRESETS:
        m = build_model(name)
        n = count_params(m)
        x = torch.zeros(1, m.in_channels, 128, 128)
        y = m(x)
        print(f"{name:6s}: {n:>9,d} params | FP16={n * 2 / 1e6:.2f} MB | INT8={n / 1e6:.2f} MB | out={tuple(y.shape)}")
