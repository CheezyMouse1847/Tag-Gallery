#!/usr/bin/env bash
# Tag Gallery - budowa AppImage (Linux x86_64)
#
# UWAGA: AppImage wymaga systemowych libwebkit2gtk-4.1 i libgtk-3 na
# hoscie (binarka ich nie bundluje). Na przyklad:
#   Fedora:        sudo dnf install webkit2gtk4.1 gtk3
#   Ubuntu/Debian: sudo apt install libwebkit2gtk-4.1-0 libgtk-3-0
#
# Uzycie:
#   ./scripts/package-appimage.sh
#   OUT=/tmp/wynik.AppImage TAG_GALLERY_APPDIR=/tmp/AppDir ./scripts/package-appimage.sh
#
# Zmienne srodowiskowe:
#   OUT                  wynikowy plik AppImage
#                        (domyslnie: <repo>/dist/tag-gallery-x86_64.AppImage)
#   TAG_GALLERY_APPDIR   katalog AppDir (domyslnie katalog tymczasowy,
#                        usuwany po zbudowaniu; ustawiona wartosc
#                        jest zachowywana do inspekcji)
#   TAG_GALLERY_BIN      zrodlowa binarka
#                        (domyslnie: <repo>/target/release/tag-gallery)
#   APPIMAGETOOL_BIN     sciezka do appimagetool
#                        (domyslnie: z PATH albo /tmp/opencode/appimagetool)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${TAG_GALLERY_BIN:-$ROOT/target/release/tag-gallery}"
DESKTOP_SRC="$ROOT/packaging/tag-gallery.desktop"
ICON_PNG_SRC="$ROOT/web/icon-512.png"
ICON_SVG_SRC="$ROOT/web/icon.svg"
TOOL_URL="https://github.com/AppImage/AppImageKit/releases/download/continuous/appimagetool-x86_64.AppImage"
TOOL_DEFAULT="/tmp/opencode/appimagetool"

usage() {
  echo "Uzycie: $0 [--help]"
  echo "  OUT=...                  wynikowy AppImage (domyslnie: $ROOT/dist/tag-gallery-x86_64.AppImage)"
  echo "  TAG_GALLERY_APPDIR=...   katalog AppDir (domyslnie: katalog tymczasowy)"
  echo "  TAG_GALLERY_BIN=...      binarka zrodlowa (domyslnie: $ROOT/target/release/tag-gallery)"
  echo "  APPIMAGETOOL_BIN=...     appimagetool (domyslnie: z PATH albo $TOOL_DEFAULT)"
}

for arg in "$@"; do
  case "$arg" in
    -h|--help) usage; exit 0 ;;
    *) echo "Nieznana opcja: $arg" >&2; usage >&2; exit 2 ;;
  esac
done

