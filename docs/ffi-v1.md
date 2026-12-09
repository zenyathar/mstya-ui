# MSTYA 0.0.2 / ABI v1

The library is a process-lifetime singleton, intended for static linking into a
future C++ SKSE DLL. No handles, callbacks, allocation/free API, RE objects or Rust
references cross the boundary. `mstya-ffi` is the only package with unsafe code.
Linux and Windows x86-64 are the intended ABI targets. Windows linking is not part
of this milestone. The header in `include/mstya/ffi.h` is the C/C++ contract.

## Producer / consumer

A single game-thread producer calls `mstya_transition` and `mstya_publish`. The
transition returns a **new** generation every time (including LoadSucceeded).
The first valid snapshot of that generation activates HUD, not the load event.
Increment sequence monotonically inside the generation. The game bridge must
associate the generation with the actual capture, never retag delayed old data.
For new game use NEW_GAME; for load use BEGIN_LOAD then LOAD_SUCCEEDED or
LOAD_FAILED; on menu or uncertain engine state use MAIN_MENU or SUSPEND.

One mutex serializes the state and a reusable bounded DrawList. There is no
unbounded queue. Producer calls may block briefly; render calls use try_lock
and return BUSY instead of waiting for the producer. Initialization and mutex
operations are not hard-real-time guarantees. Frame generation is small and
bounded (256 quads, currently at most nine). The renderer owns the returned
fixed-size frame copy, and must never reuse it on a non-OK result.

`mstya_frame_is_current` compares generation AND revision (revision advances on
accepted publishes or transitions). Check immediately before draw submission;
STALE/BUSY/any failure => skip. This is advisory, **not an atomic lease** across
GPU submission. A transition after the check can race with submission. Before
in-game integration, coordinate render lifecycle/transition ordering with actual
engine callbacks; never claim this check alone guarantees no stale visual frame.
A copied frame contains only value data, so it cannot dereference a dead game object.
Revision invalidation on every publish is deliberately conservative; evaluate
skip frequency once actual engine capture cadence is known.

## Validation and failures

ABI version and exact byte size are checked before using structs. All flags
outside the defined mask and nonzero reserved fields are rejected. Core checks
phase, generation, monotonic sequence and finite vitals with positive maxima.
Invalid updates leave the last accepted snapshot intact; an engine bridge that
cannot capture valid data must explicitly SUSPEND rather than repeatedly submit
bad data. A dead snapshot hides HUD. Wrong ABI/size/pointer returns before writing;
with valid output arguments get_frame clears output even on BUSY or failure.
Always use the return status, not the output contents alone.

Caller must supply valid aligned memory of the full size, initialized for input,
exclusive for output and live until return. Null/alignment checks cannot prove a
native pointer is valid. Rust copies inputs/outputs and retains no foreign pointer.
Panics that unwind are caught at exports; poisoned mutex fails closed until process
restart. Panic=abort, OOM, access violations and other native faults are not caught.
No unload or singleton reset is supported; join/quiesce callers before DLL unload.

## Build and tests on Linux

`cargo test --workspace --offline` tests core and FFI logic, including deterministic
mutex contention. `bash scripts/test-ffi-linux.sh` additionally builds a native C++20
client against the actual Rust static library, validates struct layout and runs
300 simulated reloads with 6000 publishes and a concurrent frame reader.
No Skyrim headers or external Cargo packages are needed. Do not deploy to game:
this is not an SKSE plugin and contains no DX11 renderer yet.
