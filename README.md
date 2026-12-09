# MSTYA UI — Nordic Soul

Current development milestone: **0.0.5-alpha.2**. See [Built-in Atlas](docs/texture-alpha2.md) for texture configuration and QA, [Theme Core](docs/theme-alpha1.md) for general theme configuration, and [First Blood](docs/skse-alpha3.md) for the SKSE build.

## Historical milestone: 0.0.2 — native ABI foundation

A standalone Rust HUD core for a future Skyrim AE 1.7.104 SKSE plugin. No runtime dependencies, no Skyrim headers, no Windows SDK, no Scaleform/InfinityUI/CNO/ImGui. This milestone is NOT a game-installable plugin.

## Build and preview (Linux)

Rust 1.75+ and Cargo. From this directory:

```sh
cargo test --workspace --offline
cargo run --offline -p mstya-preview -- preview 1920 1080
xdg-open preview/combat.svg
```

Other scenes: exploration, sprint, death, loading, reloaded. SVG is a standalone diagnostic preview backend, not a game screenshot or a live renderer. The same draw list will later feed native DX11. For ultrawide use `cargo run --offline -p mstya-preview -- preview-wide 3440 1440`.

## Implemented

- Safe owned snapshots; lifecycle with generations and monotonic sequence within a generation.
- Loading, menu, failure and dead-player states hide game widgets. No old snapshots accepted following a lifecycle transition.
- Fixed bottom-center magicka/health/stamina slots with contextual visibility (no movement when one disappears).
- Bounded draw list (256 quads) and viewport validation. Basic in-code color theme.
- Six synthetic preview scenes and unit tests.

- Versioned C ABI, synchronized latest snapshot, bounded frame copy and C++ smoke test.

No animation, font/texture loading, user theme files, compass, detection eye, quick menu, SKSE bridge or DX11 yet. No Cargo dependencies beyond this workspace. See docs/architecture.md for next steps and docs/ffi-v1.md for the C ABI contract.

Run `bash scripts/test-ffi-linux.sh` for the native C++/Rust integration test.

## Experimental DX11 preview (v0.0.3)

The separate `graphics/` workspace adds a private-window Direct3D 11 renderer,
not a Skyrim overlay. The original workspace remains offline-buildable. See
[docs/dx11-preview.md](docs/dx11-preview.md) for cross-build and runtime tests.

## Nordic Soul / Theme Core (v0.0.5-alpha.1)

First Blood now has a reload-safe experimental SKSE overlay; see
[docs/skse-alpha3.md](docs/skse-alpha3.md). The optional live-reloaded theme file
configures colors, dimensions and anchoring for the game and both previews.
See [docs/theme-alpha1.md](docs/theme-alpha1.md) for format and deployment.
Earlier sections above describe historical milestones.

## Nordic Soul / Built-in Atlas (v0.0.5-alpha.2)

Optional `texture=nordic` enables the immutable atlas; `texture=none` retains
solid colors. Both previews and the SKSE overlay consume the same UVs.
See [texture-alpha2.md](docs/texture-alpha2.md) for build and deployment.
