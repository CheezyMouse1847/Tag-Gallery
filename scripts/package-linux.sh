#!/usr/bin/env bash
# Buduje paczke Linux x86_64 (.tar.gz): binarka release + instalator + ikony + README.
# Uzycie: ./scripts/package-linux.sh [--no-build]
#   --no-build  pomija cargo build (uzywa istniejacego target/release/tag-gallery)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BUILD=1
for arg in "$@"; do
  case "$arg" in
    --no-build) BUILD=0 ;;
    *) echo "Nieznana opcja: $arg" >&2; exit 2 ;;
  esac
done

cd "$ROOT"
if [[ "$BUILD" == "1" ]]; then
  FEATURES=()
  if pkg-config --exists webkit2gtk-4.1 gtk+-3.0 2>/dev/null; then
    FEATURES=(--features native-window)
    echo "==> Buduje z natywnym oknem GTK/WebKit (native-window)"
  else
    echo "==> Brak webkit2gtk-4.1/gtk3 — wariant z oknem przegladarki"
  fi
  cargo build --release "${FEATURES[@]}"
fi

BIN="$ROOT/target/release/tag-gallery"
[ -x "$BIN" ] || { echo "Brak binarki $BIN" >&2; exit 1; }

STAGE="$(mktemp -d)"
PKG="$STAGE/tag-gallery-linux-x86_64"
mkdir -p "$PKG"
install -m 0755 "$BIN" "$PKG/tag-gallery"
cp "$ROOT/packaging/tag-gallery.desktop" "$PKG/tag-gallery.desktop"
cp "$ROOT/web/icon.svg" "$PKG/icon.svg"
cp "$ROOT/web/icon-512.png" "$PKG/icon-512.png"

cat > "$PKG/install.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
BINDIR="${BINDIR:-$HOME/.local/bin}"
ICONDIR="${ICONDIR:-$HOME/.local/share/icons/hicolor/scalable/apps}"
APPDIR="${APPDIR:-$HOME/.local/share/applications}"
mkdir -p "$BINDIR" "$ICONDIR" "$APPDIR"
install -m 0755 "$HERE/tag-gallery" "$BINDIR/tag-gallery"
install -m 0644 "$HERE/icon.svg" "$ICONDIR/tag-gallery.svg"
sed "s|^Exec=tag-gallery |Exec=$BINDIR/tag-gallery |" "$HERE/tag-gallery.desktop" > "$APPDIR/tag-gallery.desktop"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APPDIR" >/dev/null 2>&1 || true
echo "Zainstalowano. Uruchom: tag-gallery app (lub ikona w menu aplikacji)"
EOF
chmod +x "$PKG/install.sh"

cat > "$PKG/README.txt" <<'EOF'
Tag Gallery — Linux x86_64

Wymagania (natywne okno GTK/WebKit):
  Fedora: sudo dnf install webkit2gtk4.1 gtk3
  Ubuntu/Debian: sudo apt install libwebkit2gtk-4.1-0 libgtk-3-0

Instalacja:
  ./install.sh            (binarka -> ~/.local/bin, ikona + wpis w menu)

Uruchomienie:
  tag-gallery app         (okno aplikacji; serwer na porcie 3037)

Albo bez instalacji:
  ./tag-gallery serve --host 127.0.0.1 --port 3037   (wersja webowa w przegladarce)
EOF

mkdir -p "$ROOT/dist"
OUT="$ROOT/dist/tag-gallery-linux-x86_64.tar.gz"
tar -czf "$OUT" -C "$STAGE" tag-gallery-linux-x86_64
rm -rf "$STAGE"
echo "Gotowe: $OUT ($(stat -c%s "$OUT") B)"
sha256sum "$OUT" | awk '{print $1, "tag-gallery-linux-x86_64.tar.gz"}'
