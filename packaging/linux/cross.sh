#!/bin/sh
# Compilation croisée Linux dans un conteneur rust:1-bookworm.
# Variables : DEB (amd64|i386|arm64|armhf), TARGET (triplet Rust), GNU (préfixe gcc), ARCH (nom publié).
#   docker run --rm -v "$PWD:/src" -w /src -e DEB=arm64 -e TARGET=aarch64-unknown-linux-gnu \
#     -e GNU=aarch64-linux-gnu -e ARCH=arm64 rust:1-bookworm sh packaging/linux/cross.sh
set -eu
export DEBIAN_FRONTEND=noninteractive
dpkg --add-architecture "$DEB"
apt-get update -qq
apt-get install -y -qq --no-install-recommends build-essential pkg-config "crossbuild-essential-$DEB" \
  "libwebkit2gtk-4.1-dev:$DEB" "libgtk-3-dev:$DEB" "libsoup-3.0-dev:$DEB" \
  "libjavascriptcoregtk-4.1-dev:$DEB" "libxdo-dev:$DEB" >/dev/null
rustup target add "$TARGET"

# Répertoire multiarch de Debian (i386 s'appelle i386-linux-gnu, pas i686).
LIBDIR="$GNU"
[ "$DEB" = i386 ] && LIBDIR=i386-linux-gnu
export PKG_CONFIG_ALLOW_CROSS=1
export PKG_CONFIG_LIBDIR="/usr/lib/$LIBDIR/pkgconfig:/usr/share/pkgconfig"
T="$(echo "$TARGET" | tr '-' '_')"
export "CC_$T=$GNU-gcc"
export "CARGO_TARGET_$(echo "$T" | tr '[:lower:]' '[:upper:]')_LINKER=$GNU-gcc"

export CARGO_TARGET_DIR=/tmp/target
cargo build --release --target "$TARGET"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
mkdir -p dist
BIN="dist/RustNav-$VERSION-linux-$ARCH"
install -m 755 "/tmp/target/$TARGET/release/rustnav" "$BIN"
"$GNU-strip" --strip-unneeded "$BIN" || true
sh packaging/linux/build-deb.sh "$BIN" "$VERSION" dist "$DEB"
