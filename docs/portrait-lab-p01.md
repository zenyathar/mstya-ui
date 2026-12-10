# Portrait Lab P01 — Anatomy

Read-only diagnostic experiment for the existing MSTYAUI plugin (AE 1.7.104,
pinned CommonLib). No new runtime dependency, hook, relocation ID, Rust ABI
change, rendering pass or animation. The existing game-task path is reused.
This is not yet a portrait renderer or a complete appearance capture.

## Build and enable

1. `bash scripts/test-anatomy-linux.sh` (native C++ test, no Rust or Skyrim).
2. `JOBS=4 bash scripts/build-skse-linux.sh` and deploy the new MSTYAUI.dll
   using the usual mod-manager workflow. Keep the previous DLL for rollback.
3. In the effective game `Data/SKSE/Plugins` directory create an empty
   `MSTYAUI.enable-anatomy` file before launching. Leave the existing
   `MSTYAUI.enable-present` setting as it was. Anatomy is off by default.
4. Load a save. Once the character is in the world and the HUD is available,
   create an empty `MSTYAUI.anatomy-request` in the same directory. The request
   is disposable: the plugin removes it before starting a scan. Do not put
   important data in it. A mod-manager VFS must make this file visible and
   writable to the game. If continuous capture is disabled, open and close a
   menu after waiting at least one second to trigger the existing game task.
5. Find `ANATOMY BEGIN` through `ANATOMY END` in `MSTYAUI.log`. Recreate the
   request marker for each new scan. If the third-person model is absent,
   switch to third person and request again. No automatic first-person fallback.
6. Remove `MSTYAUI.enable-anatomy` and restart to disable the experiment.

## What the report means

- Generation and existing snapshot flags identify the game session and state.
- Race FormID is contextual metadata, not the source of the model. Zero means
  unavailable. IDs are load-order dependent.
- Source is the live third-person scene graph (`Get3D(false)`). No rebuilding
  from NPC base records, race names or hardcoded humanoid bone names.
- Each row has a local traversal ID, parent ID, depth, name, engine NiRTTI
  class if exposed, branch and geometry-candidate flags, and optional skin
  instance presence (-1 unknown, 0 absent, 1 present). These IDs are NOT
  persistent across scans. Class-name geometry hints are not verified casts.
- Repeated nodes (cycles/shared references) are counted but not expanded.
  Null slots are only those actually exposed by the CommonLib iterator.
- Hard bounds: 2048 unique nodes, 8192 enumerated child slots, depth 64
  (root depth 0), 160 bytes per name/type. Truncation and unavailable child
  enumeration are explicit. `walk_us` includes acquisition and traversal,
  not report formatting or log I/O. It is not a per-frame benchmark.
- No pointers, NiPointer objects, engine handles or geometry are kept after
  the walk. The output is values only. A generation check precedes emission;
  the generation label still matters if a transition races with logging.

## Test matrix

Request scans for normal third person, first person, changed headgear, RaceMenu
changes after closing the menu, a non-humanoid transformation, a return to the
original form, and a different loaded save. Try a custom race or lich if
available. Compare tree structure, RTTI names, geometry candidates and bounds
of the walk, not traversal IDs. Check that the normal HUD still works.

## Limits / next experiment

Native tests use synthetic graph objects, not Skyrim. The actual CommonLib
headers and runtime must be tested with the pinned local build. Compile-time
probes deliberately return unknown when an optional accessor is unavailable.
The existing game-task/readiness/generation guards reduce lifetime risk but
are not proof of synchronization with all engine or mod threads; native
access violations are not caught by C++ exception handling. Test on a backup
save. No geometry buffers, material contents, morph weights, render-pass
substitutions or shader effects are captured in P01. In particular a visible
model injected only during rendering may not appear in this tree. Use the
real reports to decide how to implement P02 (independent scene copy).
