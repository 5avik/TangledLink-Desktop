#!/usr/bin/env bash
# Run after building desktop/Cargo.toml with --features appimage.
set -euo pipefail
if [[ $# != 5 ]]; then
  echo "Usage: $0 GUI XRAY_DIR APPIMAGETOOL RUNTIME OUTPUT.AppImage" >&2
  exit 2
fi
root=$(cd "$(dirname "$0")/../.." && pwd)
appdir=$(mktemp -d)
trap 'rm -rf -- "$appdir"' EXIT
install -Dm755 "$1" "$appdir/usr/bin/tangledlink-desktop"
install -m755 "$2/xray" "$appdir/usr/bin/xray"
install -m644 "$2/geoip.dat" "$2/geosite.dat" "$appdir/usr/bin/"
install -Dm644 "$2/LICENSE" "$appdir/usr/share/licenses/tangledlink-desktop/Xray-LICENSE"
install -m644 "$root/desktop/public/fonts/JetBrainsMono-OFL.txt" "$appdir/usr/share/licenses/tangledlink-desktop/"
install -m644 "$root/desktop/icons/icon.png" "$appdir/tangledlink-desktop.png"
install -m644 "$root/packaging/linux/tangledlink-desktop.desktop" "$appdir/"
ln -s usr/bin/tangledlink-desktop "$appdir/AppRun"
chmod 755 "$appdir"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$3" --runtime-file "$4" "$appdir" "$5"
