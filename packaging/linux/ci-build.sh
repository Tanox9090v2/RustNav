#!/bin/sh
# Compile RustNav dans un conteneur rust:1-bookworm de l'architecture visée.
# Variables : DEB (amd64|i386|arm64|armhf), ARCH (nom publié).
#   docker run --rm --platform linux/arm64 -v "$PWD:/src" -w /src -e DEB=arm64 -e ARCH=arm64 \
#     rust:1-bookworm sh packaging/linux/ci-build.sh
set -eu
export DEBIAN_FRONTEND=noninteractive
# Le DNS des conteneurs échoue parfois : on réessaie.
for i in 1 2 3 4 5; do apt-get update -qq -o APT::Update::Error-Mode=any && break; sleep 15; done
apt-get install -y -qq --no-install-recommends build-essential pkg-config \
  libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev libxdo-dev >/dev/null

# En 32 bits, l'optimisation complète dépasse l'espace mémoire du compilateur.
case "$DEB" in
  i386|armhf) export CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 ;;
esac
export CARGO_TARGET_DIR=/tmp/target
cargo build --release

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
mkdir -p dist
BIN="dist/RustNav-$VERSION-linux-$ARCH"
install -m 755 /tmp/target/release/rustnav "$BIN"
strip --strip-unneeded "$BIN" || true
sh packaging/linux/build-deb.sh "$BIN" "$VERSION" dist "$DEB"
