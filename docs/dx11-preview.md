# v0.0.3 — private DX11 preview (experimental)

The original root workspace remains version 0.0.2 and offline-buildable. The
separate graphics workspace contains renderer and preview v0.0.3 and uses the
existing ABI v1 directly. No changes to the ABI, no new game hooks. The only
external crate is pinned winapi 0.3.9 (plus its target support dependencies).
No borrowed game context: the preview owns a window, swap chain, device and
immediate context. COM references are released by RAII; wrappers are !Send and
!Sync. Resize clears the private context and releases the backbuffer RTV first.
Errors terminate the preview with a diagnostic; no automatic device recovery.

## Arch cross-build (GNU target, separate from the SKSE MSVC toolchain)

Use rustup if available; Arch's system `rust` does not provide `rustup target add`.
Install a GNU Windows linker (e.g. Arch `mingw-w64-gcc`) and Wine. Do not mix the
GNU static libraries produced here with the eventual MSVC SKSE bridge. From
repository root:

```sh
rustup target add x86_64-pc-windows-gnu
command -v x86_64-w64-mingw32-gcc
cargo test --manifest-path graphics/Cargo.toml --workspace
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
  cargo build --manifest-path graphics/Cargo.toml --release \
    --target x86_64-pc-windows-gnu -p mstya-dx11-preview
wine graphics/target/x86_64-pc-windows-gnu/release/mstya-dx11-preview.exe
```

First graphics build/test resolves winapi through Cargo. Commit the generated
`graphics/Cargo.lock` after successful resolution. Root `cargo test --workspace
--offline` remains independent. If the Wine prefix lacks d3dcompiler_47, diagnose
that dependency separately; shader source is compiled at startup using D3DCompile.
Use `--warp` only as an optional diagnostic; WARP support under Wine is not assumed.
Run in a separate Wine prefix if desired; no Skyrim files are needed.

## Test checklist

- 1: exploration, empty HUD; 2: sprint, stamina only; 3: combat, three bars.
- 4: death, empty HUD; 5: load, empty HUD; 6: reload, health only.
- Repeat 3 -> 5 -> 6 -> 4 many times; resize and maximize; minimize and restore.
- Try narrow and ultrawide dimensions; fixed bar locations must not shift when
  other bars disappear (layout follows viewport, not scene).
- Escape or close window, verify clean shutdown. Shader/creation failures must
  print diagnostics rather than proceed using null interfaces.
- Native mesh unit tests validate clipping, alpha, ordering, capacity, and
  invalid input. No GPU readback, pixel comparison or leak instrumentation yet.

## GPU contract

Up to 256 ordered RGBA quads become 1536 vertices (12 bytes each, 18 KiB bounded
CPU and GPU buffer). CPU clips to viewport and maps pixels to NDC. A single
triangle-list draw uses straight alpha (SRC_ALPHA, INV_SRC_ALPHA) and our own
HLSL. This preview uses an UNORM target and blends encoded RGB values; HDR and
linear/sRGB target handling require a future explicit policy. Full buffer upload
is intentional here. No texture atlas, fonts, icons, fade animations, or input
routing into the game yet.

## Before attaching to Skyrim

Refactor private swap-chain ownership away from reusable pipeline. Never call
ClearState, ClearRenderTargetView, ResizeBuffers, or Present on Skyrim's behalf.
Decide on verified render-thread integration, state restoration for all touched
pipeline stages (or a validated isolated deferred context), buffer lifetime and
swap-chain identity, device loss, and lifecycle synchronization. The advisory
ABI revision check is not a lease; this single-thread preview does not solve
that race in the game. Keep hooks disabled until those tests are complete.
