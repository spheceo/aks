# Patch Inpainter Design Brief

High-level design notes for `aks`'s optional neural patch-inpainter. Kept intentionally lean so an implementation can tune exact architecture details while staying true to our constraints.

## 1. Role in `aks`

`aks` is **pure-math first**. Analytic removal and temporal frame-borrowing handle translucent watermarks, static backgrounds, and the majority of frames at 10–30× real time.

This model is strictly a **local fallback & cleanup stage** for the hard cases where pure math either glitches in motion or leaves visible ghosts:
- **Opaque overlays, bodycam subtitles & Like/Subscribe pop-ups:** Thick opaque logos/icons, `OFFICER N` / `CAM N` banners, burned-in subtitles, and temporary 3–8 s animated Like/Subscribe CTA cards/pills (white/red/dark rounded boxes with thumbs-up/bell icons + text + drop shadow) over moving hands or shaky camera motion (where classical per-frame patch-fill like Criminisi boils/jitters like a glitch effect).
- **Stubborn translucent watermarks & residual ghosts:** Semi-transparent logos (static or moving, e.g. `BODYCAMTUBE`, `ARRESTFLIX`) where H.264 compression, 4:2:0 chroma blur, or mixed semi-opaque/opaque icons leave visible ghosts after analytic un-blending.

Never run the model on full frames, and never run it where pure math already produces a clean, flicker-free fill (e.g. static interrogation backgrounds).

## 2. Core Design Choices

- **Crop-only:** Run exclusively on tight, padded bounding-box crops around the overlay (e.g. ~128×128 for logos, ~256×64 for subtitle/text bands, ~256×96 for Like/Subscribe CTA cards). Blend only inside the mask so surrounding pixels stay untouched.
- **Dual-task via the same tiny network:** Support both (1) **opaque hole fill** (masked pixels zeroed/replaced) and (2) **translucent watermark / residual-ghost stripping** (raw crop + mask, optionally paired with our pure-math un-blended crop as a hint channel so the model only has to erase leftover H.264 ghosts, sub-pixel moving-logo emboss edges, and opaque sub-icons).
- **Tiny & CPU-first (~2.5–5M params, ~5–10 MB FP16 / ~2.5–5 MB INT8):** Sweet spot for capacity across bodycam, dashcam, rear-cabin, and interrogation footage while staying fast across parallel CPU worker threads on Apple Silicon laptops and 8-vCPU Ubuntu cloud VMs (`boat.dev` `large`). Train both ~5 MB and ~10 MB variants and compare on blind holdouts before freezing weights. No GPU requirement at inference, no heavy diffusion or large ViT models.
- **Temporally stable:** Single-frame inpainting flickers on video. Feed a short temporal stack (e.g. 5–7 adjacent frames `t-2..t+2` + mask, or previous cleaned crop) so consecutive frames hold steady instead of shimmering.
- **Minimal, boring op set:** Stick to a tiny CNN / U-Net style graph using only a handful of standard ops (`Conv2d` / depthwise-separable conv, `ReLU`/`SiLU`, `Upsample`, `Concat`, `Add`). Avoid exotic ops or heavy attention blocks so our pure-Rust runner stays ~300 lines of readable code.
- **NV12-friendly:** `aks-core` works natively on `Y` + `UV` planes (`Frame`). Operate directly on YUV crops (or convert only the tiny crop) to avoid full-frame color conversions.

## 3. Training Strategy (Self-Supervised)

