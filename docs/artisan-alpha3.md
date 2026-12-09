# Nordic Soul / Artisan — 0.0.5-alpha.3

Base: alpha.2 Built-in Atlas plus the explicit `f32` closure argument fix in mesh.rs.
The patch contains a binary PNG; apply using `git apply`, not POSIX patch.

## Build and QA

New pinned direct dependency: png 0.17.16. Both Cargo workspaces have their own lockfile.
Resolve/fetch once with `cargo fetch` and `cargo fetch --manifest-path graphics/Cargo.toml`;
commit both updated Cargo.lock files. Then use the usual offline scripts.

```sh
bash scripts/test-ffi-linux.sh
bash scripts/test-theme-watch-linux.sh
bash scripts/test-freshness-linux.sh
bash scripts/test-present-gate-linux.sh
cargo test --manifest-path graphics/Cargo.toml --workspace --offline
cargo run --offline -p mstya-preview -- preview-artisan 1920 1080 assets/themes/artisan.theme
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
  cargo build --manifest-path graphics/Cargo.toml --release --offline \
  --target x86_64-pc-windows-gnu -p mstya-dx11-preview --bins
BIN=graphics/target/x86_64-pc-windows-gnu/release
wine "$BIN/mstya-overlay-test.exe"
wine "$BIN/mstya-dx11-preview.exe" --theme assets/themes/artisan.theme
JOBS=4 bash scripts/build-skse-linux.sh
```

SVG preview uses nearest-neighbor sampling, DX11 uses linear sampling; geometry is shared.
Both previews accept a separate atlas path (SVG final positional argument, DX11 `--atlas FILE`).
The DX11 preview loads at startup; live polling is in the game plugin only.

## Authoring

Deploy the DLL normally. Copy `assets/themes/artisan.theme` to
`Data/SKSE/Plugins/MSTYAUI.theme` and `assets/themes/artisan.png` to
`Data/SKSE/Plugins/MSTYAUI.png` in the same mod. Keep the existing enable-present flag.
Use `texture=artisan` with the PNG. `texture=none` or `texture=nordic` use the old renderer
behavior; remove all sprite/frame/cap keys when switching to a legacy mode.

* PNG: static image, 1..512 pixels per side, at most 2 MiB compressed; straight alpha.
  Decoder normalizes supported color types to RGBA8. No APNG, mipmaps, or color profile conversion.
* `sprite_frame`, `sprite_track`, `sprite_fill`, `sprite_cap`: `x,y,width,height` in PNG pixels,
  top-left origin, nonzero extent. `sprite_cap=none` disables the fill tip.
* `frame_slice`: symmetric source border in pixels. Both frame dimensions must exceed twice this value.
* `frame_border`: destination border in viewport pixels, clamped to 45% of the smaller bar dimension.
  The eight perimeter pieces are drawn; the ninth (center) is replaced by the track and fill.
* `cap_width`: destination width of the fill tip; cropped if the fill is shorter.
* `inset_ratio` applies only to legacy themes; Artisan uses `frame_border`.
* Sprite pixels are multiplied by theme RGBA. Neutral grayscale art is tintable;
  use white theme colors to retain a colored sprite. Alpha is straight, not premultiplied.
* Use padding between sprites. UVs address texel centers; no mipmap bleeding.

The sample atlas is a small QA skin, not final artwork. Each fully visible bar has 11 quads
(track, fill, cap, eight frame pieces), 33 for three bars, still one draw call.

## Reload contract and limits

The existing non-Present polling path observes theme and PNG bytes together at 500 ms intervals.
After startup, two equal consecutive observations are required. PNG is read only for theme
text containing `artisan` (Rust remains the authoritative parser). File IO/decode is bounded,
but occurs on the existing game task; not a background loader. Large files can cause a hitch.
Use atomic rename when saving files. The two-file debounce is not a filesystem transaction:
when changing atlas layout, prepare both files before replacing them close together.

CPU parsing, PNG decoding and sprite validation happen before commit. Invalid input leaves the
last valid theme, atlas and revision unchanged. Rust render packets hold an Arc to their exact
immutable atlas; no foreign pointer retained. Legacy C ABI structs and Present hook are unchanged;
`mstya_set_theme_bundle` is additive. GPU uploads occur only on render thread on image changes.
If GPU creation fails on a live device, retain the previous SRV and skip incompatible frames
until image changes or a legacy mode is selected. This is not a GPU-level rollback of the theme.
Device loss retains the existing fail-closed policy. No old snapshot is rendered as fallback.

Manual game QA: switch none/nordic/artisan; edit PNG only; change frame_border/width;
replace PNG with invalid bytes or out-of-bounds sprite coordinates; verify old skin remains;
restore valid file; death/reload/menu/resize; verify no extra hook errors or persistent old atlas.
