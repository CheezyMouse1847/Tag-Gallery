#!/usr/bin/env bash
# Tag Gallery — ręczny build APK (bez Gradle): aapt2 + javac + d8 + zipalign + apksigner.
# Idempotentny: można uruchamiać wielokrotnie, katalogi budowania są czyszczone.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(dirname "$SCRIPT_DIR")"
ANDROID_DIR="$ROOT/android"
BUILD_DIR="$ANDROID_DIR/build"
CLASSES_DIR="$BUILD_DIR/classes"
DEX_DIR="$BUILD_DIR/dex"
OUTPUTS_DIR="$BUILD_DIR/outputs"

# --- Lokalizacja Android SDK -------------------------------------------------
SDK_DIR="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/opt/android-sdk}}"
BUILD_TOOLS_DIR="$(ls -d "$SDK_DIR"/build-tools/*/ 2>/dev/null | sort -V | tail -n 1)"
PLATFORM_DIR=""
for d in "$SDK_DIR"/platforms/android-*/; do
    [ -f "$d/android.jar" ] && PLATFORM_DIR="$d"
done
[ -n "$BUILD_TOOLS_DIR" ] || { echo "Brak build-tools w $SDK_DIR" >&2; exit 1; }
[ -n "$PLATFORM_DIR" ] || { echo "Brak platforms/android-*/android.jar w $SDK_DIR" >&2; exit 1; }
BUILD_TOOLS_DIR="${BUILD_TOOLS_DIR%/}"
PLATFORM_DIR="${PLATFORM_DIR%/}"

AAPT2="$BUILD_TOOLS_DIR/aapt2"
D8="$BUILD_TOOLS_DIR/d8"
ZIPALIGN="$BUILD_TOOLS_DIR/zipalign"
APKSIGNER="$BUILD_TOOLS_DIR/apksigner"
ANDROID_JAR="$PLATFORM_DIR/android.jar"

for tool in "$AAPT2" "$D8" "$ZIPALIGN" "$APKSIGNER" "$ANDROID_JAR"; do
    [ -e "$tool" ] || { echo "Brak narzędzia: $tool" >&2; exit 1; }
done

# JDK (javac): $JAVA_HOME, potem PATH, potem typowe lokalizacje instalacji.
JAVAC_BIN=""
if [ -n "${JAVA_HOME:-}" ] && [ -x "$JAVA_HOME/bin/javac" ]; then
    JAVAC_BIN="$JAVA_HOME/bin/javac"
elif command -v javac >/dev/null; then
    JAVAC_BIN="$(command -v javac)"
else
    for cand in /usr/lib/jvm/*/bin/javac "$HOME"/opt/jdk*/bin/javac; do
        if [ -x "$cand" ]; then JAVAC_BIN="$cand"; break; fi
    done
fi
[ -n "$JAVAC_BIN" ] || { echo "Brak javac — zainstaluj JDK albo ustaw JAVA_HOME" >&2; exit 1; }
JAVA_HOME="$(dirname "$(dirname "$JAVAC_BIN")")"
export JAVA_HOME
export PATH="$JAVA_HOME/bin:$PATH"
command -v zip >/dev/null || { echo "Brak zip w PATH" >&2; exit 1; }
command -v keytool >/dev/null || { echo "Brak keytool w PATH" >&2; exit 1; }

echo "SDK: $SDK_DIR"
echo "build-tools: $BUILD_TOOLS_DIR"
echo "android.jar: $ANDROID_JAR"

