#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
"${CXX:-c++}" -std=c++20 -Wall -Wextra -Werror -Ibridge/skse/src bridge/skse/tests/theme_watch_smoke.cpp -o "$tmp/test"
"$tmp/test" "$tmp/MSTYAUI.theme"
