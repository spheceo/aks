# aks

Fast pure-math logo, subtitle, and text removal engine for video.

## CLI

```sh
aks detect clip.mp4
aks remove clip.mp4
aks remove clip.mp4 --only logo1 -o clean.mp4
```

## Library

```rust
let found = aks::detect("clip.mp4")?;
let stats = aks::remove("clip.mp4", "clean.mp4", aks::RemoveOptions::default())?;
```
