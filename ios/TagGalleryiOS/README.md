# Tag Gallery iOS (przez xtool, bez Maca)

Natywny klient SwiftUI na iPhone'a zbudowany na Linuksie przy użyciu
[xtool](https://github.com/xtool-org/xtool) — zamiennika Xcode dla SwiftPM.
Aplikacja działa **standalone**: wyniki pobiera bezpośrednio ze źródeł
booru (Danbooru, e621, Gelbooru, Rule34, Safebooru, Konachan, Yandere),
a zapytania PL tłumaczy wbudowanym słownikiem (`DictData.swift`,
generowany przez `scripts/gen-ios-dict.py` z `web/dict.js`) — tak jak
wersja webowa. Opcjonalny serwer PC (`GET /api/search`, Pornhub,
biblioteka, synchronizacja ulubionych) ma pierwszeństwo, gdy adres
jest ustawiony i serwer odpowiada.

## Funkcje

- Bramka 18+ (jak w wersji webowej)
- Wyszukiwanie po tagach PL/EN; **puste pole = najnowsze ze wszystkich źródeł** (browse-all)
- Siatka wyników, podgląd posta z tagami (klik tagu dopisuje go do zapytania)
- Ulubione zapisywane lokalnie + synchronizowane z serwerem (PUT/DELETE)
- Ustawienia: adres serwera, token, **tryb incognito** (tylko `safe`),
  **filtr AI** (`all` / `noai` / `onlyai`)
- Pobieranie/udostępnianie oryginału przez ShareSheet

## Wymagania na tej maszynie (Fedora, bez sudo do instalacji bazowej)

```bash
# Swift 6.4.4 (Fedora 41 tarball działa na nowszych Fedorach)
mkdir -p ~/opt
curl -L -o /tmp/swift.tar.gz https://download.swift.org/swift-6.4.4-release/fedora41/swift-6.4.4-RELEASE/swift-6.4.4-RELEASE-fedora41.tar.gz
tar -xzf /tmp/swift.tar.gz -C ~/opt
export PATH="$HOME/opt/swift-6.4.4-RELEASE-fedora41/usr/bin:$PATH"

# xtool (AppImage z release 1.26.0; działa też bez FUSE po --appimage-extract)
curl -L -o ~/.local/bin/xtool https://github.com/xtool-org/xtool/releases/download/1.26.0/xtool-x86_64.AppImage
chmod +x ~/.local/bin/xtool
```

Zależności systemowe, których może brakować (jedno sudo od użytkownika):

```bash
sudo dnf install -y binutils gcc git libcurl-devel libxml2-devel libsqlite3x-devel ncurses-devel python3
```

## Budowanie

```bash
cd ios/TagGalleryiOS
export PATH="$HOME/opt/swift-6.4.4-RELEASE-fedora41/usr/bin:$PATH"

xtool sdk install     # pobiera Darwin SDK do SwiftPM (raz, duży download)
xtool dev build       # buduje .app/.ipa pod iOS
```

Instalacja na prawdziwym iPhonie wymaga logowania kontem Apple Developer
(darmowe provisioning ma limity, np. krótki termin certyfikatu):

```bash
xtool auth            # logowanie Apple ID w przeglądarce (robi użytkownik)
xtool devices         # wykrywa podłączone urządzenie po USB
xtool install <plik.ipa>
xtool launch com.cheezymouse1847.taggallery
```

## Połączenie z serwerem na komputerze

Telefon i komputer muszą być w tej samej sieci Wi-Fi. Na komputerze:

```bash
tag-gallery serve --host 0.0.0.0 --port 3037 --token "$(openssl rand -hex 24)"
```

W aplikacji: Ustawienia → adres `http://<IP-komputera>:3037` + ten sam token.
Bez adresu aplikacja działa standalone bezpośrednio ze źródeł booru.

## Budowanie i publikacja IPA ze źródłem AltStore (automatyczne aktualizacje)

```bash
./scripts/build-ios.sh            # build + IPA (~/Pobrane/tag-gallery.ipa) + docs/altstore-source.json
./scripts/build-ios.sh --publish  # dodatkowo: upload IPA do GitHub Release "ios-ipa"
```

Źródło AltStore/SideStore jest publiczne na GitHub Pages:
`https://cheezymouse1847.github.io/Tag-Gallery/altstore-source.json`.
Po dodaniu go w AltStore/SideStore telefon sam sprawdza nowe wersje
z release `ios-ipa` i instaluje je jednym tapnięciem — bez ręcznego
sideloadowania każdego `.ipa`. Darmowe (free provisioning) certyfikaty
wygasają po 7 dniach: AltStore odświeża je z komputera w LAN, SideStore
sam na telefonie. Po zbudowaniu i `--publish` wystarczy zacommitować
zaktualizowane `docs/altstore-source.json` (skrypt je nadpisuje
wersją `1.0.<liczba-commitów>`, rozmiarem i datą), żeby Pages
udostępniło nową wersję.

## Uwagi

- `xtool.yml` zawiera bundle ID `com.cheezymouse1847.taggallery`.
- Projekt celowo nie linkuje jeszcze rdzenia Rust przez FFI — klient używa
  istniejącego HTTP API serwera, więc jedna baza kodu serwera obsługuje
  desktop, web i iOS.
