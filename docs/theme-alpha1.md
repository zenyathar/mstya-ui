# Nordic Soul / 0.0.5-alpha.1 — Theme Core

The First Blood reload-safe renderer and snapshot lifecycle are unchanged. This
milestone adds an owned, validated theme value; no textures or animation yet.
No external Cargo dependencies or changes to ABI v1 struct layout.

## Preview / installation

```sh
cargo test --workspace --offline
bash scripts/test-ffi-linux.sh
cargo run --offline -p mstya-preview -- preview 1920 1080 assets/themes/nordic-soul.theme
cargo run --offline -p mstya-preview -- preview-wide 3440 1440 assets/themes/nordic-soul.theme
xdg-open preview/combat.svg
```

DX11 preview: build as described in dx11-preview.md, then run its executable
with `--theme assets/themes/nordic-soul.theme` (and optionally `--warp`).
The Windows preview accepts a Windows/Wine-accessible path. The previews fail
with a diagnostic on invalid input rather than silently showing another theme.

For Skyrim, copy the selected file to `Data/SKSE/Plugins/MSTYAUI.theme` via
its mod manager (alongside MSTYAUI.dll and MSTYAUI.enable-present). The initial read happens at startup. During gameplay (with the experimental
Present flag enabled), game capture tasks poll the same file at most twice per
second. Two consecutive identical byte reads are required for changes. Save
using an atomic replacement if supported; the debounce is not a guarantee of
transactional editor writes. Missing, oversized, unreadable and malformed files
retain the last accepted theme (First Blood if none accepted). To reset, copy
assets/themes/first-blood.theme over the active file. Check MSTYAUI.log. No
save-specific theme. During loading/main menu, polling may pause until the next
capture. File reads are bounded but synchronous on the game-task path, not
inside Present; a stalled filesystem can still delay a capture. No watcher
thread or GPU changes. No need to restart Skyrim for theme edits.

## Format v1

UTF-8, max 8192 bytes, optional BOM, LF or CRLF. One `key=value` per line.
`version=1` is mandatory; all other keys are optional overrides of First Blood.
Whole-line `#` or `;` comments; no inline comments, sections or quoted strings.
Unknown keys, duplicates, nonfinite/out-of-range values and invalid colors
reject the entire file. This is MSTYA's simple format, not TOML.

| Key | Meaning / bounds |
| --- | --- |
| outline, background, magicka, health, stamina | #RRGGBB or #RRGGBBAA, straight alpha |
| anchor | top-left, top-center, top-right, center-left, center, center-right, bottom-left, bottom-center, bottom-right |
| width | 16..1200 reference px |
| height | 4..80 reference px |
| gap | 0..100 reference px |
| offset_x, offset_y | -1000..1000 reference px; positive right/down |
| inset_ratio | 0.02..0.45, border inset as fraction of bar height |

Reference viewport 1920x1080. Uniform scale is the smaller viewport ratio,
clamped to [0.2, 3]. The whole group is clamped inside the viewport. The order
is magicka, health, stamina, with fixed slots even when hidden. The original
visibility policy and lifecycle remain intact. Bounds on the inset guarantee
positive inner rectangles even for extreme legal themes. At default settings
1920x1080 geometry and colors match First Blood. The Nordic palette is an
initial untextured design study, not final artwork.

## Ownership and ABI

`mstya-widgets::Theme` contains colors and `mstya-layout::VitalsLayout`.
The FFI Bridge stores one theme beside the StateStore; both are protected by
its existing mutex. `mstya_set_theme` is an additive ABI v1 function accepting
bounded UTF-8 bytes and an error-line output. Invalid input does not affect
state or revision; success invalidates previously obtained frames by advancing
the revision without changing generation. Integration calls at startup and from capture tasks outside Present. No new
pointers retained; no GPU/Present changes.

## QA

Run Rust tests and Linux FFI smoke (above), and the unchanged freshness and
Present gate tests. Cross-build with scripts/build-skse-linux.sh, run both
Windows smoke executables, then install and test in game. Test original theme,
Nordic theme, top-right with negative offset_x, malformed file retention, live theme edits,
quicksave/load and death; confirm stable slot positions and zero render errors.

Run `bash scripts/test-theme-watch-linux.sh` for byte-based polling, debounce,
missing/oversized files and repair. It uses no Skyrim or Rust runtime.
