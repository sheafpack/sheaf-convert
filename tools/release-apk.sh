#!/usr/bin/env bash
# Build Sheaf Converter for Android: an APK for one ABI, signed.
#
#   tools/release-apk.sh --keystore FILE [--alias NAME] [--target aarch64|x86_64] [--out DIR]
#
#   --keystore FILE   the signing keystore (Barley's, so both apps share a
#                     signer; keep it off every repository). The password is
#                     asked for, or read from BARLEY_KEYSTORE_PASS
#   --alias NAME      key alias in the keystore (default: barley)
#   --target T        aarch64 for phones (default), x86_64 for the emulator
#   --out DIR         where the APK and its SHA-256 go (default: dist/)
#
# No Gradle: javac, d8, aapt2, zipalign and apksigner from the Android SDK,
# and the NDK's clang for the Rust library. The version is Cargo.toml's; the
# APK's versionCode is android/build-number: raise it for every published
# build (Android installs no lower one over a higher one).
set -euo pipefail

here=$(cd "$(dirname "$0")/.." && pwd)
keystore= alias=barley target=aarch64 out=$here/dist
while [ $# -gt 0 ]; do
    case $1 in
        --keystore) keystore=$2; shift 2 ;;
        --alias) alias=$2; shift 2 ;;
        --target) target=$2; shift 2 ;;
        --out) out=$2; shift 2 ;;
        -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
        *) echo "unknown option $1" >&2; exit 2 ;;
    esac
done
[ -f "$keystore" ] || { echo "--keystore FILE is required" >&2; exit 2; }
case $target in aarch64|x86_64) ;; *) echo "--target must be aarch64 or x86_64" >&2; exit 2 ;; esac
case $(cd "$(dirname "$keystore")" && pwd) in "$here"*) echo "the keystore must not be inside the repository" >&2; exit 2 ;; esac

export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/30.0.16248370}
export JAVA_HOME=${JAVA_HOME:-/opt/android-studio/jbr}
bt=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
jar=$(ls -d "$ANDROID_HOME"/platforms/android-* | sort -V | tail -1)/android.jar
min=26 target_sdk=34
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/Cargo.toml" | head -1)
build=$(tr -d "[:space:]" < "$here/android/build-number")
triple=$target-linux-android
abi=$([ "$target" = aarch64 ] && echo arm64-v8a || echo x86_64)

if [ -z "${BARLEY_KEYSTORE_PASS:-}" ]; then
    read -r -s -p "Keystore password: " BARLEY_KEYSTORE_PASS
    echo
fi

# 1. the Rust library (SQLite is C, built by the NDK's clang)
tc=$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin
t=${triple//-/_}
export "CC_$t=$tc/$triple$min-clang" "AR_$t=$tc/llvm-ar"
export "CARGO_TARGET_$(echo "$t" | tr a-z A-Z)_LINKER=$tc/$triple$min-clang"
(cd "$here" && cargo build --release --locked -p sheaf-convert-android --target "$triple")
so=$here/target/$triple/release/libsheaf_convert_android.so

# 2. the Java side, the resources and the manifest
obj=$(mktemp -d "${TMPDIR:-/tmp}/sheaf-convert-apk.XXXXXX")
trap 'rm -rf "$obj"' EXIT
mkdir -p "$obj/classes" "$obj/dex" "$obj/apk/lib/$abi"
"$JAVA_HOME/bin/javac" -Xlint:-options --release 11 -cp "$jar" -d "$obj/classes" $(find "$here/android/java" -name '*.java')
"$bt/d8" --release --min-api $min --lib "$jar" --output "$obj/dex" $(find "$obj/classes" -name '*.class')
"$bt/aapt2" compile --dir "$here/android/res" -o "$obj/res.zip"
"$bt/aapt2" link -o "$obj/unsigned.apk" -I "$jar" --manifest "$here/android/AndroidManifest.xml" \
    --min-sdk-version $min --target-sdk-version $target_sdk --version-code "$build" --version-name "$version" "$obj/res.zip"
cp "$obj/dex/classes.dex" "$obj/apk/"
cp "$so" "$obj/apk/lib/$abi/"
(cd "$obj/apk" && zip -q -r "$obj/unsigned.apk" classes.dex lib)

# 3. align, then sign (v2/v3 signatures)
badging=$("$bt/aapt2" dump badging "$obj/unsigned.apk")
[[ $badging == *"versionCode='$build'"* ]] || { echo "the APK's versionCode isn't $build" >&2; exit 1; }
mkdir -p "$out"
apk=$out/sheaf-convert-$version-android-$([ "$target" = aarch64 ] && echo arm64 || echo x86_64).apk
"$bt/zipalign" -f -p 4 "$obj/unsigned.apk" "$obj/aligned.apk"
BARLEY_KEYSTORE_PASS=$BARLEY_KEYSTORE_PASS "$bt/apksigner" sign --ks "$keystore" --ks-key-alias "$alias" \
    --ks-pass env:BARLEY_KEYSTORE_PASS --key-pass env:BARLEY_KEYSTORE_PASS --out "$apk" "$obj/aligned.apk"
rm -f "$apk.idsig"
"$bt/apksigner" verify --print-certs "$apk" | grep -E "Signer #1 certificate (DN|SHA-256)"
(cd "$out" && sha256sum "$(basename "$apk")" > "$(basename "$apk").sha256")
echo "wrote $apk ($(du -h "$apk" | cut -f1)); SHA-256 in $apk.sha256"
