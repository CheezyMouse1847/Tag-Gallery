#!/usr/bin/env bash
# Buduje niepodpisane IPA Tag Gallery iOS (xtool, bez Maca) i aktualizuje
# zrodlo AltStore/SideStore (docs/altstore-source.json), dzieki ktoremu
# AltStore/SideStore na telefonie sam wykrywa i pobiera aktualizacje.
# Uzycie: ./scripts/build-ios.sh [--publish]
#   --publish dodatkowo wrzuca IPA do GitHub Release "ios-ipa" (URL w zrodle).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if ! command -v swift >/dev/null 2>&1; then
  export PATH="$HOME/opt/swift-6.4.4-RELEASE-fedora41/usr/bin:$PATH"
fi
XTOOL="${XTOOL:-$HOME/.local/bin/xtool}"
[ -x "$XTOOL" ] || { echo "Brak xtool: $XTOOL (patrz ios/TagGalleryiOS/README.md)"; exit 1; }
command -v swift >/dev/null 2>&1 || { echo "Brak swift w PATH (patrz ios/TagGalleryiOS/README.md)"; exit 1; }

BUILD_NUM="$(git rev-list --count HEAD)"
VERSION="1.0.${BUILD_NUM}"

echo "== xtool dev build (release) =="
(cd ios/TagGalleryiOS && "$XTOOL" dev build -c release)

APP="ios/TagGalleryiOS/xtool/TagGalleryiOS.app"
[ -d "$APP" ] || { echo "Brak zbudowanej aplikacji: $APP"; exit 1; }

echo "== wersja $VERSION, nazwa 'Tag Gallery' =="
python3 - "$APP/Info.plist" "$VERSION" <<'PY'
import plistlib, sys
path, version = sys.argv[1], sys.argv[2]
with open(path, "rb") as f:
    d = plistlib.load(f)
d["CFBundleShortVersionString"] = version
d["CFBundleVersion"] = version
d["CFBundleDisplayName"] = "Tag Gallery"
d["NSPhotoLibraryAddUsageDescription"] = "Tag Gallery zapisuje wybrane zdjecia bezposrednio w Twojej bibliotece zdjec."
d["NSFaceIDUsageDescription"] = "Tag Gallery uzywa Face ID (lub kodu blokady), aby odblokowac aplikacje."
# Ikona legacy (xtool na Linuksie nie kompiluje .xcassets — brak dzialajacego actool):
d["CFBundleIcons"] = {"CFBundlePrimaryIcon": {"CFBundleIconFiles": [
    "Icon-20@2x", "Icon-20@3x", "Icon-29@2x", "Icon-29@3x",
    "Icon-40@2x", "Icon-40@3x", "Icon-60@2x", "Icon-60@3x",
]}}
d["CFBundleIconFile"] = "Icon-60@2x.png"
# Bonjour/LAN: wykrywanie serwera PC w sieci lokalnej + HTTP do sieci lokalnej (ATS).
d["NSBonjourServices"] = ["_taggallery._tcp"]
d["NSLocalNetworkUsageDescription"] = "Tag Gallery wykrywa serwer Tag Gallery w sieci lokalnej i laczy sie z nim automatycznie."
d["NSAppTransportSecurity"] = {"NSAllowsLocalNetworking": True}
with open(path, "wb") as f:
    plistlib.dump(d, f)
print(path, "->", version)
PY

cp ios/TagGalleryiOS/Sources/TagGalleryiOS/Resources/Icons/*.png "$APP/"

OUT="${IOS_IPA_OUT:-$HOME/Pobrane/tag-gallery.ipa}"
mkdir -p "$(dirname "$OUT")"
echo "== pakowanie IPA -> $OUT =="
python3 - "$APP" "$OUT" <<'PY'
import os, sys, zipfile
app, out = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    for dirpath, dirnames, filenames in os.walk(app):
        for name in filenames:
            p = os.path.join(dirpath, name)
            z.write(p, os.path.join("Payload", os.path.relpath(p, os.path.dirname(app))))
print(out, os.path.getsize(out), "B")
PY

SIZE="$(stat -c%s "$OUT")"
DATE_UTC="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
echo "== aktualizacja docs/altstore-source.json (wersja $VERSION, $SIZE B) =="
python3 - "$VERSION" "$SIZE" "$DATE_UTC" <<'PY'
import json, sys
version, size, date = sys.argv[1], int(sys.argv[2]), sys.argv[3]
icon = "https://cheezymouse1847.github.io/Tag-Gallery/app/icon-512.png"
src = {
    "name": "Tag Gallery",
    "subtitle": "Galeria booru 18+ (iOS)",
    "description": "Natywny klient Tag Gallery na iPhone'a. Aktualizacje przez AltStore/SideStore z tego zrodla.",
    "iconURL": icon,
    "sourceURL": "https://cheezymouse1847.github.io/Tag-Gallery/altstore-source.json",
    "apps": [
        {
            "name": "Tag Gallery",
            "bundleIdentifier": "com.cheezymouse1847.taggallery",
            "developerName": "CheezyMouse1847",
            "localizedDescription": "Standalone: wyszukiwanie tagow PL/EN bezposrednio ze zrodel booru z telefonu, slownik PL->EN wbudowany, siatka wynikow i ulubione lokalnie. Opcjonalnie serwer PC w LAN (Pornhub, biblioteka plikow, synchronizacja ulubionych).",
            "iconURL": icon,
            "downloadURL": "https://github.com/CheezyMouse1847/Tag-Gallery/releases/download/ios-ipa/tag-gallery.ipa",
            "version": version,
            "versionDate": date,
            "versionDescription": f"Build {version} (automatyczna aktualizacja przez AltStore/SideStore).",
            "size": size,
        }
    ],
}
with open("docs/altstore-source.json", "w", encoding="utf-8") as f:
    json.dump(src, f, ensure_ascii=False, indent=2)
    f.write("\n")
print("docs/altstore-source.json zaktualizowane")
PY

if [ "${1:-}" = "--publish" ]; then
  echo "== publikacja IPA do GitHub Release ios-ipa =="
  if gh release view ios-ipa >/dev/null 2>&1; then
    gh release upload ios-ipa "$OUT" --clobber
  else
    gh release create ios-ipa "$OUT" --title "Tag Gallery iOS (AltStore/SideStore)" --notes "Niepodpisane IPA budowane przez xtool (scripts/build-ios.sh). Instalacja/aktualizacje: dodaj zrodlo https://cheezymouse1847.github.io/Tag-Gallery/altstore-source.json w AltStore lub SideStore."
  fi
fi

echo "Gotowe: $OUT"
echo "Zrodlo AltStore: https://cheezymouse1847.github.io/Tag-Gallery/altstore-source.json"
