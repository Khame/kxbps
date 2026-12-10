#!/bin/sh
# SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Runs the gate inside a Void image. The workspace is mounted at /work.
# Root installs the packages and drops to the runner's uid; the checks
# never run as root, because permission tests must see ordinary access.

set -eu

if [ "$(id -u)" -eq 0 ]; then
	: "${HOST_UID:?HOST_UID is required}"
	: "${HOST_GID:?HOST_GID is required}"

	echo "==> installing build dependencies"
	xbps-install -Syu -y \
		git python3 reuse gettext pkgconf libzstd-devel lld \
		rust cargo gcc shadow util-linux \
		qt6-base qt6-declarative-host-tools \
		qt6-base-devel qt6-declarative-devel \
		kf6-kirigami-devel kf6-ki18n-devel kf6-kstatusnotifieritem-devel \
		kf6-qqc2-desktop-style qt6-svg kf6-sonnet

	groupadd -g "$HOST_GID" builder 2>/dev/null || true
	useradd -u "$HOST_UID" -g "$HOST_GID" -m -s /bin/sh builder 2>/dev/null || true
	exec su builder -c 'cd /work && sh .github/scripts/gate-in-container.sh'
fi

echo "==> build"
cargo build --locked

echo "==> test"
cargo test --workspace --locked

echo "==> test (release)"
cargo test --workspace --release --locked

echo "==> clippy"
cargo clippy --workspace --all-targets --locked -- -D warnings

echo "==> format"
cargo fmt --all --check

echo "==> QML tests"
kxbps-qt/tests/qml/run.sh

echo "==> translation catalogs"
scripts/extract-i18n.sh

echo "==> release script tests"
python3 packaging/void/test_verify_release.py

echo "==> offscreen start"
tmp=$(mktemp -d)
mkdir -p "$tmp/data" "$tmp/config" "$tmp/cache" "$tmp/runtime"
chmod 700 "$tmp/runtime"
set +e
XDG_DATA_HOME="$tmp/data" XDG_CONFIG_HOME="$tmp/config" \
	XDG_CACHE_HOME="$tmp/cache" XDG_RUNTIME_DIR="$tmp/runtime" \
	DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent \
	XDG_CURRENT_DESKTOP=KDE \
	QT_QPA_PLATFORM=offscreen timeout 5 ./target/debug/kxbps 2>"$tmp/err"
rc=$?
set -e
test "$rc" -eq 124
if grep -v 'kf.statusnotifieritem: KDE platform plugin is loaded but SNI unavailable' "$tmp/err" | grep -q .; then
	cat "$tmp/err"
	rm -rf "$tmp"
	exit 1
fi
rm -rf "$tmp"