# --- Czyszczenie katalogów roboczych -----------------------------------------
mkdir -p "$CLASSES_DIR" "$DEX_DIR" "$OUTPUTS_DIR"
rm -rf "$CLASSES_DIR"/* "$DEX_DIR"/* "$OUTPUTS_DIR"/tag-gallery.apk

COMPILED_RES="$BUILD_DIR/res.zip"
UNSIGNED_APK="$BUILD_DIR/tag-gallery-unsigned.apk"
ALIGNED_APK="$BUILD_DIR/tag-gallery-aligned.apk"
rm -f "$COMPILED_RES" "$UNSIGNED_APK" "$ALIGNED_APK"

# --- 1. aapt2 compile zasobów --------------------------------------------------
echo "==> aapt2 compile"
"$AAPT2" compile --dir "$ANDROID_DIR/res" -o "$COMPILED_RES"

# --- 2. javac -------------------------------------------------------------------
echo "==> javac"
mapfile -t JAVA_SOURCES < <(find "$ANDROID_DIR/src" -name '*.java' | sort)
[ "${#JAVA_SOURCES[@]}" -gt 0 ] || { echo "Brak źródeł Java w $ANDROID_DIR/src" >&2; exit 1; }

# Próbuj --release 17, w razie niepowodzenia fallback do 11 (zgodność z d8).
if ! "$JAVAC_BIN" --release 17 -cp "$ANDROID_JAR" -d "$CLASSES_DIR" "${JAVA_SOURCES[@]}"; then
    echo "javac --release 17 nie powiódł się, ponawiam z --release 11"
    rm -rf "$CLASSES_DIR"/*
    "$JAVAC_BIN" --release 11 -cp "$ANDROID_JAR" -d "$CLASSES_DIR" "${JAVA_SOURCES[@]}"
fi

# --- 3. d8 (dex) ------------------------------------------------------------------
echo "==> d8"
mapfile -t CLASS_FILES < <(find "$CLASSES_DIR" -name '*.class' | sort)
"$D8" --lib "$ANDROID_JAR" --min-api 26 --output "$DEX_DIR" "${CLASS_FILES[@]}"

# --- 4. aapt2 link (manifest + zasoby) --------------------------------------------
echo "==> aapt2 link"
"$AAPT2" link \
    -o "$UNSIGNED_APK" \
    --manifest "$ANDROID_DIR/AndroidManifest.xml" \
    -I "$ANDROID_JAR" \
    --min-sdk-version 26 \
    --target-sdk-version 34 \
    --auto-add-overlay \
    "$COMPILED_RES"

# --- 5. dex do APK ------------------------------------------------------------------
echo "==> zip (classes.dex)"
(cd "$DEX_DIR" && zip -q "$UNSIGNED_APK" classes.dex)

# --- 6. zipalign ---------------------------------------------------------------------
echo "==> zipalign"
"$ZIPALIGN" -f -p 4 "$UNSIGNED_APK" "$ALIGNED_APK"

# --- 7. Podpisywanie (klucz lokalny, poza repo) ---------------------------------------
KEYSTORE_DIR="$HOME/.local/share/tag-gallery"
KEYSTORE="$KEYSTORE_DIR/android-signing.keystore"
mkdir -p "$KEYSTORE_DIR"
if [ ! -f "$KEYSTORE" ]; then
    echo "==> keytool: generowanie lokalnego keystore ($KEYSTORE)"
    keytool -genkeypair \
        -keystore "$KEYSTORE" \
        -alias tagallery \
        -keyalg RSA -keysize 2048 -validity 10000 \
        -storepass android -keypass android \
        -dname "CN=Tag Gallery, O=Tag Gallery, C=PL"
fi

echo "==> apksigner"
"$APKSIGNER" sign \
    --ks "$KEYSTORE" \
    --ks-key-alias tagallery \
    --ks-pass pass:android \
    --key-pass pass:android \
    --out "$OUTPUTS_DIR/tag-gallery.apk" \
    "$ALIGNED_APK"

# --- 8. Kopie wyniku --------------------------------------------------------------------
mkdir -p "$HOME/Pobrane"
cp "$OUTPUTS_DIR/tag-gallery.apk" "$HOME/Pobrane/tag-gallery.apk"

echo "Gotowe:"
echo "  $OUTPUTS_DIR/tag-gallery.apk"
echo "  $HOME/Pobrane/tag-gallery.apk"
