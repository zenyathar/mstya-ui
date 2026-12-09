# MSTYA UI 0.0.4-alpha.2 — diagnostic engine bridge

Target: Skyrim AE 1.7.104.0, SKSE 2.3.1, matching Address Library
`Data/SKSE/Plugins/versionlib-1-7-104-0.bin`. No other runtime is enabled in the
plugin loader. This is a read-only diagnostic DLL, not a HUD release. It does
not replace the vanilla HUD, install any hooks, modify game state, create a
save record, spawn background threads, or create a graphics context.

## Build on Arch

Use the already established clang-cl/lld-link/xwin toolchain. Install the Rust
MSVC standard library (the GNU target used by the independent DX11 preview is
not used for this DLL):

```sh
rustup target add x86_64-pc-windows-msvc
```

CommonLib is built from a separate pinned checkout, not from whatever version
happens to be installed in CNO's vcpkg tree. This also avoids mixing headers
and a static library from different builds. The audited baseline for this
patch is alandtse/CommonLibSSE-NG **v7.5.4**, commit
`c5424463bba9af0d75cde8640ba7ddd4cacb9e39`.

```sh
export COMMONLIB_ROOT="$HOME/Projects/skse-dev/CommonLibSSE-NG-mstya-v7.5.4"
git clone --branch v7.5.4 --depth 1 --recurse-submodules \
  https://github.com/alandtse/CommonLibSSE-NG.git "$COMMONLIB_ROOT"
git -C "$COMMONLIB_ROOT" rev-parse HEAD
```

If it already exists, skip clone and check its revision. Newer CommonLib
releases exist; they are not interchangeable without checking the API and
rebuilding. CommonLib remains a reverse-engineered dependency; the pin does
not by itself establish correctness for all game layouts.

The script defaults to your existing xwin sysroot and the CNO build's MSVC
vcpkg dependency prefix, **not** to its CommonLib library. This prefix should
contain Windows x64 MSVC static spdlog/fmt/DirectXTK/DirectXMath and rapidcsv
headers, with dynamic CRT. If it is elsewhere, set these explicitly:

```sh
export XWIN_SYSROOT="$HOME/xwin-out"
export MSTYA_DEPS_PREFIX="$HOME/Projects/skse-dev/cno-reload-fix/build-linux/vcpkg_installed/x64-windows-clangcl"
# If needed, locate the actual prefix instead:
find "$HOME/Projects/skse-dev/cno-reload-fix" -name rapidcsv.h -print
```

If the earlier prefix is incomplete, install the pinned CommonLib manifest
with vcpkg, its Linux cross-compile triplet/ports and xwin chainload toolchain;
then set MSTYA_DEPS_PREFIX to the resulting target-triplet directory. Do not
point to a native Linux or MinGW library prefix. The script does not change
or install anything in CNO, Steam, Wine, or your game.

```sh
cargo test --workspace --offline
bash scripts/test-session-linux.sh
bash scripts/build-skse-linux.sh --smoke-only
wine build-skse/mstya-session-test.exe
bash scripts/build-skse-linux.sh
```

The first MSVC smoke test links the actual Rust static library into an ordinary
Windows executable. The full build compiles CommonLibSSE-NG from source and
produces `build-skse/MSTYAUI.dll` and, with working LLVM debug support,
`build-skse/MSTYAUI.pdb`. Native dependency link flags come from rustc's
`--print=native-static-libs`; Rust and C++ both use the dynamic release CRT.
Build logs are in `build-skse/`. `JOBS=2` can reduce RAM usage. `MSTYA_BUILD_DIR`
can select a different dedicated build tree; use a new directory if the
compiler, target ABI, or dependency paths change.

## Design

SKSE messages drive Rust transitions through a C++ `Session` controller.
`PreLoadGame` immediately discards old state, `PostLoadGame` only arms capture
on success, and `NewGame` starts a new generation. SKSE's PostLoadGame message
encodes a boolean in the pointer value (0 or 1, dataLen 1); it must not be
dereferenced. A menu event sink detects Main Menu entry, HUD opening and menu
closure, and requests a snapshot; SaveGame also requests one. All engine reads
are performed via SKSE AddTask. UI/cell checks guard against premature capture.
No pointer to a game object or menu crosses the C ABI. A queued task carries
no engine data, and already-captured data is rejected if the generation changes.

The bridge coalesces capture requests to a single queued task; on execution it
reads a fresh ticket, then checks the generation again before publication. No
state lock is held during the engine calls. The ticket guard protects the
published data; it does not pin engine object lifetime if the engine invokes
load/unload concurrently with game tasks. There is no live unload support.
C++ exception handlers do not catch access violations. A failed capture (missing
player/owner/cell or invalid actor values) suspends until the next successful
load/new game. A temporarily busy menu simply postpones capture; a later menu
event or save can request a new sample. No continuous sampling or real-time
visibility is implemented in this milestone; do not connect its event-only
sampling to the overlay until the game-update/lifecycle integration is tested.

Current actor values use the ActorValueOwner accessor. Maxima use
`Actor::GetActorValueMax` (permanent value plus temporary modifier), not base
values. Combat/sneak/death are engine-derived. The bridge calls Rust's
`mstya_get_frame` at a fixed diagnostic viewport of 1920x1080 and logs the quad
count; it never submits graphics commands. With full vitals outside combat,
zero quads is expected. Flags: alive=1, combat=2, sneaking=4 (bitmask).

## Test in Skyrim

Use a separate Fluorine mod directory `MSTYA UI - Diagnostic Alpha 2` with
`SKSE/Plugins/MSTYAUI.dll` (and matching PDB if present). Verify matching runtime,
SKSE and Address Library first. Use a disposable save or a separate profile.
No original mod files need to be overwritten. Inspect `MSTYAUI.log` in the
standard SKSE log directory (the Wine/Proton Windows Documents folder) and
`skse64.log`. Disable the diagnostic mod if the game stops loading.

1. Start game; verify the Rust ABI and registered SKSE listener in MSTYAUI.log.
2. Load a save. Verify `PreLoadGame`, `PostLoadGame` and a new snapshot. If it
   reports `capture postponed`, open and close inventory once in normal gameplay.
3. Sprint, cast a spell, or take damage, then close inventory; check HP/MP/ST
   against the actual in-game values. Compare with full bars after recovery.
4. Quicksave/reload repeatedly. Verify new generations, and no active capture
   while loading. Return to the main menu, load another save.
5. Test new game separately; after character creation, close a menu in gameplay
   to trigger capture. Verify no visual change to vanilla HUD.

Expected log excerpt (numbers are illustrative, not measurements):

```
MSTYA UI 0.0.4-alpha.2; diagnostic bridge, no hooks, no renderer
Rust ABI 1 verified; SKSE listener registered
lifecycle PreLoadGame event=1 generation=2 status=0
lifecycle PostLoadGame event=2 generation=3 status=0
snapshot gen=3 HP=100.00/100.00 MP=80.00/100.00 ST=100.00/100.00 flags=1 frame_status=0 quads=3 rev=4
```

Source references (API names and ABI behavior):
- https://github.com/alandtse/CommonLibSSE-NG/tree/c5424463bba9af0d75cde8640ba7ddd4cacb9e39
- https://github.com/ianpatt/skse64/blob/master/skse64/Hooks_SaveLoad.cpp
- https://doc.rust-lang.org/stable/reference/linkage.html

The diagnostic C++ sources are original. CommonLib is a GPL-3.0-or-later
library: before public distribution, review the combined plugin's licensing
and publish corresponding source/required notices. This patch does not bundle
CommonLib source or a compiled DLL.
