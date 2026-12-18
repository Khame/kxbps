#!/bin/sh
# SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Builds kxbps from a tag inside a Void container and leaves the .xbps
# in /work/out. It never signs or publishes.

set -eu

: "${REF:?REF is required}"
: "${ARCH:?ARCH is required}"
: "${HOST_UID:?HOST_UID is required}"
: "${HOST_GID:?HOST_GID is required}"

case "$REF" in
	v*) ;;
	*)
		echo "package: expected a v* tag, got '$REF'" >&2
		exit 2
		;;
esac
version=${REF#v}

echo "==> installing tools"
xbps-install -Syu -y git curl bash sudo shadow

echo "==> creating the build user"
groupadd -r xbuilder 2>/dev/null || true
groupadd -g "$HOST_GID" builder 2>/dev/null || true
useradd -u "$HOST_UID" -g "$HOST_GID" -G xbuilder -m -s /bin/sh builder 2>/dev/null || true
echo 'builder ALL=(ALL) NOPASSWD: ALL' >/etc/sudoers.d/builder

echo "==> cloning void-packages"
git clone --depth 1 https://github.com/void-linux/void-packages /void-packages
mkdir -p /void-packages/hostdir /cache/cargo /cache/repocache
chown -R builder:builder /cache
ln -sfn /cache/cargo /void-packages/hostdir/cargo
ln -sfn /cache/repocache "/void-packages/hostdir/repocache-$ARCH"
# uunshare cannot create a user namespace on the runner; uchroot is setuid
# root and only needs the xbuilder group, as upstream CI uses it.
echo XBPS_CHROOT_CMD=uchroot >>/void-packages/etc/conf

echo "==> fetching the kxbps template"
git clone --depth 1 --filter=blob:none --sparse https://github.com/Khame/void-packages /template
git -C /template sparse-checkout set srcpkgs/kxbps
cp -a /template/srcpkgs/kxbps /void-packages/srcpkgs/kxbps

echo "==> pinning the template to $REF"
archive="https://github.com/Khame/kxbps/archive/refs/tags/${REF}.tar.gz"
checksum=$(curl -fsSL "$archive" | sha256sum | cut -d' ' -f1)
template=/void-packages/srcpkgs/kxbps/template
sed -i "s/^version=.*/version=$version/" "$template"
sed -i "s|^distfiles=.*|distfiles=\"$archive\"|" "$template"
sed -i "s/^checksum=.*/checksum=$checksum/" "$template"

echo "==> handing the tree to builder"
chown -R builder:builder /void-packages

echo "==> bootstrapping the masterdir"
sudo -u builder -H sh -c 'cd /void-packages && ./xbps-src binary-bootstrap'
# The chroot bind-mounts hostdir without submounts; /cache has to exist
# inside the masterdir for the hostdir symlinks to resolve there.
mkdir -p "/void-packages/masterdir-$ARCH/cache"
mount --bind /cache "/void-packages/masterdir-$ARCH/cache"

echo "==> building and checking kxbps"
mkdir -p /work/out
log=/work/out/build.log
# The redirect runs as root on purpose: the log is chowned below.
# shellcheck disable=SC2024
if ! sudo -u builder -H sh -c 'cd /void-packages && ./xbps-src -1 -Q pkg kxbps' >"$log" 2>&1; then
	cat "$log"
	exit 1
fi
grep -q 'test result:' "$log" || {
	echo "package: the check stage did not run any tests" >&2
	cat "$log"
	exit 1
}

echo "==> collecting the packages"
cp /void-packages/hostdir/binpkgs/*.xbps /work/out/
chown -R "$HOST_UID:$HOST_GID" /work/out
ls -l /work/out
