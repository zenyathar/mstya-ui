#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
"${CXX:-c++}" -std=c++20 -Wall -Wextra -Werror -pthread -Ibridge/skse/src bridge/skse/tests/present_gate_smoke.cpp -o "$tmp/test"
"$tmp/test"
