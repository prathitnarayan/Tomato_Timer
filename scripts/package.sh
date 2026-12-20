#!/bin/bash
# Packs the built app for download. Run after ./scripts/build.sh
#   ./scripts/package.sh dmg    -> build/TomatoTimer.dmg (drag-to-Applications window)
#   ./scripts/package.sh zip    -> build/TomatoTimer.zip
#   ./scripts/package.sh sums   -> build/SHA256SUMS.txt
#   ./scripts/package.sh        -> all three
set -euo pipefail
cd "$(dirname "$0")/.."
APP="build/Tomato Timer.app"
SIGN_ID="${SIGN_ID:--}"
[ -d "$APP" ] || { echo "Run ./scripts/build.sh first."; exit 1; }

dmg() {
  rm -rf build/dmg build/TomatoTimer.dmg
  mkdir -p build/dmg
  cp -R "$APP" build/dmg/
  ln -s /Applications build/dmg/Applications
  hdiutil create -volname "Tomato Timer" -srcfolder build/dmg -ov -format UDZO build/TomatoTimer.dmg
  if [ "$SIGN_ID" != "-" ]; then codesign --force --timestamp --sign "$SIGN_ID" build/TomatoTimer.dmg; fi
  echo "Made build/TomatoTimer.dmg"
}
zip() {
  rm -f build/TomatoTimer.zip
  ditto -c -k --keepParent "$APP" build/TomatoTimer.zip
  echo "Made build/TomatoTimer.zip"
}
sums() {
  (cd build && shasum -a 256 TomatoTimer.dmg TomatoTimer.zip > SHA256SUMS.txt && cat SHA256SUMS.txt)
}

case "${1:-all}" in
  dmg) dmg ;;
  zip) zip ;;
  sums) sums ;;
  all) dmg; zip; sums ;;
  *) echo "Use: dmg, zip, sums or nothing"; exit 1 ;;
esac
