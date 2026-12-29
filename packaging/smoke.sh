#!/usr/bin/env bash
# Instala el paquete de dist/ y comprueba que la app abre y dibuja su ventana.
# Con MARKDOCS_SMOKE la app se cierra sola tras unos fotogramas.
set -euo pipefail
cd "$(dirname "$0")/.."
export MARKDOCS_SMOKE=1 MARKDOCS_USER_DATA=$(mktemp -d)
work=$(mktemp -d)
case $(uname -s) in
  Linux)
    sudo apt-get install -y -qq xvfb mesa-vulkan-drivers libxkbcommon-x11-0 libgl1-mesa-dri >/dev/null
    app=(xvfb-run -a "$PWD"/dist/*.AppImage --appimage-extract-and-run)
    ;;
  Darwin)
    hdiutil attach -nobrowse -mountpoint "$work/dmg" dist/*.dmg >/dev/null
    cp -R "$work/dmg/Markdocs.app" "$work/"
    hdiutil detach "$work/dmg" >/dev/null
    app=("$work/Markdocs.app/Contents/MacOS/markdocs")
    ;;
  *)
    MSYS_NO_PATHCONV=1 dist/*.exe /S
    app=("$LOCALAPPDATA/Programs/Markdocs/Markdocs.exe")
    ;;
esac
"${app[@]}" &
pid=$!
for _ in $(seq 90); do
  if ! kill -0 $pid 2>/dev/null; then
    wait $pid && { echo "La app abre correctamente."; exit 0; }
    echo "La app terminó con error."; exit 1
  fi
  sleep 1
done
echo "La app no llegó a dibujar la ventana."
kill $pid
exit 1
