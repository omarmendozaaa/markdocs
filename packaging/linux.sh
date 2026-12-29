#!/usr/bin/env bash
# Crea dist/*.tar.gz y dist/*.AppImage a partir del ejecutable de release.
# Uso: packaging/linux.sh [target]   (necesita curl; appimagetool se descarga)
set -euo pipefail
cd "$(dirname "$0")/.."
target=${1:-$(rustc -vV | sed -n 's/^host: //p')}
arch=${target%%-*}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' app/Cargo.toml | head -1)
id=io.github.omarmendozaaa.markdocs
bin=${CARGO_TARGET_DIR:-target}/$target/release/markdocs
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
mkdir -p dist

dir=$work/Markdocs-$version
install -Dm755 "$bin" "$dir/markdocs"
install -Dm644 packaging/markdocs.desktop "$dir/$id.desktop"
install -Dm644 app/assets/icon.png "$dir/$id.png"
install -Dm644 LICENSE "$dir/LICENSE"
install -Dm644 THIRD-PARTY.md "$dir/THIRD-PARTY.md"
tar -C "$work" -czf "dist/Markdocs-$version-linux-$arch.tar.gz" "Markdocs-$version"

app=$work/Markdocs.AppDir
install -Dm755 "$bin" "$app/usr/bin/markdocs"
install -Dm644 LICENSE THIRD-PARTY.md -t "$app/usr/share/doc/markdocs"
install -Dm644 packaging/markdocs.desktop "$app/usr/share/applications/$id.desktop"
install -Dm644 app/assets/icon.png "$app/usr/share/icons/hicolor/512x512/apps/$id.png"
cp packaging/markdocs.desktop "$app/$id.desktop"
cp app/assets/icon.png "$app/$id.png"
ln -s usr/bin/markdocs "$app/AppRun"
curl -fsSL -o "$work/tool" "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-$arch.AppImage"
chmod +x "$work/tool"
ARCH=$arch "$work/tool" --appimage-extract-and-run "$app" "dist/Markdocs-$version-linux-$arch.AppImage"
ls -lh dist