- **Train in PyTorch on Linux (native Ubuntu preferred, or WSL2 with data on `~/`, not `/mnt/c`)** on a single consumer GPU (e.g. RTX 4060 8 GB VRAM with `bf16` autocast + `torch.compile` — ~2–6 hours per run depending on 5 MB vs. 10 MB width).
- **Pre-extract short clip snippets onto SSD once (critical GPU-utilization trick):** Do **not** decode full 720p/1080p MP4s live during training, or the GPU will sit idle waiting on `ffmpeg`. Pre-extract short 5–7 frame clip snippets from our curated clean Drive clips onto local SSD once (~10 min), then stream crops with parallel DataLoader workers so the RTX 4060 stays pinned near 95–100% utilization for the whole run.
- **Zero manual labeling & curated manifests:** Sample clean clips across our real footage domains — **bodycam** (daylight, ultra-dark night/strobes, indoor, close-up moving hands, shaky motion), **dashcam**, **rear-cabin patrol car cams**, and **interrogation rooms** — including heavily compressed / low-res clips (480p–1080p), weighted ~65% bodycam / ~35% dashcam + rear-cabin + interrogation. Always exclude native timestamp zones (`top-right`, `top-strip`, `bottom-strip`) when cropping.
  - Clean training clips: [`inpainter_dataset_manifest.md`](inpainter_dataset_manifest.md) / [`inpainter_dataset_manifest.json`](inpainter_dataset_manifest.json) (45 verified clean Drive clips, 4.52 hours across 8 categories).
  - Real overlay styles & blind evaluation holdouts: [`inpainter_overlay_catalog.md`](inpainter_overlay_catalog.md) / [`inpainter_overlay_catalog.json`](inpainter_overlay_catalog.json) (60 channels across 2,131 Trello YouTube links, archetypes `A1`–`F`) and [`inpainter_holdout_manifest.md`](inpainter_holdout_manifest.md) / [`inpainter_holdout_manifest.json`](inpainter_holdout_manifest.json) (16 unseen YouTube clips, 12.25 min across 16 channels including 3 clean negative controls).
- **Dual synthetic corruption (+ real H.264 compression):**
  1. *Opaque masks:* Cut out realistic subtitle bars, outlined-text shapes, banner boxes, corner icon blobs, and larger rounded Like/Subscribe CTA cards/pills (with soft drop shadows/padding) matching `aks` masks.
  2. *Translucent overlays & ghosts:* Composite realistic semi-transparent text/logos/icons (10%–70% opacity, sRGB-blended, plus partially-inverted ghosts) so the model learns to strip stubborn watermarks cleanly.
  3. *Post-composite compression:* Run real H.264 4:2:0 (CRF 20–28) compression (or realistic 4:2:0 subsampling + block/ringing simulation) **after** compositing overlays so the model learns to erase real YouTube/bodycam chroma bleed and mosquito-noise halos, not just razor-sharp synthetic edges.
  In all cases, the untouched original crop is the ground truth.
- **Loss priorities:**
  - Pixel accuracy (L1) inside and along the mask border for seamless blending.
  - Edge/perceptual sharpness so fills don't look smeared or plastic.
  - Multi-frame temporal consistency on short crop sequences so fills don't boil during motion.

## 4. Runtime & Packaging Philosophy

- **Pure-Rust runner first:** Export trained PyTorch weights into a minimal raw weight file (header + flat FP16/INT8 tensors) and execute the forward pass in our own small pure-Rust runner (e.g. SIMD matrix multiply via `gemm`).
  - Preserves `aks`'s single self-contained binary and zero-C++ dependency ergonomics (`cargo add aks` / `cargo install aks` works offline with no `.dylib`/`.so` bundling).
  - Zero hidden internal thread pools (won't fight `aks`'s frame-level worker threads), instant startup, and reusable per-thread scratch buffers.
- **Swappable behind a trait:** Keep inference behind a tiny internal trait (e.g. `Inpainter::fill(crop, mask, ...)`) so an optional ONNX Runtime backend behind a Cargo feature flag can be added later *only* if high-volume cloud runs prove the extra ~1.5–2× speed meaningfully cuts compute cost.

## 5. Non-Goals

- **No detection:** Finding overlays stays in `aks-core` + platform OCR.
- **No generative hallucination / diffusion:** Output must be fast, deterministic, and visually unobtrusive at video playback speed.
- **No full-frame processing:** Always crop to the mask plus minimal surrounding context.
