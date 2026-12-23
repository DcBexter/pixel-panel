#!/bin/sh
# Baut .deb und .tar.gz aus target/release und target/LIZENZEN.txt (tools/lizenzen.py).
# Aufruf: packaging/linux.sh 0.1.0
set -eu
version=${1:?Version fehlt}
cd "$(dirname "$0")/.."
from=${FROM:-target/release}
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
chmod 755 "$root"

install -Dm755 "$from/pixel-panel" "$root/usr/bin/pixel-panel"
for plugin in svg effects; do
  install -Dm644 "$from/libpixel_panel_$plugin.so" "$root/usr/lib/pixel-panel/Plugins/libpixel_panel_$plugin.so"
done
install -Dm644 packaging/icon.png "$root/usr/share/icons/hicolor/256x256/apps/pixel-panel.png"
install -Dm644 packaging/icon.svg "$root/usr/share/icons/hicolor/scalable/apps/pixel-panel.svg"
install -Dm644 packaging/pixel-panel.desktop "$root/usr/share/applications/pixel-panel.desktop"
install -Dm644 LICENSE "$root/usr/share/doc/pixel-panel/copyright"
install -Dm644 target/LIZENZEN.txt "$root/usr/share/doc/pixel-panel/LIZENZEN.txt"
mkdir -p dist
tar -C "$root/usr" --owner=0 --group=0 -czf "dist/Pixel-Panel-Linux-x86_64.tar.gz" bin lib share

# Fenster- und Grafikbibliotheken lädt das Programm erst beim Start, ldd zeigt sie nicht.
mkdir "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<CONTROL
Package: pixel-panel
Version: $version
Architecture: amd64
Maintainer: DcBexter <2346602+DcBexter@users.noreply.github.com>
Section: graphics
Priority: optional
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: libc6 (>= 2.39), libgcc-s1, libwayland-client0, libwayland-cursor0, libwayland-egl1, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcursor1, libxi6, libegl1, libvulkan1
Recommends: mesa-vulkan-drivers, xdg-utils, xdg-desktop-portal, libglib2.0-bin, cups-client, pkexec
Description: Fast picture viewer, editor and converter
CONTROL
dpkg-deb --root-owner-group --build "$root" "dist/Pixel-Panel-Linux-amd64.deb"
