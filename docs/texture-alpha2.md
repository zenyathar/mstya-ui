# Nordic Soul / 0.0.5-alpha.2 — Built-in atlas

Base: e56b7a7a4323803f934dbdf197bf267898e1fdd1 (Theme Hot Reload).
This replaces the earlier alpha.2a patch attempts; do not stack them.

## Design

- One immutable 64x64 RGBA8 atlas (16 KiB, one mip) per DX11 pipeline/device.
  Four strips: white, metal, recessed track, fill. Deterministic grayscale
  grain and bevel modulate existing RGB tints; alpha stays unchanged.
- `Quad` owns its UV rectangle. Fill UVs crop with the fraction; viewport
  clipping crops UVs again in proportion to geometry. Texel-center endpoints
  and linear clamp sampling avoid strip bleed. No per-frame texture uploads.
- `get_render_frame` copies geometry and UVs together under the existing
  nonblocking bridge mutex. The generation/revision token is unchanged.
  C ABI v1 stays 48/20/5144 bytes (snapshot/quad/frame); the C frame is
  intentionally color-only, for diagnostics. No new foreign pointers.
- Vertex stride 20 bytes (position 8, RGBA 4, UV 8); 1536 vertices maximum,
  30 KiB buffer. Both solid and textured quads use the same shader and draw.
- SRV t0 and sampler s0 are bound only in the private preview/deferred
  context. The game still uses ExecuteCommandList(TRUE), and the existing
  lifecycle, visibility, freshness and error gates. No new game hooks.
  Freshness is still advisory, not an atomic GPU transaction.
- `texture=none` (default/omitted) or `texture=nordic`. Existing themes work
  without edits. The sample `nordic-soul-textured.theme` uses the compact
  bottom-left layout; original bundled themes are left untouched.

## Build and QA

From the repository root:

```sh
bash scripts/test-ffi-linux.sh
cargo test --manifest-path graphics/Cargo.toml --offline --workspace
bash scripts/test-freshness-linux.sh
bash scripts/test-present-gate-linux.sh
bash scripts/test-theme-watch-linux.sh
cargo run --offline -p mstya-preview -- preview-textured 1920 1080 assets/themes/nordic-soul-textured.theme
```

SVG uses nearest-neighbor atlas approximation, not the DX11 linear sampler.

```sh
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
  cargo build --manifest-path graphics/Cargo.toml --release --offline \
  --target x86_64-pc-windows-gnu -p mstya-dx11-preview --bins
bin=graphics/target/x86_64-pc-windows-gnu/release
wine "$bin/mstya-overlay-test.exe"
wine "$bin/mstya-dx11-preview.exe" --theme assets/themes/nordic-soul-textured.theme
```

Overlay QA checks 64 target recreations, solid and mixed textured/solid pixel
readback, invalid UV count, and restoration of host SRV/sampler slots (with
an intentionally different host sampler). Preview scene 3 shows all bars;
1/4/5 hide them, 2/6 show individual slots. Resize and compare with solid theme.

```sh
JOBS=4 bash scripts/build-skse-linux.sh --smoke-only
wine build-skse/mstya-session-test.exe
wine build-skse/mstya-present-test.exe
JOBS=4 bash scripts/build-skse-linux.sh
```

Only after tests pass, deploy MSTYAUI.dll and the theme to the same mod as
before. Keep MSTYAUI.enable-present as before. In the active
`Data/SKSE/Plugins/MSTYAUI.theme`, toggle `texture=nordic` / `texture=none`
while bars are visible. Check MSTYAUI.log, invalid texture value retention,
load/death/reload and stable bar positions. Back up the working alpha.1 DLL
and theme before deployment.

## Limits

This is the texture transport milestone, not final artwork: no external
PNG/DDS loading, per-widget texture packs, nine-slice endcaps, custom icon
registry or mipmaps yet. Color modulation is UNORM, not a new color-management
system. A DX11 atlas/shader creation failure uses the existing render error
gate; it does not automatically retry with a legacy pipeline. The actual
Windows/Wine and Skyrim tests must be run on a supported environment.
