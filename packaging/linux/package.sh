#!/usr/bin/env bash
# Packs a release build of DeepL Rust for Linux as an AppImage and a .deb, with SHA-256 files.
#
#   packaging/linux/package.sh <binary> <version> <x86_64|aarch64> <output dir>
#
# Needs dpkg-deb and dpkg-shlibdeps (Debian/Ubuntu), and appimagetool on PATH or in $APPIMAGETOOL
# (the CI downloads it). The binary links the desktop's own windowing and graphics libraries,
# so nothing is bundled: build on the oldest distribution to support (the CI uses Ubuntu 22.04).
set -euo pipefail

binary=$1
version=${2#v}
arch=$3
out=$4
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
app_id=io.github.piwqust.DeepLRust

case "$arch" in
  x86_64) deb_arch=amd64 ;;
  aarch64) deb_arch=arm64 ;;
  *) echo "unknown arch $arch" >&2; exit 1 ;;
esac

mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# The file tree both packages share, under /usr.
stage() {
  local root=$1
  install -Dm755 "$binary" "$root/usr/bin/deepl-rust"
  install -Dm644 "$here/$app_id.desktop" "$root/usr/share/applications/$app_id.desktop"
  install -Dm644 "$here/$app_id.metainfo.xml" "$root/usr/share/metainfo/$app_id.metainfo.xml"
  install -Dm644 "$repo/assets/deepl-rust.png" "$root/usr/share/icons/hicolor/256x256/apps/$app_id.png"
  for size in 128 64 48 32; do
    if command -v convert >/dev/null; then
      mkdir -p "$root/usr/share/icons/hicolor/${size}x${size}/apps"
      convert "$repo/assets/deepl-rust.png" -resize "${size}x${size}" "$root/usr/share/icons/hicolor/${size}x${size}/apps/$app_id.png"
    fi
  done
  install -Dm644 "$repo/LICENSE" "$root/usr/share/doc/deepl-rust/copyright"
  install -Dm644 "$repo/NOTICE.md" "$root/usr/share/doc/deepl-rust/NOTICE.md"
}

# --- .deb -----------------------------------------------------------------------------------
deb_root="$work/deb"
stage "$deb_root"
# The libraries the binary links, found by dpkg-shlibdeps; it wants a debian/control nearby.
mkdir -p "$work/shlibs/debian"
printf 'Source: deepl-rust\n\nPackage: deepl-rust\nArchitecture: any\n' > "$work/shlibs/debian/control"
linked=$(cd "$work/shlibs" && dpkg-shlibdeps -O -e "$deb_root/usr/bin/deepl-rust" 2>/dev/null | sed -n 's/^shlibs:Depends=//p')
# GPUI opens these at run time (dlopen), so dpkg-shlibdeps cannot see them.
depends=$linked
for lib in libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libwayland-cursor0 libvulkan1 libegl1 libfontconfig1 libfreetype6 libxcb1; do
  case ", $linked," in
    *", $lib "*|*", $lib,"*) ;;
    *) depends="${depends:+$depends, }$lib" ;;
  esac
done
size=$(du -ks "$deb_root/usr" | cut -f1)
mkdir -p "$deb_root/DEBIAN"
cat > "$deb_root/DEBIAN/control" <<EOF
Package: deepl-rust
Version: $version
Architecture: $deb_arch
Maintainer: Piwqust <noreply@github.com>
Installed-Size: $size
Depends: $depends
Recommends: tesseract-ocr, xdg-desktop-portal, zenity | kdialog
Suggests: gnome-shell-extension-appindicator
Section: utils
Priority: optional
Homepage: https://github.com/Piwqust/deepl-rust
Description: Unofficial lightweight DeepL desktop client
 Translate and rewrite text with your DeepL account through DeepL's official
 MCP server: Ctrl+C+C on X11, desktop shortcuts on Wayland, clipboard and
 screenshot translation, documents and history. Not affiliated with DeepL SE.
EOF
deb="$out/deepl-rust_${version}_${deb_arch}.deb"
dpkg-deb --build --root-owner-group "$deb_root" "$deb" >/dev/null
echo "built $deb"

# --- AppImage -------------------------------------------------------------------------------
appdir="$work/DeepL-Rust.AppDir"
stage "$appdir"
cp "$here/$app_id.desktop" "$appdir/$app_id.desktop"
cp "$repo/assets/deepl-rust.png" "$appdir/$app_id.png"
cp "$repo/assets/deepl-rust.png" "$appdir/.DirIcon"
cat > "$appdir/AppRun" <<'EOF'
#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
exec "$here/usr/bin/deepl-rust" "$@"
EOF
chmod 755 "$appdir/AppRun"
tool=${APPIMAGETOOL:-appimagetool}
image="$out/DeepL-Rust-${version}-linux-${arch}.AppImage"
# No FUSE on build machines: the tool unpacks itself and runs.
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=$arch "$tool" --no-appstream "$appdir" "$image" >/dev/null
chmod 755 "$image"
echo "built $image"

cd "$out"
for file in "$(basename "$deb")" "$(basename "$image")"; do
  sha256sum "$file" > "$file.sha256"
done
