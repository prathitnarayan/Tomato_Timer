#!/bin/bash
# Builds "build/Tomato Timer.app" as one universal app (Apple Silicon + Intel).
# Run on a Mac with Xcode or the Command Line Tools:   ./scripts/build.sh
#
# Optional settings (environment variables):
#   VERSION       app version, default: the VERSION file
#   BUILD_NUMBER  build number, default: 1
#   BUNDLE_ID     bundle identifier, default: io.github.tomatotimer
#   REPO_URL      https://github.com/<you>/<repo>, default: read from the git remote
#   SIGN_ID       "-" for ad-hoc signing (default), or a
#                 "Developer ID Application: Name (TEAMID)" identity
set -euo pipefail
cd "$(dirname "$0")/.."

if ! xcode-select -p >/dev/null 2>&1; then
  echo "Apple's Command Line Tools are needed. A window is opening: click Install, then run this again."
  xcode-select --install || true
  exit 1
fi

VERSION="${VERSION:-$(tr -d '[:space:]' < VERSION)}"
BUILD_NUMBER="${BUILD_NUMBER:-1}"
BUNDLE_ID="${BUNDLE_ID:-io.github.tomatotimer}"
SIGN_ID="${SIGN_ID:--}"
MIN_OS="14.0"
if [ -z "${REPO_URL:-}" ] && git remote get-url origin >/dev/null 2>&1; then
  REPO_URL=$(git remote get-url origin | sed -E 's#^git@github.com:#https://github.com/#; s#\.git$##')
fi
REPO_URL="${REPO_URL:-}"
RELEASES_URL="${REPO_URL:+$REPO_URL/releases/latest}"

APP="build/Tomato Timer.app"
rm -rf build
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" build/obj build/icon.iconset

echo "Compiling Tomato Timer $VERSION for Apple Silicon and Intel..."
for arch in arm64 x86_64; do
  xcrun swiftc -O -swift-version 5 -target "$arch-apple-macos$MIN_OS" \
    Sources/main.swift -o "build/obj/TomatoTimer-$arch"
done
lipo -create -output "$APP/Contents/MacOS/TomatoTimer" build/obj/TomatoTimer-arm64 build/obj/TomatoTimer-x86_64

cp Resources/index.html Resources/bridge.js Resources/blocker.js "$APP/Contents/Resources/"

for s in 16 32 128 256 512; do
  sips -z $s $s Resources/icon.png --out "build/icon.iconset/icon_${s}x${s}.png" >/dev/null
  sips -z $((s*2)) $((s*2)) Resources/icon.png --out "build/icon.iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns build/icon.iconset -o "$APP/Contents/Resources/icon.icns"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Tomato Timer</string>
<key>CFBundleDisplayName</key><string>Tomato Timer</string>
<key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
<key>CFBundleExecutable</key><string>TomatoTimer</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$VERSION</string>
<key>CFBundleVersion</key><string>$BUILD_NUMBER</string>
<key>CFBundleDevelopmentRegion</key><string>en</string>
<key>LSMinimumSystemVersion</key><string>$MIN_OS</string>
<key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
<key>LSUIElement</key><true/>
<key>NSHighResolutionCapable</key><true/>
<key>NSHumanReadableCopyright</key><string>Free and open source. MIT License.</string>
<key>NSAppleEventsUsageDescription</key><string>Tomato Timer checks your open tabs to block the sites you chose, and shows and controls what is playing in Spotify or Apple Music.</string>
<key>TTReleasesURL</key><string>$RELEASES_URL</string>
</dict></plist>
PLIST

echo "Signing ($SIGN_ID)..."
if [ "$SIGN_ID" = "-" ]; then
  codesign --force --sign - --entitlements Resources/TomatoTimer.entitlements "$APP"
else
  codesign --force --options runtime --timestamp \
    --entitlements Resources/TomatoTimer.entitlements --sign "$SIGN_ID" "$APP"
fi
codesign --verify --strict --verbose=2 "$APP"
lipo -archs "$APP/Contents/MacOS/TomatoTimer"
echo "Built: $APP"
