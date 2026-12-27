#!/usr/bin/env bash
# Kopiuje aplikację webową (web/) do docs/app, skąd GitHub Pages serwuje
# wersję DEMO (tryb demo wykrywany po hostname github.io w web/app.js).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
mkdir -p "$ROOT/docs/app"
cp "$ROOT/web/index.html" "$ROOT/web/app.js" "$ROOT/web/styles.css" "$ROOT/web/icon.svg" "$ROOT/web/icon-180.png" "$ROOT/web/icon-512.png" "$ROOT/web/manifest.webmanifest" "$ROOT/docs/app/"
echo "Zsynchronizowano docs/app z web/."
