#!/usr/bin/env bash
#
# Проверяет, что пакет Okkama ставит тексты лицензий из tools/package-licenses.txt
# байт в байт как в репозитории (#1340). Отсутствие или расхождение — выход 1.
#
#     tools/check-installed-license.sh dist DIR         # все пакеты в DIR (tar.gz, symbols, .pkg, .deb, .rpm)
#     tools/check-installed-license.sh archive F.tar.gz # в архиве и после install.sh --prefix (env -i, чистый HOME)
#     tools/check-installed-license.sh pkg F.pkg        # payload .pkg (macOS): /usr/local/share/doc/okkama
#     tools/check-installed-license.sh deb F.deb        # /usr/share/doc/okkama/copyright: все тексты подряд
#     tools/check-installed-license.sh rpm F.rpm        # /usr/share/licenses/okkama, флаг %license
#     tools/check-installed-license.sh symbols F-symbols.tar.gz  # рядом с бинарниками, без install.sh (#1341)
#     tools/check-installed-license.sh prefix DIR       # установленный префикс: DIR/share/doc/okkama
#     tools/check-installed-license.sh deb-root /       # система после dpkg -i
#     tools/check-installed-license.sh rpm-root /       # система после rpm -i
#
# Нужны bash, tar и cmp или sha256sum/shasum; для .pkg — pkgutil, для .deb — dpkg-deb или ar,
# для .rpm — rpm2cpio и cpio или bsdtar (флаг %license проверяется, если есть rpm).

set -euo pipefail
export LC_ALL=C

ROOT="$(cd -P "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MANIFEST="$ROOT/tools/package-licenses.txt"
FAILED=0

fail() { echo "check-installed-license: $*" >&2; FAILED=1; }

digest() {
    if command -v sha256sum >/dev/null 2>&1; then sha256sum < "$1"; else shasum -a 256 < "$1"; fi
}

same() {
    if command -v cmp >/dev/null 2>&1; then cmp -s "$1" "$2"; else [[ "$(digest "$1")" == "$(digest "$2")" ]]; fi
}

