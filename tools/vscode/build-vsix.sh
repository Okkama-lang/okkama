#!/usr/bin/env bash
# Builds the VS Code extension (vscode-okkama) into one platform-independent VSIX (#1398).
#
#     tools/vscode/build-vsix.sh OUT.vsix [--test]
#
# Every Node package comes from a lockfile (`npm ci`, install scripts off): the extension's runtime and test
# dependencies from vscode-okkama/package-lock.json, vsce from tools/vscode/package-lock.json. With --test the
# editor tests run first (grammar checks, TextMate tokenization). The VSIX bundles only the extension's production
# packages; tools/vscode/check-vsix.py checks it afterwards. `make vscode` and packages.yml both build through here.
set -euo pipefail

usage() { echo "usage: $0 OUT.vsix [--test]" >&2; exit 2; }
[[ $# -ge 1 ]] || usage
out="$1"; shift
test=0
for arg in "$@"; do
    case "$arg" in
        --test) test=1 ;;
        *) usage ;;
    esac
done

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
mkdir -p "$(dirname "$out")"
out="$(cd "$(dirname "$out")" && pwd)/$(basename "$out")"

# vsce 4 loads ES modules with require(), which Node has without a flag since 22.12.
node -e 'const [a, b] = process.versions.node.split(".").map(Number);
  if (a < 22 || (a === 22 && b < 12)) { console.error(`Node ${process.versions.node}: 22.12 or later needed`); process.exit(1); }'
npm_ci() { (cd "$1" && npm ci --ignore-scripts --no-audit --no-fund --loglevel=error); }
npm_ci "$root/tools/vscode"
npm_ci "$root/vscode-okkama"

cd "$root/vscode-okkama"
if [[ $test == 1 ]]; then
    npm test
    npm run test:tokens
    npm run test:debug
fi
rm -f "$out"
# Issue numbers in the README and CHANGELOG stay as written (vsce would link only some of them).
"$root/tools/vscode/node_modules/.bin/vsce" package --no-update-package-json --no-gitHubIssueLinking \
    --no-gitLabIssueLinking --out "$out" < /dev/null
python3 "$root/tools/vscode/check-vsix.py" "$out" --source "$root/vscode-okkama"
