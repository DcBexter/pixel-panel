#!/bin/sh
# Baut .deb, .rpm und .tar.gz aus target/release und target/LIZENZEN.txt (tools/lizenzen.py).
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
# die jüngste Fassung der C-Bibliothek, die Programm und Plugins verlangen
glibc=$(objdump -T "$from/pixel-panel" "$from"/libpixel_panel_*.so | sed -n 's/.*GLIBC_\([0-9.]*\)).*/\1/p' | sort -Vu | tail -1)
echo "glibc $glibc"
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
Homepage: https://github.com/DcBexter/pixel-panel
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: libc6 (>= $glibc), libgcc-s1, libwayland-client0, libwayland-cursor0, libwayland-egl1, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcursor1, libxi6, libegl1, libvulkan1
Recommends: mesa-vulkan-drivers, xdg-utils, xdg-desktop-portal, libglib2.0-bin, cups-client, pkexec | policykit-1, libmpv2 | libmpv1, sane-utils, tesseract-ocr
Description: Fast picture viewer, editor and converter
CONTROL
dpkg-deb --root-owner-group --build "$root" "dist/Pixel-Panel-Linux-amd64.deb"

# Fedora, openSUSE und Verwandte. Namen von Bibliotheken statt Paketen: die heißen überall gleich.
rm -r "$root/DEBIAN"
spec="$root/pixel-panel.spec"
cat > "$spec" <<SPEC
Name: pixel-panel
Version: $version
Release: 1
Summary: Fast picture viewer, editor and converter
License: MIT
URL: https://github.com/DcBexter/pixel-panel
Requires: libwayland-client.so.0()(64bit), libwayland-cursor.so.0()(64bit), libwayland-egl.so.1()(64bit)
Requires: libxkbcommon.so.0()(64bit), libxkbcommon-x11.so.0()(64bit), libX11.so.6()(64bit), libX11-xcb.so.1()(64bit)
Requires: libXcursor.so.1()(64bit), libXi.so.6()(64bit), libEGL.so.1()(64bit), libvulkan.so.1()(64bit)
Recommends: mesa-vulkan-drivers, xdg-utils, xdg-desktop-portal, /usr/bin/gdbus, cups-client, polkit
Recommends: libmpv.so.2()(64bit), /usr/bin/scanimage, /usr/bin/tesseract
%description
Fast picture viewer, editor and converter
%install
cp -a $root/usr %{buildroot}/
%files
/usr/bin/pixel-panel
/usr/lib/pixel-panel
/usr/share/applications/pixel-panel.desktop
/usr/share/icons/hicolor/256x256/apps/pixel-panel.png
/usr/share/icons/hicolor/scalable/apps/pixel-panel.svg
%dir /usr/share/doc/pixel-panel
%license /usr/share/doc/pixel-panel/copyright
%doc /usr/share/doc/pixel-panel/LIZENZEN.txt
SPEC
rpmbuild -bb --quiet --target x86_64 --define "_topdir $root/top" \
  --define "_rpmdir $root/out" --define "_rpmfilename Pixel-Panel-Linux-x86_64.rpm" \
  --define "__os_install_post %{nil}" --define "_build_id_links none" "$spec"
cp "$root/out/Pixel-Panel-Linux-x86_64.rpm" dist/
