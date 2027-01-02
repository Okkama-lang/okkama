#!/usr/bin/env bash
# The version of a build that starts now (#1971).
#
#     gh release list … | tools/build-version.sh                        # a nightly
#     cat ~/.local/lib/okkama/VERSION | tools/build-version.sh          # a local installation
#
# A stable version is the one in okkama-rs/Cargo.toml. A build of the unstable line (an odd minor, X.Y.0) is named by
# its day and its number on that day: 0.13-20270102-1. The standard input has the names that are taken, one per line in
# any form that ends a number as the version does (0.13-20270102-1, okkama-nightly-20270102-1, a package's file name).
# Pass the result to the build as OKKAMA_BUILD_VERSION (crates/okkama-build-info).
set -euo pipefail

ROOT="$(cd -P "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/okkama-rs/Cargo.toml" | head -1)"
if [[ ! "$version" =~ ^([0-9]+\.[0-9]*[13579])\.0$ ]]; then
    echo "$version"
    exit
fi
line="${BASH_REMATCH[1]}"
day="$(date +%Y%m%d)"
taken="$(sed -nE "s/.*-$day-([0-9]+)([^0-9].*)?\$/\1/p" | sort -n | tail -1)"
echo "$line-$day-$((10#${taken:-0} + 1))"
