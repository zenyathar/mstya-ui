# MSTYA UI 0.0.4-alpha.3 — First Blood (experimental)

Apply to alpha.2 **with all four build fixes** (MSVC link, PCH/max,
string_view/quiet CommonLib, Release dependency mapping). Target runtime and
CommonLib pin remain unchanged. The patch does not change saves, vanilla HUD,
SWFs, Scaleform, input, or any engine-code bytes. It does experiment with one
DXGI COM vtable slot and is **off by default**.

## Build and independent test

Use the existing environment described in `skse-alpha2.md`. The graphics
workspace now builds a single Rust MSVC staticlib (`mstya_render_dx11.lib`),
including the existing `mstya-ffi` dependency. Do not separately link
`mstya_ffi.lib` into the DLL. This ensures snapshot publication and frame
construction see one process-local Rust state. Native link flags are queried
from the graphics staticlib. No new crates; the previously downloaded winapi
0.3.9 dependency must be available to Cargo offline.

```sh
export COMMONLIB_ROOT="$HOME/Projects/MSTYA/CommonLibSSE-NG-mstya-v7.5.4"
# Retain XWIN_SYSROOT and MSTYA_DEPS_PREFIX from the working alpha.2 build.
cargo test --workspace --offline
bash scripts/test-session-linux.sh
bash scripts/test-freshness-linux.sh
JOBS=4 bash scripts/build-skse-linux.sh --smoke-only
wine build-skse/mstya-session-test.exe
wine build-skse/mstya-present-test.exe
JOBS=4 bash scripts/build-skse-linux.sh
```

The new Windows test creates a private hardware D3D11 window, installs the
same hook used by the plugin, publishes real Rust snapshots, checks draw/skip
counters, death/load transitions, buffer recreation, and DXGI_PRESENT_TEST.
It checks counters and resize success, not pixel colors (the alpha.1 offscreen
QA remains the pixel/state restoration test). Run this in the same Wine/DXVK
configuration as the game if possible; `prime-run wine ...` when necessary.
If the module ownership check rejects the swap chain, report the error; don't
remove the check blindly. MSVC compilation and Wine GPU execution are local
acceptance tests, not results from the patch author.

## Deployment (opt-in)

1. Close Skyrim completely. Back up the working alpha.2 DLL and PDB.
2. Replace MSTYAUI.dll (and PDB if present) in the mod's `SKSE/Plugins` folder.
3. Launch once **without** the marker, verify the `Experimental Present hook:
   OFF` log line and successful load. Close Skyrim.
4. Add an empty file `MSTYAUI.enable-present` alongside the DLL in the mod;
   its effective game path must be `Data/SKSE/Plugins/MSTYAUI.enable-present`.
   The game is assumed to start from its root directory. Restart Skyrim.
5. Load a disposable test save or start a new game. No bars at full vitals
   outside combat is expected. Sprint, cast a spell, enter combat, open/close
   inventory, load a different save, die, and return to main menu.
6. If it crashes or rendering misbehaves, remove the marker and restart.
   If necessary restore the backed-up alpha.2 DLL. No live unload or unhook.

Expected log (illustrative, not captured from a game run):

```
MSTYA UI 0.0.4-alpha.3 First Blood
Experimental Present hook: ON (file flag; restart to change)
Present installation status=1 (0 waiting, 1 installed, 2 disabled, 3 changed chain)
Present QA presents=... draws=... skips=... errors=0 last_error=0 hresult=0x00000000
```

A successful install is not proof of dispatch: `presents` must increase. When
all vitals are full and outside combat, `draws` can remain zero. Sample logs
are throttled to once per 5 seconds of successful captures. If the callback is
bypassed by another overlay, sampling remains menu-triggered as in alpha.2.

Present diagnostics: 3 Rust rendering failure, 4 panic, 5 reserved (old alpha.3 render-thread rejection),
6 swap-chain pointer changed, 7 atomic slot install/protection error,
8 non-DXGI/D3D11 module, 9 null vtable, 10 invalid/non-executable target,
11 VirtualProtect failed. `hresult` reports a Rust graphics error or a frame
status (positive value), where available. Errors 3–4 and 6–11 disable drawing until
restart. Existing native Present is still forwarded when the hook is installed.

## Ownership and limitations

* On a successful game task, obtain the game swap chain through the compiled
  CommonLib renderer accessor (no hardcoded Skyrim RVA). The template covers
  several published layouts and returns null if none match. It must still be
  verified against the pinned checkout and actual game. Do not guess offsets.
* The opt-in hook changes slot 8 of the game swap chain's **shared COM vtable**.
  The original pointer is checked for executable memory and module ownership
  (dxgi.dll or d3d11.dll), published before an atomic compare-exchange, and the
  page protection restored. Other objects using that table pass through. An
  existing foreign vtable replacement is refused, not chained. This is not a
  guarantee against inline detours, later hook replacement or proxy behavior.
  No hook reinstallation on a new swap chain. Sequential Present thread
  changes do not require reinstallation.
* Present queues at most one coalesced game task per 50 ms, without waiting on
  the session lock if busy. Player/UI reads stay in the game task. A separate
  atomic freshness stamp hides the overlay when invalidated or older than 500
  ms. Temporary unready UI does not permanently suspend the session. A
  generation and revision check occurs before draw; a transition can still
  race with GPU submission. The 500 ms bound is not a hard-real-time promise.
* The render callback accepts a live swap chain for this call only. It obtains
  buffer 0, actual dimensions, device, immediate context and a temporary RTV.
  The existing deferred-context renderer records a command list and executes
  with state restoration TRUE. No game ClearState, ClearRenderTargetView,
  ResizeBuffers, Present (other than forwarding), or persistent RTV/backbuffer
  references. Requires exclusive immediate-context access on the Present
  thread, a host resize boundary, and no active host queries needing exclusion
  of HUD work. These are assumptions to test, not engine guarantees.
* The renderer cache owns device/pipeline/deferred context references; it is
  replaced on device change and dropped on ordinary renderer error. The final
  cache is intentionally process-lifetime, held under a nonblocking Rust mutex
  rather than per-thread TLS. D3D11 single-threaded devices are rejected. The
  narrow Send wrapper is limited to this cache. Context use/drop is serialized.
  No hot unload or device-loss recovery. On incompatible device/format, drawing
  stops until restart.
* SDR RGBA8/BGRA8 only, no MSAA, no HDR or Present1 support. Per-frame RTV and
  command-list costs have not been profiled. Other overlays may draw over us
  or bypass us; coexistence with Display Tweaks, ENB, ReShade, Community
  Shaders and Wine/DXVK has not been validated. Native crashes cannot be
  caught by Rust catch_unwind or C++ exception handlers.

DXGI contract: https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nn-dxgi-idxgiswapchain
and https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nf-dxgi-idxgiswapchain-present
D3D11 context restoration: https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11devicecontext-executecommandlist

## Reload fix 1

The observed quickload failure was error 5: a change in Windows Present thread
ID permanently disabled the hook, despite successful SKSE lifecycle messages.
The new admission gate allows sequential thread handoffs, skips overlapping
overlay callbacks without blocking, and never suppresses native Present. It
does not synchronize unrelated host calls, resize or host immediate-context
use; these still must obey the DXGI/D3D11 contract. No vtable repatching.
Counters `thread`, `switches`, `overlaps` supplement existing QA logs.
Run `bash scripts/test-present-gate-linux.sh` and rebuild/run the Windows
Present smoke test, which now exercises a loading worker and visible draws
on a second thread before returning to the original thread.
