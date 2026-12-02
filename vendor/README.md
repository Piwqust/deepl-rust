# Vendored crates

## gpui-pre-windows 0.3.15

GPUI's Windows backend from crates.io (Apache-2.0, `LICENSE-APACHE`), used through
`[patch.crates-io]` in the workspace `Cargo.toml`.

**Changed:** `src/directx_devices.rs`, function `get_adapter`. With the environment variable
`GPUI_RENDERER=software` the backend creates its Direct3D 11 device on WARP, Windows' own software
rasteriser, instead of the first hardware adapter. Nothing else is changed.

Why: the graphics driver of a discrete GPU (NVIDIA's in our measurements) loads well over 100 MB of
its own into every process that opens a device. For a translator's windows WARP is fast enough, and
measured on the same PC it starts the windows about three times faster and halves the memory
(see `docs/PERFORMANCE.md`). DeepL Rust sets the variable from its settings before GPUI starts;
Settings → Appearance → Window rendering → Graphics card (GPU) switches back to the hardware adapter.

To update: copy the new release of the crate here, apply the same change, bump nothing else.
