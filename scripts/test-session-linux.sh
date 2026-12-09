#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
export CARGO_TARGET_DIR="$PWD/target"
cargo build --offline -p mstya-ffi
mkdir -p target/session-smoke
"${CXX:-c++}" -std=c++20 -O2 -Wall -Wextra -Werror -pthread \
    -Iinclude -Ibridge/skse/src bridge/skse/tests/session_smoke.cpp \
    target/debug/libmstya_ffi.a -ldl -lm -lrt -lutil -o target/session-smoke/session_smoke
target/session-smoke/session_smoke
