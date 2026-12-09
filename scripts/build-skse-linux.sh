#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
root="$PWD"
: "${COMMONLIB_ROOT:=$HOME/Projects/MSTYA/CommonLibSSE-NG-mstya-v7.5.4}"
: "${XWIN_SYSROOT:=$HOME/xwin-out}"
: "${MSTYA_DEPS_PREFIX:=$HOME/Projects/skse-dev/cno-reload-fix/build-linux/vcpkg_installed/x64-windows-clangcl}"
: "${MSTYA_BUILD_DIR:=$root/build-skse}"
: "${JOBS:=4}"
for cmd in cargo rustc git cmake ninja clang-cl lld-link; do command -v "$cmd" >/dev/null; done
pin=c5424463bba9af0d75cde8640ba7ddd4cacb9e39
if [[ ! -d "$COMMONLIB_ROOT" ]] || [[ "$(git -C "$COMMONLIB_ROOT" rev-parse HEAD 2>/dev/null || true)" != "$pin" ]]; then
    echo "Expected CommonLibSSE-NG v7.5.4 at $COMMONLIB_ROOT" >&2
    echo "See docs/skse-alpha2.md (clone the pinned checkout separately)." >&2
    exit 1
fi
if [[ -n "$(git -C "$COMMONLIB_ROOT" status --porcelain --untracked-files=no)" ]]; then
    echo 'CommonLib has tracked modifications or changed submodules; refusing mixed source build.' >&2; exit 1
fi
[[ -d "$XWIN_SYSROOT" ]] || { echo "Missing xwin sysroot: $XWIN_SYSROOT" >&2; exit 1; }
[[ -d "$MSTYA_DEPS_PREFIX/include" ]] || { echo "Missing MSVC dependency prefix: $MSTYA_DEPS_PREFIX" >&2; exit 1; }
[[ -f "$MSTYA_DEPS_PREFIX/include/rapidcsv.h" ]] || { echo 'Missing rapidcsv.h in dependency prefix' >&2; exit 1; }
mkdir -p "$MSTYA_BUILD_DIR"
MSTYA_BUILD_DIR="$(realpath "$MSTYA_BUILD_DIR")"
COMMONLIB_ROOT="$(realpath "$COMMONLIB_ROOT")"
MSTYA_DEPS_PREFIX="$(realpath "$MSTYA_DEPS_PREFIX")"
XWIN_SYSROOT="$(realpath "$XWIN_SYSROOT")"
export XWIN_SYSROOT
# Avoid inherited GNU flags and static CRT. The final DLL uses dynamic MSVC CRT.
export CARGO_TARGET_DIR="$MSTYA_BUILD_DIR/rust-target"
unset CARGO_ENCODED_RUSTFLAGS
export RUSTFLAGS='-C target-feature=-crt-static -C debuginfo=1'
export CARGO_TERM_COLOR=never
cargo rustc --offline --release --manifest-path graphics/Cargo.toml --target x86_64-pc-windows-msvc \
    -p mstya-render-dx11 --lib -- --print=native-static-libs 2>&1 | tee "$MSTYA_BUILD_DIR/rust-graphics-build.log"
rustlib="$CARGO_TARGET_DIR/x86_64-pc-windows-msvc/release/mstya_render_dx11.lib"
[[ -f "$rustlib" ]] || { echo "Missing Rust staticlib: $rustlib" >&2; exit 1; }
libs="$(sed -n 's/^.*native-static-libs: //p' "$MSTYA_BUILD_DIR/rust-graphics-build.log" | tail -n 1)"
if [[ -z "$libs" ]]; then
    # Cargo can omit compiler notes on a cache hit. Reuse only the list from
    # an earlier invocation with the same compiler and flags in this build tree.
    [[ -f "$MSTYA_BUILD_DIR/rust-graphics-native-libs.txt" && -f "$MSTYA_BUILD_DIR/rust-graphics-version.txt" ]] &&
      [[ "$(cat "$MSTYA_BUILD_DIR/rust-graphics-version.txt")" == "$(rustc -Vv)" ]] || {
        echo 'No native-static-libs output: use a fresh MSTYA_BUILD_DIR.' >&2; exit 1;
    }
    libs="$(cat "$MSTYA_BUILD_DIR/rust-graphics-native-libs.txt")"
fi
read -r -a libarray <<< "$libs"
for lib in "${libarray[@]}"; do
    # rustc also reports the dynamic MSVC CRT as a linker directive.
    if [[ "${lib,,}" == /defaultlib:msvcrt ]]; then
        continue
    fi
    [[ "$lib" =~ ^[A-Za-z0-9_.-]+\.lib$ ]] || { echo "Unexpected rustc link argument: $lib" >&2; exit 1; }
done
printf '%s\n' "$libs" > "$MSTYA_BUILD_DIR/rust-graphics-native-libs.txt"
rustc -Vv > "$MSTYA_BUILD_DIR/rust-graphics-version.txt"
native_libs="$(IFS=';'; echo "${libarray[*]}")"
# Reuse only dependency libraries from the CNO prefix; no CommonLib headers/lib
# are obtained through find_package. CommonLib is built from its pinned source.
cmake -S bridge/skse -B "$MSTYA_BUILD_DIR" -G Ninja \
    -DCMAKE_TOOLCHAIN_FILE="$COMMONLIB_ROOT/cmake/toolchain-linux-clangcl.cmake" \
    -DXWIN_SYSROOT="$XWIN_SYSROOT" \
    -DCMAKE_BUILD_TYPE=RelWithDebInfo \
    -DCMAKE_PREFIX_PATH="$MSTYA_DEPS_PREFIX" \
    -DCMAKE_FIND_PACKAGE_PREFER_CONFIG=ON \
    -DRAPIDCSV_INCLUDE_DIRS="$MSTYA_DEPS_PREFIX/include" \
    -DMSTYA_COMMONLIB_ROOT="$COMMONLIB_ROOT" \
    -DMSTYA_RUST_LIB="$rustlib" \
    -DMSTYA_RUST_NATIVE_LIBS="$native_libs" 2>&1 | tee "$MSTYA_BUILD_DIR/configure.log"
cmake --build "$MSTYA_BUILD_DIR" --target mstya-session-test mstya-present-test --parallel "$JOBS" 2>&1 | tee "$MSTYA_BUILD_DIR/session-build.log"
if [[ "${1:-}" == --smoke-only ]]; then
    echo "Built session and Present smoke tests in $MSTYA_BUILD_DIR; run both with Wine before the full build."
    exit 0
fi
cmake --build "$MSTYA_BUILD_DIR" --target MSTYAUI --parallel "$JOBS" 2>&1 | tee "$MSTYA_BUILD_DIR/plugin-build.log"
[[ -f "$MSTYA_BUILD_DIR/MSTYAUI.dll" ]]
echo "Built $MSTYA_BUILD_DIR/MSTYAUI.dll (not deployed)"
