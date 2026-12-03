#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

mkdir -p app-android/keystore dist

KEY_ALIAS="${MUSICFLOW_KEY_ALIAS:-musicflow}"
KEYSTORE_PASS="${MUSICFLOW_KEYSTORE_PASS:-}"
KEY_PASS="${MUSICFLOW_KEY_PASS:-$KEYSTORE_PASS}"

if [ ! -f "app-android/keystore/musicflow-release.jks" ] && [ -n "$KEYSTORE_PASS" ]; then
  keytool -genkeypair -v \
    -keystore app-android/keystore/musicflow-release.jks \
    -storetype PKCS12 \
    -alias "$KEY_ALIAS" \
    -keyalg RSA -keysize 2048 -validity 10000 \
    -storepass "$KEYSTORE_PASS" \
    -keypass "$KEY_PASS" \
    -dname "CN=MusicFlow, OU=Audio, O=MusicFlow, C=IT"
elif [ ! -f "app-android/keystore/musicflow-release.jks" ]; then
  echo "INFO: MUSICFLOW_KEYSTORE_PASS not set and no keystore found -> APK will be signed with debug key."
fi

cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -P 24 \
  -o app-android/app/src/main/jniLibs \
  build --release -p navi-core

cargo build -p navi-core
LIB_EXT="so"
if [[ "$OSTYPE" == "darwin"* ]]; then LIB_EXT="dylib"; fi
cargo run -p navi-core --bin uniffi-bindgen -- generate \
  --library "target/debug/libnavi_core.${LIB_EXT}" \
  --language kotlin \
  --out-dir app-android/app/src/main/java

cd app-android
./gradlew assembleRelease --no-daemon
cp app/build/outputs/apk/release/app-release.apk "$REPO_ROOT/dist/navidrome-android.apk"
sha256sum "$REPO_ROOT/dist/navidrome-android.apk"