# --- Sciezki wyjsciowe (OUT / TAG_GALLERY_APPDIR) -------------------------
OUT="${OUT:-$ROOT/dist/tag-gallery-x86_64.AppImage}"
case "$OUT" in
  /*) ;;
  *) OUT="$(pwd)/$OUT" ;;
esac

TMP_ROOT=""
if [[ -n "${TAG_GALLERY_APPDIR:-}" ]]; then
  APPDIR="$TAG_GALLERY_APPDIR"
  case "$APPDIR" in
    /*) ;;
    *) APPDIR="$(pwd)/$APPDIR" ;;
  esac
  if [[ -z "$APPDIR" || "$APPDIR" == "/" || "$APPDIR" == "$ROOT" || "$APPDIR" == "$HOME" ]]; then
    echo "Blad: niebezpieczna sciezka TAG_GALLERY_APPDIR: $APPDIR" >&2
    exit 1
  fi
else
  TMP_ROOT="$(mktemp -d)"
  APPDIR="$TMP_ROOT/AppDir"
fi

EXTRACT_TMP=""
cleanup() {
  if [[ -n "$EXTRACT_TMP" && -d "$EXTRACT_TMP" && "$EXTRACT_TMP" == /tmp/* ]]; then
    rm -rf "$EXTRACT_TMP"
  fi
  if [[ -n "$TMP_ROOT" && -d "$TMP_ROOT" && "$TMP_ROOT" == /tmp/* ]]; then
    rm -rf "$TMP_ROOT"
  fi
}
trap cleanup EXIT

# --- Kontrola plikow zrodlowych --------------------------------------------
if [[ ! -x "$BIN" ]]; then
  cat >&2 <<EOF
Blad: brak wykonywalnej binarki: $BIN
Zbuduj ja najpierw:
  cargo build --release --features native-window
albo wskaz inna binarke zmienna TAG_GALLERY_BIN=...
EOF
  exit 1
fi
for src in "$DESKTOP_SRC" "$ICON_PNG_SRC" "$ICON_SVG_SRC"; do
  if [[ ! -f "$src" ]]; then
    echo "Blad: brak pliku zrodlowego: $src" >&2
    exit 1
  fi
done

# --- Budowa AppDir ----------------------------------------------------------
echo "==> Buduje AppDir: $APPDIR"
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" \
         "$APPDIR/usr/share/applications" \
         "$APPDIR/usr/share/icons/hicolor/scalable/apps"

install -m 0755 "$BIN" "$APPDIR/usr/bin/tag-gallery"

cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "${0}")")"
exec "$HERE/usr/bin/tag-gallery" "$@"
EOF
chmod +x "$APPDIR/AppRun"

# Exec wzgledny wg konwencji AppImage: AppRun znajduje sie w korzeniu AppDir.
sed 's|^Exec=.*|Exec=AppRun|' "$DESKTOP_SRC" > "$APPDIR/tag-gallery.desktop"
cp "$APPDIR/tag-gallery.desktop" "$APPDIR/usr/share/applications/tag-gallery.desktop"

install -m 0644 "$ICON_PNG_SRC" "$APPDIR/icon.png"
ln -sf icon.png "$APPDIR/.DirIcon"
# appimagetool (continuous) wymaga ikony o nazwie z pola Icon= w korzeniu
# AppDir; bez tag-gallery.png konczy sie cichym bledem (exit 1).
ln -sf icon.png "$APPDIR/tag-gallery.png"
install -m 0644 "$ICON_SVG_SRC" "$APPDIR/usr/share/icons/hicolor/scalable/apps/tag-gallery.svg"

# --- appimagetool: z PATH albo pobierz do /tmp/opencode/appimagetool -------
ensure_appimagetool() {
  if [[ -n "${APPIMAGETOOL_BIN:-}" ]]; then
    if [[ ! -x "$APPIMAGETOOL_BIN" ]]; then
      echo "Blad: APPIMAGETOOL_BIN wskazuje nieistniejacy/ niewykonywalny plik: $APPIMAGETOOL_BIN" >&2
      exit 1
    fi
    printf '%s' "$APPIMAGETOOL_BIN"
    return
  fi
  if command -v appimagetool >/dev/null 2>&1; then
    command -v appimagetool
    return
  fi
  local tool="$TOOL_DEFAULT"
  if [[ ! -x "$tool" ]]; then
    echo "==> Pobieram appimagetool: $TOOL_URL" >&2
    mkdir -p "$(dirname "$tool")"
    if command -v curl >/dev/null 2>&1; then
      curl -fL -o "$tool" "$TOOL_URL"
    elif command -v wget >/dev/null 2>&1; then
      wget -O "$tool" "$TOOL_URL"
    else
      echo "Blad: brak narzedzia do pobrania (ani curl, ani wget)." >&2
      echo "      Pobierz recznie: $TOOL_URL -> $tool" >&2
      exit 1
    fi
    chmod +x "$tool"
  fi
  printf '%s' "$tool"
}
TOOL_BIN="$(ensure_appimagetool)"
echo "==> appimagetool: $TOOL_BIN"

# --- Budowa AppImage (probuj bezposrednio, fallback bez FUSE) --------------
mkdir -p "$(dirname "$OUT")"
rm -f "$OUT"

build_failed_direct=0
if ARCH=x86_64 "$TOOL_BIN" "$APPDIR" "$OUT"; then
  :
else
  build_failed_direct=1
fi

if [[ "$build_failed_direct" == "1" || ! -s "$OUT" ]]; then
  echo "==> Bezposrednie uruchomienie appimagetool nie powiodlo sie (prawdopodobnie brak FUSE); proba przez --appimage-extract..." >&2
  rm -f "$OUT"
  EXTRACT_TMP="$(mktemp -d)"
  ( cd "$EXTRACT_TMP" && "$TOOL_BIN" --appimage-extract >/dev/null )
  EXTRACTED_TOOL="$EXTRACT_TMP/squashfs-root/usr/bin/appimagetool"
  if [[ ! -x "$EXTRACTED_TOOL" ]]; then
    EXTRACTED_TOOL="$(find "$EXTRACT_TMP/squashfs-root" -type f -name appimagetool -perm -u=x 2>/dev/null | head -n 1 || true)"
  fi
  if [[ -z "$EXTRACTED_TOOL" || ! -x "$EXTRACTED_TOOL" ]]; then
    echo "Blad: nie znaleziono wyekstrahowanego appimagetool w $EXTRACT_TMP/squashfs-root/usr/bin/" >&2
    exit 1
  fi
  # Wyekstrahowany appimagetool potrzebuje bibliotek z AppImage (np. libgpgme),
  # ktore na hoscie moga nie istniec - dolacz je przez LD_LIBRARY_PATH.
  LD_LIBRARY_PATH="$EXTRACT_TMP/squashfs-root/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
  PATH="$EXTRACT_TMP/squashfs-root/usr/bin:$PATH" \
    ARCH=x86_64 "$EXTRACTED_TOOL" "$APPDIR" "$OUT"
fi

if [[ ! -s "$OUT" ]]; then
  echo "Blad: wynikowy AppImage nie powstal: $OUT" >&2
  exit 1
fi
chmod +x "$OUT"

SIZE="$(stat -c%s "$OUT")"
SHA256="$(sha256sum "$OUT" | awk '{print $1}')"
echo "Gotowe: $OUT"
echo "Rozmiar: $SIZE B"
echo "SHA256: $SHA256"
