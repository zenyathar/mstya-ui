# Portrait Lab P01.2 — Deep Anatomy

Read-only experiment on top of P01, with no new hooks, Rust changes, ABI changes,
third-party dependencies, game objects, rendering calls or writes to engine memory.
The existing SKSE capture task and session readiness checks are reused. The scan
mutex is nonblocking; it serializes our scans, not Skyrim's internal writers.

## Run

Build as usual with `bash scripts/build-skse-linux.sh`. Keep the existing Present
flag if using continuous sampling. Before starting Skyrim create
`Data/SKSE/Plugins/MSTYAUI.enable-anatomy`. The first ready capture automatically
produces a dump, without an anatomy-request file. While capture tasks continue,
scan at most once every 2 seconds. A new generation is reported immediately at
its first scan; other changes must be seen in two consecutive scans. An optional
`MSTYAUI.anatomy-periodic` marker present at startup enables an additional dump
every 30 seconds if no other dump has been emitted. This helps inspect in-place
changes and transformations. `MSTYAUI.anatomy-request` still forces a dump if
visible and removable. Do not rely on new files appearing through a running VFS.
If Present is disabled, menu-driven capture is still possible but automatic scans
will not run without capture tasks. Menus/loading are skipped as before.
Remove the enable flag and restart to disable all Deep Anatomy scans.

## Report

`ANATOMY BEGIN version=P01.2 reason=initial|changed|periodic|request ...`

- `object` is a scan-local resource ID; `node` is a traversal row ID. IDs are
  comparable **within a dump only**. Resource ID 0 = null, 4294967295 = unknown
  or resource cap. Missing fields mean the accessor is not available or the
  corresponding object was absent; they are not evidence of absence of a feature.
- `skin_root` references the same resource ID space as `object`. A matching
  row shows where the root lies in the captured graph. No match means it was not
  found in the bounded traversal, not necessarily a bad skin.
- `skin_instance`, `skin_data`, `partition`, `bone_array`, `bone_world_array`,
  `bone_data`, `renderer_data`, `prop0`, `prop1`, `dynamic_data` describe resource
  identity, not ownership. Repeated IDs reveal aliasing. `skin_bones` is the
  count exposed by skin data; no raw bone array is indexed.
- `vertices`, `triangles`, `vertex_size_raw`, `vertex_flags`, `dynamic_data_size_raw`
  are header-probed metadata. Raw size fields are not interpreted as a byte count
  unless confirmed against the pinned headers. No vertex or index bytes are read.
- Property RTTI is reported; material identity is attempted only via an available
  checked NetImmerse cast to BSShaderProperty. Texture paths and material parameters
  are not read. No fallback casts, offsets, or guessed array lengths.
- `model_bound` and `world_bound` are x,y,z,r spheres, when available. They are
  snapshots for future framing research, excluded from change detection.
- `scan_us` includes traversal, metadata and signature construction, but excludes
  final report formatting/logging and request file IO.

The structural signature compares topology, names, race, generation, metadata,
and integer address tokens. It does not retain or dereference old engine pointers.
It can miss in-place changes (morphs, texture replacement, buffer contents, address
reuse), and can report harmless resource reallocation. It is not a complete
appearance revision or proof of ownership. FaceGen nodes/dynamic shapes are
visible, but expression buffers and individual bone bindings are not inspected.
This is deliberate until thread/lifetime and array contracts are verified.

Limits: 2048 nodes, 8192 child slots, depth 64, 32768 resource identities. Truncation
is reported; a partial graph must never be treated as complete. No new locks on
engine objects and no GPU readback. C++ exceptions are logged, but access violations
are not recoverable by C++ catch; a successful P01 read does not prove thread safety.

## QA

`bash scripts/test-anatomy-linux.sh` runs both the original walker and synthetic
Deep Anatomy tests. Test GCC and Clang, then cross-build with the actual pinned
CommonLib and run Skyrim. Public CommonLib docs used to guide field probes:
https://ng.commonlib.dev/BSGeometry_8h_source.html
https://ng.commonlib.dev/NiSkinInstance_8h_source.html
https://ng.commonlib.dev/NiSkinData_8h_source.html
https://ng.commonlib.dev/NiObject_8h_source.html
These are not a verification of the user's exact CommonLib revision.

In game: idle and walk (no report flood), change headgear, switch first/third
person, transform/revert, load another save, die/reload. Keep the optional periodic
flag for same-resource morph experiments. Send the log with the first dump and
changed dumps. No claim of complete support for arbitrary modded models yet.
