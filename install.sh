#!/usr/bin/env bash
#
# Установка Okkama (Rust-реализация) из этого репозитория.
#
#     ./install.sh                     # сборка и установка в ~/.local
#     ./install.sh --prefix /opt/okkama
#     ./install.sh --no-build          # установить уже собранное
#     ./install.sh --man-pages        # также установить справочник std в share/man/man3
#     ./install.sh --uninstall         # удалить установку из префикса
#
# Раскладка установки (как у обычного языка):
#
#     <prefix>/bin/okkama                                  компилятор, LSP, fmt, lint
#     <prefix>/bin/sparrow                                 VM байткода Sparrow (.spb)
#     <prefix>/bin/blade                                   менеджер проектов (`blade new`)
#     <prefix>/lib/okkama/std/                             стандартная библиотека
#     <prefix>/lib/okkama/icu-76.1/lib/                    ICU для locale/sorting (если собрана)
#     <prefix>/lib/okkama/uninstall.sh
#
# `okkama` находит std и ICU относительно себя; криптография встроена в Sparrow.
#
# Старые ссылки `okkama` на Perl-версию (`okkama-pl`) в PATH заменяются;
# ссылки, которые может снять только root, печатаются командой `sudo rm`.

set -euo pipefail

ROOT="$(cd -P "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PREFIX="${PREFIX:-$HOME/.local}"
BUILD=1
UNINSTALL=0
MAN_PAGES=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --prefix) PREFIX="$2"; shift 2 ;;
        --prefix=*) PREFIX="${1#--prefix=}"; shift ;;
        --no-build) BUILD=0; shift ;;
        --man-pages) MAN_PAGES=1; shift ;;
        --uninstall) UNINSTALL=1; shift ;;
        -h|--help) sed -n '2,25p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "install.sh: unknown option $1" >&2; exit 2 ;;
    esac
done

PREFIX="${PREFIX%/}"
LIB="$PREFIX/lib/okkama"
BIN="$PREFIX/bin"

say() { printf '==> %s\n' "$*"; }
warn() { printf 'warning: %s\n' "$*" >&2; }

if [[ $UNINSTALL -eq 1 ]]; then
    if [[ -x "$LIB/uninstall.sh" ]]; then
        exec "$LIB/uninstall.sh"
    fi
    echo "install.sh: no Okkama installation in $PREFIX" >&2
    exit 1
fi

case "$(uname -s)" in
    Darwin) OS=macos ;;
    Linux) OS=linux ;;
    *) echo "install.sh: unsupported system $(uname -s)" >&2; exit 1 ;;
esac
case "$(uname -m)" in
    arm64|aarch64) ARCH=aarch64 ;;
    x86_64|amd64) ARCH=x86_64 ;;
    *) ARCH="$(uname -m)" ;;
esac
PLATFORM="$OS-$ARCH"
TARGET="$ROOT/okkama-rs/target/release"

if [[ $BUILD -eq 1 ]]; then
    say "building (make build)"
    # Its own version, of the unstable line the next of this day (#1971).
    OKKAMA_BUILD_VERSION="${OKKAMA_BUILD_VERSION:-$(cat "$LIB/VERSION" 2>/dev/null | "$ROOT/tools/build-version.sh")}"
    export OKKAMA_BUILD_VERSION
    make -C "$ROOT" build
fi

for built in "$TARGET/okkama" "$TARGET/sparrow" "$TARGET/blade"; do
    if [[ ! -f "$built" ]]; then
        echo "install.sh: $built is missing; run without --no-build" >&2
        exit 1
    fi
done

say "installing into $PREFIX"
mkdir -p "$BIN" "$LIB"

# std — копия текущей версии репозитория (лишние старые файлы удаляются).
rsync -a --delete "$ROOT/std/" "$LIB/std/"
# ICU 76.1 для locale/sorting, если собрана (tools/build-icu-collation.sh).
ICU="$ROOT/.runtime/icu-76.1/lib"
if [[ -d "$ICU" ]]; then
    mkdir -p "$LIB/icu-76.1"
    rsync -a --delete "$ICU/" "$LIB/icu-76.1/lib/"
else
    warn "ICU 76.1 is not built: locale/sorting will report unsupported (tools/build-icu-collation.sh)"
