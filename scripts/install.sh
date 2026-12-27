#!/usr/bin/env bash
# Instalator Tag Gallery dla Linuksa.
#
# Buduje (opcjonalnie) wersję release i instaluje:
#   * plik binarny      -> ~/.local/bin/tag-gallery (lub $BINDIR)
#   * ikonę             -> ~/.local/share/icons/hicolor/scalable/apps/tag-gallery.svg
#   * wpis .desktop     -> ~/.local/share/applications/tag-gallery.desktop
#
# Użycie:
#   ./scripts/install.sh              # zbuduj i zainstaluj
#   ./scripts/install.sh --no-build   # zainstaluj istniejący target/release/tag-gallery
#   BINDIR=/usr/local/bin ./scripts/install.sh   # własny katalog binarek (wymaga uprawnień)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD=1
for arg in "$@"; do
  case "$arg" in
    --no-build) BUILD=0 ;;
    -h|--help)
      sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "Nieznana opcja: $arg (użyj --help)" >&2
      exit 2
      ;;
  esac
done

BINDIR="${BINDIR:-$HOME/.local/bin}"
ICONDIR="${ICONDIR:-$HOME/.local/share/icons/hicolor/scalable/apps}"
APPDIR="${APPDIR:-$HOME/.local/share/applications}"

if [[ "$BUILD" == "1" ]]; then
  # Native GTK/WebKit window when the system dev libraries are available
  # (Fedora: sudo dnf install webkit2gtk4.1-devel gtk3-devel). Without them
  # the same `app` command opens a dedicated browser app window instead.
  FEATURES=()
  if pkg-config --exists webkit2gtk-4.1 gtk+-3.0 2>/dev/null; then
    FEATURES=(--features native-window)
    echo "==> Wykryto webkit2gtk-4.1 + gtk3 — buduję z NATYWNYM oknem (native-window)"
  else
    echo "==> Brak webkit2gtk-4.1/gtk3 — buduję wariant z oknem przeglądarki (--app)"
    echo "    (natywne okno GTK: sudo dnf install webkit2gtk4.1-devel gtk3-devel)"
  fi
  echo "==> Budowanie wersji release (cargo build --release ${FEATURES[*]:-})..."
  (cd "$ROOT" && cargo build --release "${FEATURES[@]}")
fi

BIN="$ROOT/target/release/tag-gallery"
if [[ ! -x "$BIN" ]]; then
  echo "Błąd: nie znaleziono zbudowanej binarki $BIN. Uruchom bez --no-build." >&2
  exit 1
fi

echo "==> Instalowanie binarki do $BINDIR"
mkdir -p "$BINDIR"
install -m 0755 "$BIN" "$BINDIR/tag-gallery"

if [ -f "$ROOT/scripts/propozycje-tag.py" ]; then
  echo "==> Instalowanie propozycje-tag do $BINDIR"
  install -m 0755 "$ROOT/scripts/propozycje-tag.py" "$BINDIR/propozycje-tag"
fi
if [ -f "$ROOT/propozycje/propozycje-900.txt" ]; then
  mkdir -p "$HOME/.local/share/propozycje-tag"
  install -m 0644 "$ROOT/propozycje/propozycje-900.txt" "$HOME/.local/share/propozycje-tag/propozycje.txt"
fi

echo "==> Instalowanie ikony do $ICONDIR"
mkdir -p "$ICONDIR"
install -m 0644 "$ROOT/web/icon.svg" "$ICONDIR/tag-gallery.svg"

echo "==> Instalowanie wpisu .desktop do $APPDIR"
mkdir -p "$APPDIR"
sed "s|^Exec=tag-gallery |Exec=$BINDIR/tag-gallery |" \
  "$ROOT/packaging/tag-gallery.desktop" > "$APPDIR/tag-gallery.desktop"
chmod 0644 "$APPDIR/tag-gallery.desktop"

# Odświeżenie cache menu/ikon (najlepszym wysiłkiem; może nie istnieć).
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APPDIR" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$HOME/.local/share/icons/hicolor" >/dev/null 2>&1 || true

echo
echo "Zainstalowano Tag Gallery."
echo "  Binarka: $BINDIR/tag-gallery"
echo "  Uruchomienie:  tag-gallery app   (lub ikona Tag Gallery w menu aplikacji)"
if [[ ":$PATH:" != *":$BINDIR:"* ]]; then
  echo
  echo "Uwaga: katalog $BINDIR nie jest w \$PATH. Dodaj do ~/.profile:"
  echo "  export PATH=\"$BINDIR:\$PATH\""
fi
