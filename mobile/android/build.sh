#!/bin/sh
# Construit l'APK sans Gradle : aapt2, javac, d8, zipalign, apksigner.
#   sh mobile/android/build.sh
# Variables : ANDROID_HOME, et pour signer RUSTNAV_KEYSTORE + RUSTNAV_KEYSTORE_PASS_FILE.
# Sans clé, une clé de test est créée (l'APK ne pourra pas mettre à jour une version officielle).
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
VERSION="$(sed -n '/^\[package\]/,/^\[/ s/^version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$ROOT/Cargo.toml" | head -n 1)"
CODE="$(echo "$VERSION" | awk -F. '{ print $1*10000 + $2*100 + $3 }')"
SDK="${ANDROID_HOME:-${LOCALAPPDATA:-$HOME}/Android/Sdk}"
BT="$(ls -d "$SDK"/build-tools/* | sort -V | tail -n 1)"
JAR="$SDK/platforms/android-36/android.jar"
[ -f "$JAR" ] || JAR="$(ls -d "$SDK"/platforms/android-*/android.jar | sort -V | tail -n 1)"
EXE=""; BAT=""
case "$(uname -s)" in MINGW*|MSYS*) EXE=".exe"; BAT=".bat" ;; esac

OUT="$ROOT/dist"
rm -rf "$OUT/android-build"
mkdir -p "$OUT/android-build/gen" "$OUT/android-build/classes" "$OUT/android-build/dex" "$OUT/android-build/assets"
cp "$HERE/../common/home.html" "$OUT/android-build/assets/"

# Chemins relatifs : les outils Windows ne comprennent pas les chemins /d/... de Git Bash.
cd "$HERE"
W="../../dist/android-build"
"$BT/aapt2$EXE" compile --dir res -o "$W/res.zip"
"$BT/aapt2$EXE" link -o "$W/base.apk" -I "$JAR" --manifest AndroidManifest.xml --java "$W/gen" -A "$W/assets" \
  --min-sdk-version 24 --target-sdk-version 35 --version-code "$CODE" --version-name "$VERSION" "$W/res.zip"
javac --release 17 -encoding UTF-8 -nowarn -classpath "$JAR" -d "$W/classes" \
  java/io/github/tanox9090/rustnav/*.java "$W/gen/io/github/tanox9090/rustnav/R.java"
jar cf "$W/classes.jar" -C "$W/classes" .
"$BT/d8$BAT" --release --min-api 24 --lib "$JAR" --output "$W/dex" "$W/classes.jar"
cp "$W/base.apk" "$W/unaligned.apk"
jar uf "$W/unaligned.apk" -C "$W/dex" classes.dex
"$BT/zipalign$EXE" -f -p 4 "$W/unaligned.apk" "$W/aligned.apk"

KS="${RUSTNAV_KEYSTORE:-}"
if [ -n "$KS" ]; then
  PASS="file:$RUSTNAV_KEYSTORE_PASS_FILE"
else
  KS="$W/test.keystore"
  keytool -genkeypair -keystore "$KS" -storepass android -keypass android -alias rustnav \
    -keyalg RSA -keysize 3072 -validity 3650 -dname "CN=RustNav test" >/dev/null 2>&1
  PASS="pass:android"
fi
APK="../../dist/RustNav-$VERSION-android.apk"
"$BT/apksigner$BAT" sign --ks "$KS" --ks-pass "$PASS" --ks-key-alias rustnav --out "$APK" "$W/aligned.apk"
"$BT/apksigner$BAT" verify "$APK"
rm -f "$APK.idsig"
rm -rf "$W"
echo "✓ dist/RustNav-$VERSION-android.apk"
