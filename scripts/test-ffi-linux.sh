#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# Use an explicit directory so Cargo configuration cannot redirect the library.
export CARGO_TARGET_DIR="$PWD/target"
cargo test --workspace --offline
cargo build --offline -p mstya-ffi
mkdir -p target/ffi-smoke
# Linux Rust staticlib system dependencies. CXX can select g++ or clang++.
"${CXX:-c++}" -std=c++20 -O2 -Wall -Wextra -Werror -pthread \
    -Iinclude tests/ffi_smoke.cpp target/debug/libmstya_ffi.a \
    -ldl -lm -lrt -lutil -o target/ffi-smoke/ffi_smoke
target/ffi-smoke/ffi_smoke