# The manifest as "source name" lines.
entries() {
    local source name
    while read -r source name; do
        [[ -z "$source" || "$source" == \#* ]] && continue
        printf '%s %s\n' "$source" "$name"
    done < "$MANIFEST"
}

# check_dir WHAT DIR: every manifest text in DIR under its name.
check_dir() {
    local what="$1" dir="$2" source name
    while read -r source name; do
        if [[ ! -f "$dir/$name" ]]; then
            fail "$what: $dir/$name is missing ($source)"
        elif ! same "$ROOT/$source" "$dir/$name"; then
            fail "$what: $dir/$name differs from $source"
        else
            echo "ok   $what: $name = $source"
        fi
    done < <(entries)
}

# check_copyright WHAT DIR: Debian's DIR/copyright is the manifest texts concatenated in order, and nothing else
# from the manifest lies beside it.
check_copyright() {
    local what="$1" dir="$2" expected source name
    expected="$(scratch)/copyright"
    while read -r source name; do
        cat "$ROOT/$source" >> "$expected"
        if [[ -e "$dir/$name" ]]; then fail "$what: $dir/$name duplicates a text of copyright"; fi
    done < <(entries)
    if [[ ! -f "$dir/copyright" ]]; then
        fail "$what: $dir/copyright is missing"
    elif ! same "$expected" "$dir/copyright"; then
        fail "$what: $dir/copyright differs from the texts of tools/package-licenses.txt"
    else
        echo "ok   $what: copyright = $(entries | cut -d' ' -f1 | tr '\n' ' ')"
    fi
    rm -rf "$(dirname "$expected")"
}

scratch() { mktemp -d "${TMPDIR:-/tmp}/okkama-license.XXXXXX"; }

check_archive() {
    local file="$1" tmp top
    tmp="$(scratch)"
    tar -C "$tmp" -xzf "$file"
    top="$(find "$tmp" -mindepth 1 -maxdepth 1 -type d | head -1)"
    if [[ -z "$top" ]]; then fail "$file: empty archive"; rm -rf "$tmp"; return; fi
    if ! same "$ROOT/LICENSE" "$top/LICENSE"; then fail "$file: LICENSE at the top differs or is missing"; fi
    check_dir "$(basename "$file") tree" "$top/share/doc/okkama"
    # A clean installation: no inherited environment, an empty HOME, a prefix nothing else wrote to.
    mkdir -p "$tmp/home"
    env -i HOME="$tmp/home" PATH=/usr/bin:/bin bash "$top/install.sh" --prefix "$tmp/prefix" >/dev/null
    check_dir "install.sh --prefix" "$tmp/prefix/share/doc/okkama"
    env -i HOME="$tmp/home" PATH=/usr/bin:/bin bash "$tmp/prefix/lib/okkama/uninstall.sh" >/dev/null
    if [[ -e "$tmp/prefix/share/doc/okkama" ]]; then fail "$file: uninstall.sh leaves share/doc/okkama"; fi
    rm -rf "$tmp"
}

# The symbols archive (#1109) holds the unstripped binaries and the licence texts beside them, nothing to install.
check_symbols() {
    local file="$1" tmp top
    tmp="$(scratch)"
    tar -C "$tmp" -xzf "$file"
    top="$(find "$tmp" -mindepth 1 -maxdepth 1 -type d | head -1)"
    if [[ -z "$top" ]]; then fail "$file: empty archive"; rm -rf "$tmp"; return; fi
    check_dir "$(basename "$file")" "$top"
    rm -rf "$tmp"
}

check_pkg() {
    local file="$1" tmp
    command -v pkgutil >/dev/null 2>&1 || { fail "$file: checking a .pkg needs pkgutil (macOS)"; return; }
    tmp="$(scratch)"
    pkgutil --expand-full "$file" "$tmp/x" >/dev/null
    check_dir "$(basename "$file") payload" "$tmp/x/Payload/usr/local/share/doc/okkama"
    rm -rf "$tmp"
}

check_deb() {
    local file="$1" tmp data
    tmp="$(scratch)"
    mkdir -p "$tmp/root"
    if command -v dpkg-deb >/dev/null 2>&1; then
        dpkg-deb -x "$file" "$tmp/root"
    else
        (cd "$tmp" && ar x "$file")
        data="$(find "$tmp" -maxdepth 1 -name 'data.tar*' | head -1)"
        tar -C "$tmp/root" -xf "$data"
    fi
    check_copyright "$(basename "$file")" "$tmp/root/usr/share/doc/okkama"
    rm -rf "$tmp"
}

check_rpm() {
    local file="$1" tmp source name flags
    tmp="$(scratch)"
    mkdir -p "$tmp/root"
    if command -v rpm2cpio >/dev/null 2>&1 && command -v cpio >/dev/null 2>&1; then
        rpm2cpio "$file" | (cd "$tmp/root" && cpio -idm --quiet)
    elif tar --version 2>/dev/null | grep -q bsdtar; then
        tar -C "$tmp/root" -xf "$file"
    else
        fail "$file: reading a .rpm needs rpm2cpio and cpio, or bsdtar"
        rm -rf "$tmp"
        return
    fi
    check_dir "$(basename "$file")" "$tmp/root/usr/share/licenses/okkama"
    if command -v rpm >/dev/null 2>&1; then
        flags="$(rpm -qp --qf '[%{FILEFLAGS:fflags} %{FILENAMES}\n]' "$file")"
        while read -r source name; do
            if ! grep -q "^[a-z]*l[a-z]* /usr/share/licenses/okkama/$name\$" <<< "$flags"; then
                fail "$(basename "$file"): /usr/share/licenses/okkama/$name is not marked %license"
            fi
        done < <(entries)
    else
        echo "note $(basename "$file"): no rpm here, the %license flag is not checked"
    fi
    rm -rf "$tmp"
}

kind="${1:-}"
target="${2:-}"
[[ -n "$kind" && -n "$target" ]] || { sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }
if [[ -d "$target" ]]; then
    target="$(cd -P "$target" && pwd)"
else
    target="$(cd -P "$(dirname "$target")" && pwd)/$(basename "$target")"
fi

case "$kind" in
    prefix) check_dir "prefix $target" "$target/share/doc/okkama" ;;
    deb-root) check_copyright "dpkg -i" "${target%/}/usr/share/doc/okkama" ;;
    rpm-root) check_dir "rpm -i" "${target%/}/usr/share/licenses/okkama" ;;
    archive) check_archive "$target" ;;
    symbols) check_symbols "$target" ;;
    pkg) check_pkg "$target" ;;
    deb) check_deb "$target" ;;
    rpm) check_rpm "$target" ;;
    dist)
        found=0
        for file in "$target"/*.tar.gz "$target"/*.pkg "$target"/*.deb "$target"/*.rpm; do
            [[ -f "$file" ]] || continue
            case "$file" in
                *-symbols.tar.gz) check_symbols "$file" ;;
                *.tar.gz) check_archive "$file" ;;
                *.pkg) check_pkg "$file" ;;
                *.deb) check_deb "$file" ;;
                *.rpm) check_rpm "$file" ;;
            esac
            found=$((found + 1))
        done
        [[ $found -gt 0 ]] || fail "no packages in $target"
        ;;
    *) echo "check-installed-license: unknown kind $kind" >&2; exit 2 ;;
esac

if [[ $FAILED -ne 0 ]]; then exit 1; fi
echo "check-installed-license: $kind $target: every licence text is in place"