fi

# Бинарник: через временный файл и rename — замена работающего файла на месте
# ломает подпись кода на macOS. Ссылка на Perl-версию заменяется файлом.
for tool in okkama sparrow blade; do
    cp "$TARGET/$tool" "$BIN/.$tool.tmp"
    chmod 755 "$BIN/.$tool.tmp"
    rm -f "$BIN/$tool"
    mv -f "$BIN/.$tool.tmp" "$BIN/$tool"
done

# Файлы, которые ставили прежние версии и которые больше не нужны (#1501): install.sh версий 0.1.0–0.5.8 клал сюда
# библиотеку хостовой криптографии, с 0.6.0 она встроена в Sparrow. Удаляются только эти имена, затем пустые каталоги;
# чужие файлы и ссылки остаются, а неудача не мешает установке.
for platform in macos-aarch64 macos-x86_64 linux-aarch64 linux-x86_64; do
    old="$LIB/native/$platform"
    [[ -L "$LIB/native" || -L "$old" || ! -d "$old" ]] && continue
    for file in libokkama_native.dylib libokkama_native.so libokkama_native.dylib.tmp libokkama_native.so.tmp; do
        [[ -f "$old/$file" && ! -L "$old/$file" ]] || continue
        if rm -f "$old/$file" 2>/dev/null; then
            say "removed $old/$file (installed by Okkama 0.5.8 or older, no longer used)"
        else
            warn "$old/$file is no longer used and could not be removed"
        fi
    done
    rmdir "$old" 2>/dev/null || true
done
[[ -L "$LIB/native" ]] || rmdir "$LIB/native" 2>/dev/null || true

if [[ $MAN_PAGES -eq 1 ]]; then
    bash "$ROOT/tools/install-man.sh" "$BIN/okkama" "$LIB/std" "$PREFIX"
fi

VERSION="$("$BIN/okkama" --version | awk 'NR == 1 {print $2}')"
printf '%s\n' "$VERSION" > "$LIB/VERSION"

cat > "$LIB/uninstall.sh" <<EOF
#!/usr/bin/env bash
# Удаляет Okkama $VERSION из $PREFIX (создан install.sh).
set -euo pipefail
rm -f "$BIN/okkama" "$BIN/sparrow" "$BIN/blade"
if [[ -f "$LIB/man-pages.txt" ]]; then
    while IFS= read -r page; do rm -f "$PREFIX/share/man/man3/\$page"; done < "$LIB/man-pages.txt"
fi
rm -rf "$LIB"
echo "Okkama removed from $PREFIX"
EOF
chmod 755 "$LIB/uninstall.sh"

# Ссылки на Perl-версию в PATH.
IFS=: read -r -a DIRS <<< "$PATH"
declare -a ROOT_ONLY=()
for dir in "${DIRS[@]}"; do
    candidate="$dir/okkama"
    [[ "$candidate" == "$BIN/okkama" ]] && continue
    if [[ -L "$candidate" ]] && readlink "$candidate" | grep -q "okkama-pl"; then
        if rm -f "$candidate" 2>/dev/null; then
            say "removed Perl link $candidate"
        else
            ROOT_ONLY+=("$candidate")
        fi
    fi
done
if [[ -L /usr/local/lib/okkama/std ]] && readlink /usr/local/lib/okkama/std | grep -q "$ROOT"; then
    if ! rm -f /usr/local/lib/okkama/std 2>/dev/null; then
        ROOT_ONLY+=("/usr/local/lib/okkama/std")
    fi
fi

say "installed Okkama $VERSION"
"$BIN/okkama" env | sed 's/^/    /'

if [[ ${#ROOT_ONLY[@]} -gt 0 ]]; then
    warn "old links to the Perl version need root to remove:"
    echo "    sudo rm ${ROOT_ONLY[*]}" >&2
fi
case ":$PATH:" in
    *":$BIN:"*) ;;
    *) warn "$BIN is not in PATH; add it: export PATH=\"$BIN:\$PATH\"" ;;
esac
resolved="$(command -v okkama || true)"
if [[ -n "$resolved" && "$resolved" != "$BIN/okkama" ]]; then
    warn "\`okkama\` in PATH is $resolved, not $BIN/okkama"
fi
