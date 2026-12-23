#!/bin/sh
# Emballe un binaire RustNav dans un bundle .app (macOS).
#   packaging/macos/make-app.sh <binaire rustnav> <version> [dossier=~/Applications] [icone.png]
# Cree <dossier>/RustNav.app, retire la quarantaine et signe ad hoc.
set -eu

[ $# -ge 2 ] || { echo "Usage : $0 <binaire> <version> [dossier] [icone.png]" >&2; exit 1; }
HERE="$(cd "$(dirname "$0")" && pwd)"
BIN="$1"; VERSION="$2"; DEST="${3:-$HOME/Applications}"; ICON_PNG="${4:-$HERE/../icon-256.png}"

# --- debut make_app (copie identique dans install.sh) ---
make_app() { # make_app <binaire> <version> <dossier> <icone.png|"">
  _bin="$1"; _ver="$2"; _dest="$3"; _png="$4"
  _app="$_dest/RustNav.app"
  mkdir -p "$_dest"
  rm -rf "$_app.tmp"
  mkdir -p "$_app.tmp/Contents/MacOS" "$_app.tmp/Contents/Resources"
  cp "$_bin" "$_app.tmp/Contents/MacOS/rustnav"
  chmod 755 "$_app.tmp/Contents/MacOS/rustnav"
  _iconkey=""
  if [ -n "$_png" ] && [ -f "$_png" ] && command -v iconutil >/dev/null 2>&1 && command -v sips >/dev/null 2>&1; then
    _set="$(mktemp -d)/rustnav.iconset"; mkdir -p "$_set"
    for s in 16 32 128 256; do
      sips -z "$s" "$s" "$_png" --out "$_set/icon_${s}x${s}.png" >/dev/null 2>&1 || true
    done
    for s in 16 32 128; do
      d=$((s * 2)); sips -z "$d" "$d" "$_png" --out "$_set/icon_${s}x${s}@2x.png" >/dev/null 2>&1 || true
    done
    if iconutil -c icns "$_set" -o "$_app.tmp/Contents/Resources/rustnav.icns" 2>/dev/null; then
      _iconkey="	<key>CFBundleIconFile</key>
	<string>rustnav</string>"
    fi
    rm -rf "$(dirname "$_set")"
  fi
  cat > "$_app.tmp/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key>
	<string>RustNav</string>
	<key>CFBundleDisplayName</key>
	<string>RustNav</string>
	<key>CFBundleIdentifier</key>
	<string>io.github.tanox9090.rustnav</string>
	<key>CFBundleVersion</key>
	<string>$_ver</string>
	<key>CFBundleShortVersionString</key>
	<string>$_ver</string>
	<key>CFBundleExecutable</key>
	<string>rustnav</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>LSMinimumSystemVersion</key>
	<string>11.0</string>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.productivity</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSHumanReadableCopyright</key>
	<string>© Tanox9090</string>
$_iconkey
	<key>CFBundleURLTypes</key>
	<array>
		<dict>
			<key>CFBundleURLName</key>
			<string>Web site URL</string>
			<key>CFBundleURLSchemes</key>
			<array><string>http</string><string>https</string></array>
		</dict>
	</array>
</dict>
</plist>
PLIST
  printf 'APPL????' > "$_app.tmp/Contents/PkgInfo"
  rm -rf "$_app"
  mv "$_app.tmp" "$_app"
  # App locale : pas de quarantaine, signature ad hoc pour Gatekeeper / Apple Silicon.
  command -v xattr >/dev/null 2>&1 && xattr -dr com.apple.quarantine "$_app" 2>/dev/null || true
  if command -v codesign >/dev/null 2>&1; then
    codesign --force --deep -s - "$_app" >/dev/null 2>&1 || echo "› codesign ad hoc a échoué (l'app peut tout de même s'ouvrir)."
  fi
  echo "✓ $_app"
}
# --- fin make_app ---

[ -f "$BIN" ] || { echo "✕ binaire introuvable : $BIN" >&2; exit 1; }
make_app "$BIN" "$VERSION" "$DEST" "$ICON_PNG"
