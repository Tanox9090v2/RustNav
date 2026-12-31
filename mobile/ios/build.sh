#!/bin/sh
# Construit l'IPA non signée (macOS avec Xcode) : sh mobile/ios/build.sh
# Elle se signe à l'installation avec AltStore, Sideloadly ou un compte développeur Apple.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
VERSION="$(sed -n '/^\[package\]/,/^\[/ s/^version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$ROOT/Cargo.toml" | head -n 1)"
W="$ROOT/dist/ios-build"
APP="$W/Payload/RustNav.app"
rm -rf "$W"
mkdir -p "$APP"

xcrun --sdk iphoneos swiftc -parse-as-library -O -target arm64-apple-ios15.0 \
  -module-name RustNav "$HERE/App.swift" "$HERE/Strings.swift" -o "$APP/RustNav"
cp "$HERE/../common/home.html" "$APP/"
ICON="$ROOT/packaging/icon-256.png"
sips -z 120 120 "$ICON" --out "$APP/AppIcon60x60@2x.png" >/dev/null
sips -z 180 180 "$ICON" --out "$APP/AppIcon60x60@3x.png" >/dev/null
sips -z 152 152 "$ICON" --out "$APP/AppIcon76x76@2x~ipad.png" >/dev/null

cat > "$APP/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>io.github.tanox9090.rustnav</string>
  <key>CFBundleName</key><string>RustNav</string>
  <key>CFBundleDisplayName</key><string>RustNav</string>
  <key>CFBundleExecutable</key><string>RustNav</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleSupportedPlatforms</key><array><string>iPhoneOS</string></array>
  <key>CFBundleLocalizations</key><array><string>en</string><string>fr</string><string>es</string><string>de</string></array>
  <key>CFBundleIcons</key>
  <dict><key>CFBundlePrimaryIcon</key><dict><key>CFBundleIconFiles</key><array><string>AppIcon60x60</string></array></dict></dict>
  <key>LSRequiresIPhoneOS</key><true/>
  <key>MinimumOSVersion</key><string>15.0</string>
  <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
  <key>UILaunchScreen</key><dict/>
  <key>NSCameraUsageDescription</key><string>A website or a file upload needs the camera, with your permission.</string>
  <key>NSMicrophoneUsageDescription</key><string>A website or a video recording needs the microphone, with your permission.</string>
  <key>NSLocationWhenInUseUsageDescription</key><string>A website asks for your location, with your permission.</string>
  <key>NSPhotoLibraryAddUsageDescription</key><string>Save images and videos you choose to your library.</string>
  <key>UISupportedInterfaceOrientations</key>
  <array><string>UIInterfaceOrientationPortrait</string><string>UIInterfaceOrientationLandscapeLeft</string><string>UIInterfaceOrientationLandscapeRight</string></array>
  <key>NSAppTransportSecurity</key><dict><key>NSAllowsArbitraryLoadsInWebContent</key><true/></dict>
</dict>
</plist>
PLIST

( cd "$W" && zip -qry "$ROOT/dist/RustNav-$VERSION-ios-unsigned.ipa" Payload )
rm -rf "$W"
echo "✓ dist/RustNav-$VERSION-ios-unsigned.ipa"
