#!/usr/bin/env bash
# Kopiuje aplikację webową (web/) do docs/app, skąd GitHub Pages serwuje
# pełną wersję webową (działającą w przeglądarce bez serwera; app.js wykrywa
# hosting statyczny po hostname github.io i łączy się ze źródłami bezpośrednio).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
mkdir -p "$ROOT/docs/app"
cp "$ROOT/web/index.html" "$ROOT/web/app.js" "$ROOT/web/styles.css" "$ROOT/web/icon.svg" "$ROOT/web/dict.js" "$ROOT/web/icon-180.png" "$ROOT/web/icon-512.png" "$ROOT/web/manifest.webmanifest" "$ROOT/web/zuza-avatar-v1.png" "$ROOT/web/zuza-avatar-v2.jpg" "$ROOT/docs/app/"
echo "Zsynchronizowano docs/app z web/."
