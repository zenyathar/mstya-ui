#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
mkdir -p target/anatomy-smoke
"${CXX:-c++}" -std=c++20 -O2 -Wall -Wextra -Werror \
    -Ibridge/skse/src bridge/skse/tests/anatomy_smoke.cpp -o target/anatomy-smoke/anatomy_smoke
target/anatomy-smoke/anatomy_smoke
"${CXX:-c++}" -std=c++20 -O2 -Wall -Wextra -Werror \
    -Ibridge/skse/src bridge/skse/tests/anatomy_deep_smoke.cpp -o target/anatomy-smoke/anatomy_deep_smoke
target/anatomy-smoke/anatomy_deep_smoke
