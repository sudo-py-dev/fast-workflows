#!/usr/bin/env bash
# Package a native release binary: build-deb.sh <version> <bin-dir> <out-dir>
set -euo pipefail

version="${1:?pass the release version}"
bin="${2:?pass the binary directory}"
out="${3:?pass the output directory}"
repo="$(cd "$(dirname "$0")/../.." && pwd)"
arch="$(dpkg --print-architecture)"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
root="$stage/debian/fast-workflows"

install -Dm755 "$bin/fast-workflows" "$root/usr/bin/fast-workflows"
install -Dm644 "$repo/packaging/linux/fast-workflows.desktop" "$root/usr/share/applications/fast-workflows.desktop"
install -Dm644 "$repo/ui/assets/fast-workflows.svg" "$root/usr/share/icons/hicolor/scalable/apps/fast-workflows.svg"
install -Dm644 "$repo/LICENSE" "$root/usr/share/doc/fast-workflows/copyright"
install -Dm644 "$repo/README.md" "$root/usr/share/doc/fast-workflows/README.md"

size="$(du -sk "$root" | cut -f1)"
mkdir "$root/DEBIAN"
printf 'Source: fast-workflows\n' > "$stage/debian/control"
depends="$(cd "$stage" && dpkg-shlibdeps -O -edebian/fast-workflows/usr/bin/fast-workflows)"
depends="${depends#shlibs:Depends=}"

# Winit loads the display libraries dynamically.
cat > "$root/DEBIAN/control" <<CONTROL
Package: fast-workflows
Version: $version
Section: utils
Priority: optional
Architecture: $arch
Maintainer: sudo-py-dev <sudopydev@gmail.com>
Installed-Size: $size
Depends: $depends, libxkbcommon0, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon-x11-0, libwayland-client0, libwayland-cursor0, libglib2.0-bin, xdg-utils
Recommends: xdg-desktop-portal
Homepage: https://github.com/sudo-py-dev/fast-workflows
Description: Save and reopen groups of applications, folders, files, and links
 Capture items from your desktop or add them manually to create a workspace.
CONTROL

mkdir -p "$out"
dpkg-deb --root-owner-group -Zxz --build "$root" "$out/fast-workflows_${version}_${arch}.deb"
