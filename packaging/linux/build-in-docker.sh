#!/bin/sh
# Compile RustNav pour Linux x86_64 dans Docker puis produit le .deb.
# A lancer depuis la racine des sources (la ou se trouve Cargo.toml) :
#   sh packaging/linux/build-in-docker.sh
# Sortie : dist/rustnav-<version>-linux-x64 et dist/rustnav_<version>_amd64.deb
set -eu

command -v docker >/dev/null 2>&1 || { echo "✕ Docker est requis" >&2; exit 1; }
[ -f Cargo.toml ] || { echo "✕ lancez ce script depuis la racine des sources" >&2; exit 1; }

SRC="$(pwd)"
VERSION="$(sed -n '/^\[package\]/,/^\[/ s/^version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' Cargo.toml | head -n 1)"
[ -n "$VERSION" ] || { echo "✕ version introuvable dans Cargo.toml" >&2; exit 1; }
mkdir -p dist

# Git Bash/MSYS : ne pas convertir les chemins passes a docker.
export MSYS_NO_PATHCONV=1

echo "› Compilation de RustNav $VERSION (rust:1-bookworm)…"
docker run --rm \
  -v "$SRC":/src \
  -v rustnav-cargo-registry:/usr/local/cargo/registry \
  -v rustnav-cargo-git:/usr/local/cargo/git \
  -v rustnav-target-linux:/target \
  -e CARGO_TARGET_DIR=/target \
  -w /src \
  rust:1-bookworm \
  sh -ec '
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends \
      libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev \
      libxdo-dev pkg-config build-essential >/dev/null
    cargo build --release --locked || cargo build --release
    install -m 755 /target/release/rustnav /src/dist/rustnav-'"$VERSION"'-linux-x64
    chown '"$(id -u 2>/dev/null || echo 0)"':'"$(id -g 2>/dev/null || echo 0)"' /src/dist/rustnav-'"$VERSION"'-linux-x64 || true
  '

echo "› Construction du paquet .deb (debian:bookworm)…"
docker run --rm -v "$SRC":/src -w /src debian:bookworm \
  sh -ec 'sh packaging/linux/build-deb.sh dist/rustnav-'"$VERSION"'-linux-x64 '"$VERSION"' dist
          chown -R '"$(id -u 2>/dev/null || echo 0)"':'"$(id -g 2>/dev/null || echo 0)"' dist || true'

echo "✓ Terminé :"
ls -l dist/rustnav-"$VERSION"-linux-x64 dist/rustnav_"$VERSION"_amd64.deb
if command -v sha256sum >/dev/null 2>&1; then
  sha256sum dist/rustnav-"$VERSION"-linux-x64 dist/rustnav_"$VERSION"_amd64.deb
fi
