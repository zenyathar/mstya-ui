# v0.0.4-alpha.1 — Context Isolation

The existing private PreviewSurface is unchanged. OverlayRenderer is a second
entry point using the same pipeline and CPU mesh builder but an owned deferred
context. No changes to the ABI, no new dependencies, no hooks, no game DLL.

## Contract

- One renderer per live device and render thread. A successful constructor owns
  a COM device reference. No swap chain, window or persistent backbuffer/RTV.
- The caller supplies live immediate context and RTV for the duration of draw,
  matching device and actual pixel extent, and must serialize rendering, target
  recreation and device changes. No synchronization of external raw pointers is
  provided by Rust. An incorrect pointer is UB; non-null is not proof of validity.
- The private deferred context starts in default state. Record only HUD work,
  finish with FALSE (reset deferred state), then execute on the host with TRUE
  (restore immediate context state). Empty/clipped frames submit nothing. No
  ClearState, ClearRenderTargetView, ResizeBuffers, Present on the host.
- The command list and temporary COM refs are released before returning. On
  recording failure the private deferred context is discarded, and the renderer
  must be recreated. Device loss propagates as an error; no implicit recovery.
- State restoration is not undoing GPU work. Target color is intentionally changed;
  active host queries, timing, resource hazards and frame ordering still matter.
  Invoke only at a verified render boundary, outside queries that should not
  include HUD work. Deferred contexts must be supported by the device; do not
  fall back to writing arbitrary immediate-context state on failure.
- Frame revision remains advisory; caller needs a real lifecycle/render boundary.
  No changes to the game's HUD, hooks or thread ownership are attempted here.
- Driver command-list allocations/overhead are not measured yet. No promise of
  constant total memory or zero allocations; the CPU vertex array is still bounded.
  The current color policy is straight alpha on RGBA8 UNORM; HDR/sRGB and game
  postprocessing compatibility are not validated.

## Run on Arch / Wine

```sh
cargo test --workspace --offline
cargo test --manifest-path graphics/Cargo.toml --workspace --offline
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
  cargo build --manifest-path graphics/Cargo.toml --release --offline \
    --target x86_64-pc-windows-gnu -p mstya-dx11-preview --bins
wine graphics/target/x86_64-pc-windows-gnu/release/mstya-overlay-test.exe
wine graphics/target/x86_64-pc-windows-gnu/release/mstya-dx11-preview.exe
```

The new executable is console-only, no window is expected. It tests 64 recreated
RTVs, alternating 64x64 and 96x48. Each iteration sends an empty frame, invalid
geometry, and one valid translucent quad. Before/after selected host state is
compared (IA, VS, PS, PS SRV slot 3, RS, OM bindings, viewport, scissor, blend,
mask, depth/stencil). The host uses a different output and has the overlay
texture bound as shader input to exercise a binding hazard. Every pixel is
read back before and after the valid draw, tolerance one UNORM code value.
Expected: blue background untouched, 16x16 half-alpha red becomes [128,0,127,255].
A successful run ends in `MSTYA overlay QA PASS`. Failure exits with code 1.
Optional `--warp` diagnostic is not guaranteed to work in Wine.

This test is not a full pipeline-state proof (no active queries, UAV counters,
multiple render targets, stream output, device removal, game hooks, or actual
swap chain replacement tested). The original window still exercises private
swap-chain resize. GPU readback deliberately synchronizes, only in QA.

References:
- https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11devicecontext-executecommandlist
- https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11devicecontext-finishcommandlist
- https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11device-createdeferredcontext
