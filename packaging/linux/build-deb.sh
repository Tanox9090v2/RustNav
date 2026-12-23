#!/bin/sh
# Construit rustnav_<version>_amd64.deb a partir d'un binaire deja compile.
#   packaging/linux/build-deb.sh <binaire rustnav> <version> [dossier de sortie]
# Necessite dpkg-deb (Debian/Ubuntu, ou image debian:bookworm).
set -eu

[ $# -ge 2 ] || { echo "Usage : $0 <binaire rustnav> <version> [sortie=dist]" >&2; exit 1; }
BIN="$1"
VERSION="$2"
OUT="${3:-dist}"
ARCH="${4:-amd64}"  # amd64, i386, arm64 ou armhf
HERE="$(cd "$(dirname "$0")" && pwd)"
PKG_ROOT="$(cd "$HERE/.." && pwd)"

[ -f "$BIN" ] || { echo "✕ binaire introuvable : $BIN" >&2; exit 1; }
command -v dpkg-deb >/dev/null 2>&1 || { echo "✕ dpkg-deb est requis" >&2; exit 1; }
case "$VERSION" in [0-9]*) ;; *) echo "✕ version invalide : $VERSION" >&2; exit 1 ;; esac

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT INT TERM
R="$STAGE/rustnav_${VERSION}_${ARCH}"

install -d -m 755 "$R/DEBIAN" "$R/usr/bin" "$R/usr/share/applications" \
  "$R/usr/share/icons/hicolor/256x256/apps" "$R/usr/share/doc/rustnav"
install -m 755 "$BIN" "$R/usr/bin/rustnav"
command -v strip >/dev/null 2>&1 && strip --strip-unneeded "$R/usr/bin/rustnav" 2>/dev/null || true
install -m 644 "$HERE/rustnav.desktop" "$R/usr/share/applications/rustnav.desktop"
install -m 644 "$PKG_ROOT/icon-256.png" "$R/usr/share/icons/hicolor/256x256/apps/rustnav.png"

cat > "$R/usr/share/doc/rustnav/copyright" <<C
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: RustNav
Source: https://github.com/Tanox9090v2/RustNav

Files: *
Copyright: Tanox9090
C
chmod 644 "$R/usr/share/doc/rustnav/copyright"

SIZE_KB="$(du -sk "$R/usr" | cut -f 1)"
cat > "$R/DEBIAN/control" <<C
Package: rustnav
Version: $VERSION
Section: web
Priority: optional
Architecture: $ARCH
Depends: libwebkit2gtk-4.1-0, libgtk-3-0, libsoup-3.0-0
Installed-Size: $SIZE_KB
Maintainer: Tanox9090 <https://github.com/Tanox9090v2/RustNav>
Homepage: https://github.com/Tanox9090v2/RustNav
Description: Navigateur web rapide et léger écrit en Rust
 RustNav est un navigateur web léger écrit en Rust, basé sur WebKitGTK,
 avec onglets, favoris, historique et assistant IA intégré.
C

cat > "$R/DEBIAN/postinst" <<'C'
#!/bin/sh
set -e
if [ "$1" = "configure" ]; then
  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q /usr/share/applications || true
  command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q /usr/share/icons/hicolor || true
fi
exit 0
C
cat > "$R/DEBIAN/postrm" <<'C'
#!/bin/sh
set -e
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q /usr/share/applications || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q /usr/share/icons/hicolor || true
exit 0
C
chmod 755 "$R/DEBIAN/postinst" "$R/DEBIAN/postrm"

mkdir -p "$OUT"
DEB="$OUT/rustnav_${VERSION}_${ARCH}.deb"
dpkg-deb --root-owner-group --build -Zxz "$R" "$DEB" >/dev/null
echo "✓ $DEB"
