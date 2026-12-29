#!/usr/bin/env bash
# Crea dist/*.dmg con Markdocs.app, firmada ad hoc.
# Uso: packaging/macos.sh aarch64-apple-darwin|x86_64-apple-darwin
set -euo pipefail
cd "$(dirname "$0")/.."
target=$1
case $target in aarch64-*) arch=arm64 ;; *) arch=x64 ;; esac
version=$(sed -n 's/^version = "\(.*\)"/\1/p' app/Cargo.toml | head -1)
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
mkdir -p dist

app=$work/dmg/Markdocs.app/Contents
mkdir -p "$app/MacOS" "$app/Resources" "$work/icon.iconset"
cp "${CARGO_TARGET_DIR:-target}/$target/release/markdocs" "$app/MacOS/markdocs"
cp LICENSE THIRD-PARTY.md "$app/Resources/"
for s in 16 32 128 256; do
  sips -z $s $s app/assets/icon.png --out "$work/icon.iconset/icon_${s}x$s.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) app/assets/icon.png --out "$work/icon.iconset/icon_${s}x$s@2x.png" >/dev/null
done
cp app/assets/icon.png "$work/icon.iconset/icon_512x512.png"
iconutil -c icns "$work/icon.iconset" -o "$app/Resources/icon.icns"
cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>io.github.omarmendozaaa.markdocs</string>
  <key>CFBundleName</key><string>Markdocs</string>
  <key>CFBundleDisplayName</key><string>Markdocs</string>
  <key>CFBundleExecutable</key><string>markdocs</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleDevelopmentRegion</key><string>es</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - "$work/dmg/Markdocs.app"
codesign --verify --strict "$work/dmg/Markdocs.app"
ln -s /Applications "$work/dmg/Applications"
hdiutil create -volname Markdocs -srcfolder "$work/dmg" -format UDZO -ov "dist/Markdocs-$version-mac-$arch.dmg"
ls -lh dist
