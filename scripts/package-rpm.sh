#!/usr/bin/env bash
# Buduje pakiet RPM aplikacji Tag Gallery z gotowej binarki (prebuilt).
# Specyfikacja: packaging/tag-gallery.spec (Source0 = binarka bez rozszerzenia).
#
# Użycie:
#   ./scripts/package-rpm.sh
#   VERSION=1.3.0 BIN=target/release/tag-gallery OUT=dist/custom.rpm ./scripts/package-rpm.sh
#
# Zmienne środowiskowe:
#   VERSION  Wersja pakietu (domyślnie: 1.2.0). Gdy różna od 1.2.0, skrypt
#            podmienia linię "Version:" w tymczasowej kopii speca (sed).
#   BIN      Ścieżka do binarki (domyślnie: <repo>/target/release/tag-gallery).
#            Musi istnieć i być wykonywalna.
#   OUT      Ścieżka wynikowego .rpm
#            (domyślnie: <repo>/dist/tag-gallery-${VERSION}-1.x86_64.rpm).
#
# Wymaga: rpmbuild (Fedora/RHEL: sudo dnf install rpm-build;
#         Debian/Ubuntu: sudo apt install rpm).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"

VERSION="${VERSION:-1.2.0}"
BIN="${BIN:-$ROOT/target/release/tag-gallery}"
OUT="${OUT:-$ROOT/dist/tag-gallery-${VERSION}-1.x86_64.rpm}"

SPEC_SRC="$ROOT/packaging/tag-gallery.spec"
DESKTOP_SRC="$ROOT/packaging/tag-gallery.desktop"
ICON_SRC="$ROOT/web/icon.svg"

# --- Walidacja ---
if [[ -z "$VERSION" ]]; then
  echo "Błąd: VERSION jest puste." >&2
  exit 1
fi
if [[ ! "$VERSION" =~ ^[0-9A-Za-z._+~]+$ ]]; then
  echo "Błąd: VERSION='$VERSION' zawiera niedozwolone znaki (dozwolone: litery, cyfry, . _ + ~)." >&2
  exit 1
fi

if ! command -v rpmbuild >/dev/null 2>&1; then
  echo "Błąd: nie znaleziono 'rpmbuild' w PATH." >&2
  echo "Zainstaluj go np. przez:" >&2
  echo "  Fedora/RHEL:      sudo dnf install rpm-build" >&2
  echo "  Debian/Ubuntu:    sudo apt install rpm" >&2
  echo "  openSUSE:         sudo zypper install rpm-build" >&2
  exit 1
fi

if [[ ! -f "$BIN" ]]; then
  echo "Błąd: brak binarki: $BIN" >&2
  echo "Zbuduj ją (cargo build --release) lub ustaw BIN=/ścieżka/do/tag-gallery." >&2
  exit 1
fi
if [[ ! -x "$BIN" ]]; then
  echo "Błąd: binarka nie jest wykonywalna: $BIN (chmod +x "$BIN")" >&2
  exit 1
fi

for f in "$SPEC_SRC" "$DESKTOP_SRC" "$ICON_SRC"; do
  if [[ ! -f "$f" ]]; then
    echo "Błąd: brak wymaganego pliku: $f" >&2
    exit 1
  fi
done

# --- Tymczasowy topdir rpmbuild ---
TOPDIR="$(mktemp -d)"
cleanup() {
  if [[ -n "${TOPDIR:-}" && -d "${TOPDIR:-}" ]]; then
    rm -rf "$TOPDIR"
  fi
}
trap cleanup EXIT INT TERM

mkdir -p "$TOPDIR/BUILD" "$TOPDIR/RPMS" "$TOPDIR/SOURCES" "$TOPDIR/SPECS" "$TOPDIR/SRPMS"

install -m 0755 "$BIN" "$TOPDIR/SOURCES/tag-gallery"
install -m 0644 "$ICON_SRC" "$TOPDIR/SOURCES/icon.svg"
install -m 0644 "$DESKTOP_SRC" "$TOPDIR/SOURCES/tag-gallery.desktop"
install -m 0644 "$SPEC_SRC" "$TOPDIR/SPECS/tag-gallery.spec"

# Spec ma zakodowane "Version: 1.2.0" — dla innej wersji podmieniaj w kopii.
# (Samo --define "version ..." nie nadpisuje tagu Version:, więc sed jest potrzebny.)
SPEC_COPY="$TOPDIR/SPECS/tag-gallery.spec"
if [[ "$VERSION" != "1.2.0" ]]; then
  sed -i "s/^Version:.*/Version:        ${VERSION}/" "$SPEC_COPY"
fi

# --- Build ---
echo "==> Buduję RPM: tag-gallery $VERSION (binarka: $BIN)"
rpmbuild -bb \
  --define "_topdir $TOPDIR" \
  "$SPEC_COPY"

# Znajdź wynikowy pakiet (nazwa może zawierać suffix %{?dist}, np. .fc41).
BUILT_RPM="$(find "$TOPDIR/RPMS" -type f -name "tag-gallery-${VERSION}-*.rpm" | sort | head -n 1)"
if [[ -z "$BUILT_RPM" || ! -f "$BUILT_RPM" ]]; then
  echo "Błąd: rpmbuild nie utworzył oczekiwanego pliku tag-gallery-${VERSION}-*.rpm w $TOPDIR/RPMS." >&2
  find "$TOPDIR" -type f -name '*.rpm' >&2 || true
  exit 1
fi

mkdir -p "$(dirname "$OUT")"
cp -f "$BUILT_RPM" "$OUT"

SIZE="$(stat -c%s "$OUT" 2>/dev/null || stat -f%z "$OUT")"
echo "Gotowe: $OUT ($SIZE B)"
if command -v sha256sum >/dev/null 2>&1; then
  sha256sum "$OUT" | awk '{print $1, $2}'
elif command -v shasum >/dev/null 2>&1; then
  shasum -a 256 "$OUT" | awk '{print $1, $2}'
else
  echo "Uwaga: brak sha256sum/shasum — nie wypisano sumy kontrolnej." >&2
fi
