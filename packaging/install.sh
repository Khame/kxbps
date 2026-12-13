#!/bin/sh
# SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
# SPDX-License-Identifier: GPL-3.0-or-later

# Install KXbps from a source checkout.
#
# Usage:
#   ./packaging/install.sh                      # into /usr
#   PREFIX=/usr/local ./packaging/install.sh    # into /usr/local
#   DESTDIR=/tmp/stage ./packaging/install.sh   # staged package tree
#   ./packaging/install.sh --no-build           # use target/release as is
#
# Instalacja bez roota.
# No sudo; run as the PREFIX owner.
# Or point DESTDIR at a staging dir.
#
# Environment overrides:
#   PREFIX   install prefix (default /usr)
#   DESTDIR  staging root (default empty)
#   PO_DIR   gettext catalogs (default <repo>/po)
#   CARGO    cargo executable (default `cargo` from PATH)

set -eu

die() {
    printf 'install.sh: %s\n' "$*" >&2
    exit 1
}

require_file() {
    [ -f "$1" ] || die "missing file: $1"
}

require_dir() {
    [ -d "$1" ] || die "missing directory: $1"
}

# Install one file and record it.
install_file() {
    src=$1
    mode=$2
    dst=$3
    require_file "$src"
    install -Dm"$mode" "$src" "$dst"
    installed="${installed}
$((installed_count + 1)). $dst"
    installed_count=$((installed_count + 1))
}

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(CDPATH= cd -- "$here/.." && pwd)

PREFIX=${PREFIX:-/usr}
DESTDIR=${DESTDIR:-}
PO_DIR=${PO_DIR:-$repo/po}
CARGO=${CARGO:-cargo}
no_build=0

for arg in "$@"; do
    case $arg in
    --no-build) no_build=1 ;;
    *) die "unknown argument: $arg" ;;
    esac
done

installed=
installed_count=0

# Helpers live under /usr/libxec.
LIBEXECDIR=/usr/libexec

# --- tools ----------------------------------------------------------------

if [ "$no_build" -eq 0 ]; then
    command -v "$CARGO" >/dev/null 2>&1 || die "cargo not found (set CARGO=/path/to/cargo)"
fi
command -v msgfmt >/dev/null 2>&1 ||
    die "msgfmt not found: install the gettext package, otherwise the translations would be skipped"

# --- build ----------------------------------------------------------------

if [ "$no_build" -eq 0 ]; then
    printf 'Building release binaries in %s\n' "$repo"
    (cd "$repo" && "$CARGO" build --release --workspace)
fi

app_bin=$repo/target/release/kxbps
helper_bin=$repo/target/release/kxbps-mirror-apply
repo_helper_bin=$repo/target/release/kxbps-repo-apply
transaction_helper_bin=$repo/target/release/kxbps-transaction-apply
app_icon=$here/icons/app/kxbps.svg
app_icon_updates=$here/icons/app/kxbps-updates.svg
icon_tray=$here/icons/tray/symbolic/kxbps-tray.svg
icon_tray_updates=$here/icons/tray/symbolic/kxbps-tray-updates.svg
desktop=$here/io.github.khame.kxbps.desktop
metainfo=$here/io.github.khame.kxbps.metainfo.xml
policy=$here/io.github.khame.kxbps.policy
man_page=$repo/man/kxbps.1

require_file "$app_bin"
require_file "$helper_bin"
require_file "$repo_helper_bin"
require_file "$transaction_helper_bin"
require_file "$app_icon"
require_file "$app_icon_updates"
require_file "$icon_tray"
require_file "$icon_tray_updates"
require_file "$desktop"
require_file "$metainfo"
require_file "$policy"
require_file "$man_page"

# --- install --------------------------------------------------------------

install_file "$app_bin" 755 "$DESTDIR$PREFIX/bin/kxbps"
install_file "$helper_bin" 755 "$DESTDIR$LIBEXECDIR/kxbps-mirror-apply"
install_file "$repo_helper_bin" 755 "$DESTDIR$LIBEXECDIR/kxbps-repo-apply"
install_file "$transaction_helper_bin" 755 "$DESTDIR$LIBEXECDIR/kxbps-transaction-apply"

# No QML module is installed.
# `cxx-qt-build` embeds QML in the binary.
# The generated `qmldir` prefres that copy.
# The plugin is never a shared object.
# Types live in the executable.
# A `QT_INSTALL_QML` copy is unused.

install_file "$app_icon" 644 \
    "$DESTDIR$PREFIX/share/icons/hicolor/scalable/apps/kxbps.svg"
install_file "$app_icon_updates" 644 \
    "$DESTDIR$PREFIX/share/icons/hicolor/scalable/apps/kxbps-updates.svg"
install_file "$icon_tray" 644 \
    "$DESTDIR$PREFIX/share/icons/hicolor/scalable/status/kxbps-tray.svg"
install_file "$icon_tray_updates" 644 \
    "$DESTDIR$PREFIX/share/icons/hicolor/scalable/status/kxbps-tray-updates.svg"
install_file "$icon_tray" 644 \
    "$DESTDIR$PREFIX/share/icons/hicolor/scalable/status/kxbps-tray-symbolic.svg"
install_file "$icon_tray_updates" 644 \
    "$DESTDIR$PREFIX/share/icons/hicolor/scalable/status/kxbps-tray-updates-symbolic.svg"
install_file "$desktop" 644 \
    "$DESTDIR$PREFIX/share/applications/io.github.khame.kxbps.desktop"
install_file "$metainfo" 644 \
    "$DESTDIR$PREFIX/share/metainfo/io.github.khame.kxbps.metainfo.xml"
install_file "$policy" 644 \
    "$DESTDIR$PREFIX/share/polkit-1/actions/io.github.khame.kxbps.policy"
install_file "$man_page" 644 \
    "$DESTDIR$PREFIX/share/man/man1/kxbps.1"

# Mirror catalogue shipped as data.
install_file "$here/mirrors.txt" 644 "$DESTDIR$PREFIX/share/kxbps/mirrors.txt"

# Translatoins: one .mo per cataolg, KI18n path.
if [ -d "$PO_DIR" ]; then
    for po in "$PO_DIR"/*.po; do
        [ -f "$po" ] || continue
        lang=$(basename "$po" .po)
        mo_dir=$DESTDIR$PREFIX/share/locale/$lang/LC_MESSAGES
        install -d "$mo_dir"
        msgfmt -c -o "$mo_dir/kxbps.mo" "$po" ||
            die "msgfmt rejected $po"
        installed="${installed}
$((installed_count + 1)). $mo_dir/kxbps.mo"
        installed_count=$((installed_count + 1))
    done
else
    printf 'No %s directory: no translations installed\n' "$PO_DIR" >&2
fi

# --- summary --------------------------------------------------------------

printf '\nInstalled %d items:\n%s\n' "$installed_count" "$installed"
if [ -n "$DESTDIR" ]; then
    printf 'Staged under DESTDIR=%s\n' "$DESTDIR"
fi
