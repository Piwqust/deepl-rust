#!/bin/bash
# Builds "DeepL Rust.app" (universal2: Apple silicon and Intel), signs it ad hoc and packs it into
# a disk image. Runs on macOS (the GitHub runner or any Mac with Rust and Xcode's command line
# tools). Usage: packaging/macos/build-app.sh <version> [output folder]
#
# Ad hoc, not notarized: there is no Apple Developer ID behind this project. macOS therefore asks
# once at first launch (right-click > Open, or `xattr -dr com.apple.quarantine`), and every new
# build is a new identity to macOS, so the privacy permissions are asked for again after an update.
set -euo pipefail

VERSION="${1:?version, for example 0.9.0}"
OUT="${2:-dist/macos}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/packaging/macos"
APP="$OUT/DeepL Rust.app"
DMG="$OUT/DeepL-Rust-$VERSION-macos-universal.dmg"

cd "$ROOT"
rustup target add aarch64-apple-darwin x86_64-apple-darwin >/dev/null
# 13.0 is the oldest macOS with SMAppService (open at login); both builds target it.
export MACOSX_DEPLOYMENT_TARGET=13.0
cargo build --release -p deepl-rust --target aarch64-apple-darwin
cargo build --release -p deepl-rust --target x86_64-apple-darwin

rm -rf "$OUT"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$APP/Contents/Library/LaunchAgents"
lipo -create -output "$APP/Contents/MacOS/deepl-rust" \
    target/aarch64-apple-darwin/release/deepl-rust \
    target/x86_64-apple-darwin/release/deepl-rust
lipo -info "$APP/Contents/MacOS/deepl-rust"
sed "s/__VERSION__/$VERSION/g" "$HERE/Info.plist" > "$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist"
cp "$HERE/io.github.piwqust.deepl-rust.agent.plist" "$APP/Contents/Library/LaunchAgents/"
plutil -lint "$APP/Contents/Library/LaunchAgents/io.github.piwqust.deepl-rust.agent.plist"
cp LICENSE NOTICE.md "$APP/Contents/Resources/"
printf 'APPL????' > "$APP/Contents/PkgInfo"

# The icon: every size macOS asks for, from the 1024 px master.
ICONSET="$OUT/deepl-rust.iconset"
mkdir -p "$ICONSET"
for size in 16 32 128 256 512; do
    sips -z $size $size "$HERE/icon-1024.png" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z $double $double "$HERE/icon-1024.png" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/deepl-rust.icns"
rm -rf "$ICONSET"

# Ad hoc signature over the whole bundle (Apple silicon refuses unsigned code outright).
codesign --force --deep --sign - --identifier io.github.piwqust.deepl-rust "$APP"
codesign --verify --deep --strict --verbose=2 "$APP"
codesign -dv "$APP" 2>&1 | grep -E "Identifier|Signature|Format" || true

# The disk image: the app and a link to Applications, to drag one onto the other.
STAGE="$OUT/dmg"
mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "DeepL Rust" -srcfolder "$STAGE" -ov -format UDZO "$DMG"
rm -rf "$STAGE"
(cd "$OUT" && shasum -a 256 "$(basename "$DMG")" | tee "$(basename "$DMG").sha256")
echo "built $DMG"
