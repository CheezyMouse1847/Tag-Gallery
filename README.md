<p align="center">
  <img src="web/icon-512.png" width="150" alt="Tag Gallery">
</p>

<h1 align="center">Tag Gallery</h1>

<p align="center"><b>Every source at once. All explicit at once. 🔥</b></p>

<p align="center">
  <a href="https://github.com/CheezyMouse1847/Tag-Gallery/releases/tag/v1.3.0"><img src="https://img.shields.io/badge/release-v1.3.0-ff375f?style=for-the-badge" alt="release v1.3.0"></a>
  <img src="https://img.shields.io/badge/platforms-Linux%20%C2%B7%20Android%20%C2%B7%20iOS%20%C2%B7%20Web-2ea44f?style=for-the-badge" alt="platforms">
  <img src="https://img.shields.io/badge/license-MIT-blue?style=for-the-badge" alt="MIT license">
  <img src="https://img.shields.io/badge/18%2B-only-important-red?style=for-the-badge" alt="adults only 18+">
</p>

<p align="center">
  <a href="https://cheezymouse1847.github.io/Tag-Gallery/app/"><b>🌐 Open the web app</b></a>
  ·
  <a href="https://github.com/CheezyMouse1847/Tag-Gallery/releases/tag/v1.3.0"><b>⬇ Download v1.3.0</b></a>
  ·
  <a href="https://cheezymouse1847.github.io/Tag-Gallery/altstore-source.json"><b>🍎 AltStore source (iOS)</b></a>
  ·
  <a href="https://github.com/CheezyMouse1847/Tag-Gallery/blob/master/ROADMAP.md"><b>🗺️ Roadmap</b></a>
</p>

> Local multi-source booru gallery in iPhone Photos style — Rust server + CLI + MCP with a fully embedded web UI (single binary, zero frontend dependencies). Type keywords in Polish or English and Tag Gallery translates them to booru tags and searches 8 sources in parallel.

## ⚡ Download in 10 seconds

| Platform | File | Install |
|---|---|---|
| 🌐 **Web / PWA** (any phone or computer) | [web app](https://cheezymouse1847.github.io/Tag-Gallery/app/) | open the link; on iPhone: Safari → Share → “Add to Home Screen” |
| 🐧 **Linux** | [`.tar.gz`](https://github.com/CheezyMouse1847/Tag-Gallery/releases/download/v1.3.0/tag-gallery-linux-x86_64.tar.gz) · [`.rpm`](https://github.com/CheezyMouse1847/Tag-Gallery/releases/download/v1.3.0/tag-gallery-1.3.0-1.x86_64.rpm) · [`.AppImage`](https://github.com/CheezyMouse1847/Tag-Gallery/releases/download/v1.3.0/tag-gallery-x86_64.AppImage) | tar: `./install.sh` from the archive · rpm: `sudo dnf install ./tag-gallery-1.3.0-1.x86_64.rpm` · AppImage: `chmod +x` and run |
| 🤖 **Android** | [`.apk`](https://github.com/CheezyMouse1847/Tag-Gallery/releases/download/v1.3.0/tag-gallery.apk) | install the APK; in the menu set your PC server address on LAN |
| 🍎 **iOS** | [`.ipa`](https://github.com/CheezyMouse1847/Tag-Gallery/releases/download/v1.3.0/tag-gallery.ipa) | iLoader / AltStore / SideStore; auto-discovers your PC server on LAN (Bonjour) |

## ✨ Highlights

| Feature | What it does |
|---|---|
| 🇵🇱➡️🔤 **~145k PL→EN tag dictionary** | type naturally in Polish, with Polish inflection (“zalana spermą”, “w kałuży spermy”); works in web, desktop and iOS |
| 💬 **AI chat with a customizable name** | runs locally in your browser (WebLLM/WebGPU), via your PC server (Ollama), or your own cloud API key; memory, scene journal, voice, director mode |
| 📏 **Measure** | phone-as-ruler (fullscreen, card calibration) + photo-based estimate, all locally in the browser |
| 🎲 **Scene creator + Story** | build queries from category blocks; play scenes card-by-card fullscreen |
| 🔥 **Heat level + fetish profile** | local gamification that weights random picks and tunes the AI chat |
| 🔒 **Privacy vault** | PIN (SHA-256), decoy PIN opening an innocent gallery, panic screen, auto-lock; Face ID on iOS |
| 🎮 **Haptics** | rich Taptic/CoreHaptics patterns on iPhone mirrored to DualSense, video-reactive haptics on desktop |
| 🧩 **8 sources at once** | Rule34, Gelbooru, e621, Danbooru, Safebooru, Konachan, Yandere, Pornhub (via PC server); iOS standalone searches them directly from the phone |

## 🚀 Quick start (Linux)

```bash
tar xzf tag-gallery-linux-x86_64.tar.gz && cd tag-gallery-linux-x86_64 && ./install.sh
tag-gallery app
```

Web version: <https://cheezymouse1847.github.io/Tag-Gallery/app/> — works fully in the browser, no install.

---

## 🇵🇱 Wersja polska

Poniżej znajduje się pełna dokumentacja po polsku.

---

<p align="center">
  <img src="web/icon-512.png" width="150" alt="Tag Gallery">
</p>

<h1 align="center">Tag Gallery</h1>

<p align="center"><b>Wszystkie źródła naraz. Cały explicit naraz. 🔥</b></p>

<p align="center">
  <a href="https://github.com/CheezyMouse1847/Tag-Gallery/releases/tag/v1.3.0"><img src="https://img.shields.io/badge/wydanie-v1.3.0-ff375f?style=for-the-badge" alt="wersja v1.3.0"></a>
  <img src="https://img.shields.io/badge/platformy-Linux%20%C2%B7%20Android%20%C2%B7%20iOS%20%C2%B7%20Web-2ea44f?style=for-the-badge" alt="platformy">
  <img src="https://img.shields.io/badge/licencja-MIT-blue?style=for-the-badge" alt="licencja MIT">
  <img src="https://img.shields.io/badge/tylko%2018%2B-important-red?style=for-the-badge" alt="tylko dla dorosłych 18+">
</p>

<p align="center">
  <a href="https://cheezymouse1847.github.io/Tag-Gallery/app/"><b>🌐 Otwórz wersję webową</b></a>
  ·
  <a href="https://github.com/CheezyMouse1847/Tag-Gallery/releases/tag/v1.3.0"><b>⬇ Pobierz v1.3.0</b></a>
  ·
  <a href="https://cheezymouse1847.github.io/Tag-Gallery/altstore-source.json"><b>🍎 Źródło AltStore (iOS)</b></a>
  ·
  <a href="https://github.com/CheezyMouse1847/Tag-Gallery/blob/master/ROADMAP.md"><b>🗺️ Roadmap</b></a>
</p>

**Lokalna, wieloźródłowa galeria boorów w stylu iPhone Photos** — napisana w Rust (serwer + CLI + MCP) z wbudowanym interfejsem WWW (zero zależności frontendowych, wszystko skompilowane w jeden plik binarny).

## ⚡ Pobierz w 10 sekund

| Platforma | Plik | Instalacja |
|---|---|---|
| 🌐 **Web / PWA** (dowolny telefon i komputer) | [wersja webowa](https://cheezymouse1847.github.io/Tag-Gallery/app/) | otwórz link; na iPhonie: Safari → Udostępnij → „Dodaj do ekranu głównego” |
| 🐧 **Linux** | [`.tar.gz`](https://github.com/CheezyMouse1847/Tag-Gallery/releases/download/v1.3.0/tag-gallery-linux-x86_64.tar.gz) · [`.rpm`](https://github.com/CheezyMouse1847/Tag-Gallery/releases/download/v1.3.0/tag-gallery-1.3.0-1.x86_64.rpm) · [`.AppImage`](https://github.com/CheezyMouse1847/Tag-Gallery/releases/download/v1.3.0/tag-gallery-x86_64.AppImage) | tar: `./install.sh` z paczki · rpm: `sudo dnf install ./tag-gallery-1.3.0-1.x86_64.rpm` · AppImage: `chmod +x` i uruchom |
| 🤖 **Android** | [`.apk`](https://github.com/CheezyMouse1847/Tag-Gallery/releases/download/v1.3.0/tag-gallery.apk) | zainstaluj APK; w menu ustaw adres serwera PC z LAN |
| 🍎 **iOS** | [`.ipa`](https://github.com/CheezyMouse1847/Tag-Gallery/releases/download/v1.3.0/tag-gallery.ipa) | iLoader / AltStore / SideStore; automatyczne wykrywanie serwera PC w LAN (Bonjour) |

## ✨ Highlighty

| Funkcja | Co robi |
|---|---|
| 🇵🇱➡️🔤 **Słownik ~145 tys. fraz PL→EN** | pisz po polsku z polską fleksją („zalana spermą”, „w kałuży spermy”); działa w webie, na desktopie i w iOS |
| 💬 **Czat AI (konfigurowalne imię)** | czat z modelem działającym lokalnie na urządzeniu (WebLLM/WebGPU) lub przez serwer PC (Ollama); pamięć, pamięć scen, segmenty haptyczne, głos TTS, tryby reżysera |
| 📏 **Miara** | telefon jako linijka (pełny ekran, kalibracja kartą) + szacunek ze zdjęcia lokalnie w przeglądarce |
| 🎲 **Kreator sceny + Story** | buduj zapytania z klocków kategorii, graj sekwencje scen Zuzy w trybie kart |
| 🔥 **Licznik napalenia + profil fetyszy** | lokalna gamifikacja sesji, która waży losowania i podkręca ton Zuzy |
| 🔒 **Sejf prywatności** | PIN (hash SHA-256), PIN-wabik otwierający niewinną galerię, ekran panic, autoblokada; na iOS Face ID + rozmycie w przełączniku aplikacji |
| 🎮 **Haptyka** | wzorce Taptic/CoreHaptics na iPhonie, lustrzana haptyka DualSense, haptyka wideo i DualSense na desktopie (WebHID) |
| 🧩 **8 źródeł naraz** | Rule34, Gelbooru, e621, Danbooru, Safebooru, Konachan, Yandere, Pornhub (przez serwer PC); iOS standalone przeszukuje je bezpośrednio z telefonu |

Wpisujesz słowa kluczowe po polsku lub angielsku (np. `czerwone włosy anime girl -3d`), a Tag Gallery:

1. **tłumaczy zapytanie na tagi booru** (słownik PL/EN + synonimy + aliasy + podpowiedzi z baz tagów źródeł),
2. **wyszukuje równolegle** w wielu źródłach: Rule34.xxx, Gelbooru, e621, Danbooru, Safebooru, Konachan, Yandere, Pornhub,
3. **scala i filtruje wyniki** (ocena, typ mediów, rozdzielczość, długość wideo, minimalny score, wykluczenia `-tag`),
4. **pokazuje je w galerii** z siatką zdjęć, lightboxem, ulubionymi, biblioteką pobranych plików i ustawieniami źródeł,
5. **pobiera zdjęcia i filmy** (z nazwami, progresem, anulowaniem, limitem rozmiaru i listą dozwolonych hostów),
6. **da się używać zdalnie**: z telefonu w sieci lokalnej (token), z terminala (CLI), z czatu/agenta przez **MCP** oraz przez HTTP API.

---

## Spis treści

- [Pobierz w 10 sekund](#-pobierz-w-10-sekund)
- [Highlighty](#-highlighty)
- [Wymagania](#wymagania)
- [Szybki start](#szybki-start)
- [Instalacja](#instalacja)
- [Klucze API źródeł](#klucze-api-źródeł)
- [Korzystanie z galerii (UI)](#korzystanie-z-galerii-ui)
- [Użycie zdalne / z telefonu](#użycie-zdalne--z-telefonu)
- [Korzystanie z tego czatu (MCP)](#korzystanie-z-tego-czatu-mcp)
- [CLI](#cli)
- [HTTP API](#http-api)
- [Konfiguracja](#konfiguracja)
- [Zmienne środowiskowe](#zmienne-środowiskowe)
- [Tłumaczenie zapytań na tagi](#tłumaczenie-zapytań-na-tagi)
- [Filtry](#filtry)
- [Pobieranie i biblioteka](#pobieranie-i-biblioteka)
- [Bezpieczeństwo i prywatność](#bezpieczeństwo-i-prywatność)
- [Rozwiązywanie problemów](#rozwiązywanie-problemów)
- [Rozwój i testy](#rozwój-i-testy)
- [Zastrzeżenia prawne](#zastrzeżenia-prawne)

---

## Wymagania

- **Linux** (x86_64/aarch64), zalecany nowoczesny kernel i przeglądarka (Chrome/Firefox/Safari na telefonie).
- Do zbudowania ze źródeł: **Rust ≥ 1.80** (`cargo`, `rustc`; testowane na 1.100) oraz `pkg-config`/`libssl` nie są potrzebne — TLS to `rustls`.
- Opcjonalnie: `xdg-open` (automatyczne otwieranie przeglądarki po `--open`), `curl` do testów API.

Gotowy plik binarny nie wymaga Pythona, Node ani bazy danych.

## Szybki start

```bash
# 1. Zbuduj wersję release
cargo build --release

# 2a. Aplikacja desktopowa (domyślnie): lokalny serwer + dedykowane okno
./target/release/tag-gallery
# lub jawnie:
./target/release/tag-gallery app

# 2b. Sam serwer galerii (nasłuch 127.0.0.1:3037), np. bez okna:
./target/release/tag-gallery serve
# lub z otwarciem przeglądarki:
./target/release/tag-gallery serve --open
```

> **Okno aplikacji:** domyślnie `app` otwiera dedykowane okno przeglądarki (Chromium/Chrome w trybie `--app` z osobnym profilem, Firefox z osobnym profilem, w ostateczności domyślna przeglądarka). Po zbudowaniu z `--features native-window` (wymaga `webkit2gtk4.1-devel` i `gtk3-devel`) `app` używa natywnego okna GTK/WebKit — zwykłej aplikacji desktopowej bez przeglądarki w tle, z ikoną z pliku `.desktop`. Skrypt `scripts/install.sh` wykrywa obecność tych bibliotek i buduje wariant natywny automatycznie, gdy są dostępne.

Otwórz **http://127.0.0.1:3037** w przeglądarce, zaakceptuj bramkę 18+, wpisz zapytanie (np. `czerwone włosy 1girl`) i szukaj.

Pierwsze uruchomienie utworzy katalogi:

| Co | Domyślna lokalizacja |
|---|---|
| Konfiguracja | `~/.config/tag-gallery/config.toml` (uprawnienia 0600) |
| Stan (ulubione + indeks biblioteki) | `~/.local/share/tag-gallery/state.json` |
| Pobrane pliki | `~/Pobrane/Tag-Gallery` (katalog XDG Pobrane + `Tag-Gallery`) |

## Instalacja

```bash
# Skrypt instalujący binarkę do ~/.local/bin, ikonę i wpis .desktop
./scripts/install.sh

# albo ręcznie
install -Dm755 target/release/tag-gallery ~/.local/bin/tag-gallery
install -Dm644 packaging/tag-gallery.desktop ~/.local/share/applications/tag-gallery.desktop
```

Po instalacji możesz uruchamiać `tag-gallery` z dowolnego miejsca, a aplikacja „Tag Gallery” pojawi się w menu aplikacji Twojego pulpitu.

Odinstalowanie: usuń `~/.local/bin/tag-gallery`, wpis `.desktop` oraz — jeśli chcesz skasować dane — `~/.config/tag-gallery`, `~/.local/share/tag-gallery` i katalog pobierania.

## Klucze API źródeł

| Źródło | ID | Klucz | Uwagi |
|---|---|---|---|
| Rule34.xxx | `rule34` | **wymagany**: `user_id` + `api_key` | Klucze wygenerujesz na `https://api.rule34.xxx/` (po zalogowaniu na rule34.xxx). |
| Gelbooru | `gelbooru` | **wymagany**: `user_id` + `api_key` | Konto → API Access: `https://gelbooru.com/index.php?page=account&s=options` |
| e621 | `e621` | opcjonalny: `login` + `api_key` | Bez klucza działa (limit 8 tagów i wolniejsze zapytania). |
| Danbooru | `danbooru` | opcjonalny: `login` + `api_key` | Anonimowo tylko **2 tagi** na zapytanie (automatyczny fallback zawęża zapytanie). |
| Safebooru | `safebooru` | brak | Tylko treści SFW (`safe`). |
| Konachan | `konachan` | brak | Anime wallpapers. |
| Yandere | `yandere` | brak | Anime images. |
| Pornhub | `pornhub` | brak | Nieoficjalne źródło wideo (scraping) — wolniejsze, czasem blokowane przez serwis. |

### Skąd wziąć klucze — krok po kroku

**Rule34.xxx (wymagany)**
1. Załóż darmowe konto na https://rule34.xxx (link *Sign Up*).
2. Zaloguj się i otwórz stronę konta/profile — tam wygeneruj **API Key** (sekcja/API na stronie profilu).
3. `user_id` to numeryczne ID Twojego konta (widoczne na stronie profilu).
4. Wpisz oba w *Ustawienia → Rule34* albo w `config.toml`:
   ```toml
   [sources.rule34]
   user_id = "123456"
   api_key = "twoj_klucz"
   ```

**Gelbooru (wymagany)**
1. Załóż darmowe konto na https://gelbooru.com.
2. Po zalogowaniu otwórz *My Account → Options* (API Access): znajdziesz tam **User ID** oraz **API Key**.
3. Wpisz je jak wyżej (`[sources.gelbooru]`).

**e621 (opcjonalny — większe limity)**
1. Konto na https://e621.net, potem *Settings → API Keys* — wygeneruj klucz dla swojego loginu.
2. W Tag Gallery podaj `login` (nazwę użytkownika) + `api_key`.

**Danbooru (opcjonalny — więcej niż 2 tagi w zapytaniu)**
1. Konto na https://danbooru.donmai.us, potem *Settings → API Keys* — wygeneruj klucz.
2. W Tag Gallery podaj `login` + `api_key`.

**Safebooru / Konachan / Yandere / Pornhub** — bez kluczy, działają od razu.

Klucze możesz podać na 3 sposoby (w kolejności pierwszeństwa: CLI/zmienne środowiskowe → plik):

1. **W UI**: *Ustawienia → Źródła* → wpisz dane i kliknij *Zapisz*. Zmiany działają od razu (bez restartu), są zapisywane w `config.toml` (0600).
2. **W `config.toml`** (sekcja `[sources.<id>]`, patrz [Konfiguracja](#konfiguracja)).
3. **Zmiennymi środowiskowymi**, np.
   ```bash
   export TAG_GALLERY_RULE34_USER_ID=123456
   export TAG_GALLERY_RULE34_API_KEY=twoj_klucz
   export TAG_GALLERY_GELBOORU_USER_ID=654321
   export TAG_GALLERY_GELBOORU_API_KEY=twoj_klucz
   export TAG_GALLERY_E621_LOGIN=nick TAG_GALLERY_E621_API_KEY=klucz   # opcjonalne
   export TAG_GALLERY_DANBOORU_LOGIN=nick TAG_GALLERY_DANBOORU_API_KEY=klucz  # opcjonalne
   ```

Sprawdź status źródeł: `tag-gallery sources` (lub endpoint `GET /api/sources`). Źródła bez kluczy są widoczne w UI jako *„wymaga klucza API”*. Źródło można też wyłączyć bez usuwania kluczy (`[sources.<id>] enabled = false`).

## Korzystanie z galerii (UI)

- **Bramka 18+** — przy pierwszym wejściu trzeba potwierdzić pełnoletność (zapamiętywane w pamięci przeglądarki).
- **Szukaj** — pasek wyszukiwania z podpowiedziami tagów (autouzupełnianie z baz źródeł), ostatnie wyszukiwania, chipy aktywnych filtrów.
- **Filtry** (przycisk *Filtry*):
  - źródła (które serwisy przeszukać),
  - ocena: `safe` / `questionable` / `explicit` (dowolny podzbiór),
  - typ mediów: wszystkie / zdjęcia / GIF / filmy / animowane,
  - rozdzielczość: min/max szerokość i wysokość (px),
  - długość wideo/GIF: min/max w sekundach,
  - minimalny score,
  - sortowanie: trafność (przeplot źródeł), najnowsze, najwyższy score, losowo,
  - limit na stronę i liczba wyników na źródło.
- **Siatka wyników** — minimalistyczna siatka w stylu iPhone Photos (ciemny/jasny motyw zgodny z systemem), leniwe ładowanie miniatur, znaczniki filmów/GIF-ów.
- **Lightbox** — pełnoekranowy podgląd (zdjęcia, wideo z odtwarzaczem, GIF), strzałki ←/→, `Esc`, informacje o poście (tagi, źródło, wymiary, czas, score, link do oryginału), serduszko (ulubione), *Pobierz*.
- **Biblioteka** — pobrane pliki z postępem pobierania, anulowaniem, usuwaniem i odtwarzaniem lokalnych plików (z obsługą Range dla wideo).
- **Ulubione** — zapisane posty z wszystkich źródeł (przetrwają restart).
- **Ustawienia** — status źródeł i klucze API, informacje o konfiguracji (katalog pobierania, wersja, limit rozmiaru pliku).
- **Token** — jeśli serwer wymaga tokenu, UI sama poprosi o jego wpisanie (token zostaje tylko w `localStorage` tej przeglądarki).

## Użycie zdalne / z telefonu

Domyślnie serwer słucha tylko na `127.0.0.1` (bez tokenu), więc nikt z sieci nie ma dostępu. Aby używać galerii z telefonu lub innego komputera w sieci LAN — **token jest obowiązkowy** (serwer odmówi startu na adresie innym niż loopback bez tokenu):

```bash
tag-gallery serve --host 0.0.0.0 --port 3037 --token "$(openssl rand -hex 24)"
# albo
TAG_GALLERY_TOKEN=twoj_dlugi_token tag-gallery serve --host 0.0.0.0
```

W konsoli pojawi się adres LAN, np. `http://192.168.1.50:3037`. Otwórz go na telefonie w tej samej sieci Wi-Fi, wpisz token w oknie, które się pojawi — i korzystaj z galerii (dodaj do ekranu głównego, żeby działała jak aplikacja: jest manifest PWA).

- **Nigdy nie wystawiaj serwera wprost do internetu** bez dodatkowej warstwy (reverse proxy z HTTPS, VPN np. WireGuard/Tailscale). Token jest przesyłany jawnie w nagłówku `Authorization: Bearer`, więc poza siecią lokalną używaj tylko HTTPS.
- `--host` z `--token` możesz na stałe zapisać w `config.toml` (`[server] host = "0.0.0.0"`, `token = "..."`). Uwaga: plik konfiguracyjny zawiera sekrety — ma uprawnienia `0600`.
- Token można też podać przez `--token`, `TAG_GALLERY_TOKEN` lub `[server] token`.

## Korzystanie z tego czatu (MCP)

Tag Gallery zawiera **serwer MCP (Model Context Protocol) po stdio** — czat/agent (Claude Desktop, Cursor, OpenCode itp.) może wyszukiwać, tłumaczyć tagi, pobierać pliki i zarządzać biblioteką bez otwierania przeglądarki.

Konfiguracja klienta MCP (przykład):

```json
{
  "mcpServers": {
    "tag-gallery": {
      "command": "/home/TWOJ_USER/.local/bin/tag-gallery",
      "args": ["mcp"]
    }
  }
}
```

> `tag-gallery mcp` nie wymaga uruchomionego serwera WWW (korzysta z tej samej konfiguracji, bazy stanu i katalogu pobierania). Logi idą na stderr, więc stdout zostaje czyste dla JSON-RPC.

Narzędzia MCP:

| Narzędzie | Opis |
|---|---|
| `search_gallery` | Wyszukiwanie w wielu źródłach. Argumenty: `q` (puste = najnowsze ze wszystkich źródeł), `sources`, `rating`, `media`, `min_width`, `min_height`, `max_width`, `max_height`, `min_duration` (s), `max_duration` (s), `min_score`, `sort`, `page`, `limit` (domyślnie 6), `smart`, `ai` (`all`/`noai`/`onlyai`), `full`. Domyślnie skraca listy tagów do 15 (gdy lista jest dłuższa, dodaje pole `tags_total`), żeby odpowiedź była zwięzła; `full: true` zwraca wszystkie. |
| `resolve_tags` | Tłumaczenie zapytania na tagi bez wyszukiwania (`query`, `smart`). |
| `suggest_tags` | Podpowiedzi tagów z baz źródeł (`query`, `limit`). |
| `download_post` | Pobiera plik posta (pełny obiekt `Post` z wyników). `wait: true` (domyślnie) czeka do 120 s i zwraca job; gdy pobranie się uda, także element biblioteki z `local_url`. |
| `list_jobs`, `cancel_job` | Kolejka pobierania. |
| `list_library`, `delete_library_item` | Biblioteka pobranych plików (z `local_url`). |
| `list_favorites`, `add_favorite`, `remove_favorite` | Ulubione. |
| `list_sources` | Status źródeł (skonfigurowane, wymagają klucza, SFW itd.). |

Przykładowa rozmowa w czacie:

> **Ty:** znajdź mi czerwone włosy anime girl, tylko zdjęcia, min. 2000 px szerokości, bez 3d
>
> **Agent:** *(wywołuje `search_gallery` z `q: "czerwone włosy anime girl -3d"`, `media: "image"`, `min_width: 2000`, `rating: ["safe"]`)*
> Znalazłem 24 wyniki z e621, Danbooru, Safebooru…

> **Ty:** pobierz trzy pierwsze
>
> **Agent:** *(wywołuje `download_post` dla pierwszych trzech elementów)* Gotowe — pliki są w bibliotece.

## CLI

```text
tag-gallery [--config <PATH>] [KOMENDA]
```

Bez komendy uruchamia aplikację desktopową (`app`). `tag-gallery --help` i `tag-gallery <komenda> --help` pokazują wszystkie opcje.

### `app` — aplikacja desktopowa

```bash
tag-gallery app [--port PORT]
```

Uruchamia wbudowany serwer wyłącznie na `127.0.0.1` (port z konfiguracji, domyślnie 3037) i otwiera dedykowane okno aplikacji. Zamknięcie okna kończy działanie programu. Wariant z `--features native-window` pokazuje natywne okno GTK/WebKit.

### `serve` — serwer galerii

```bash
tag-gallery serve [--host HOST] [--port PORT] [--token TOKEN] [--open] [--download-dir DIR]
```

| Opcja | Opis |
|---|---|
| `--host` | Adres nasłuchu (domyślnie `127.0.0.1`). Adres inny niż loopback wymaga tokenu. |
| `--port` | Port (domyślnie `3037`). |
| `--token` | Token Bearer dla `/api/*` (env `TAG_GALLERY_TOKEN`). |
| `--open` | Otwórz przeglądarkę po starcie (`xdg-open`). |
| `--download-dir` | Katalog pobierania (nadpisuje konfigurację). |

Zatrzymanie: `Ctrl+C` (lub `SIGTERM`) — serwer kończy grzecznie.

### `search` — wyszukiwanie w terminalu

```bash
tag-gallery search "czerwone włosy 1girl -3d" --sources e621,danbooru --rating safe \
  --media image --min-width 1000 --limit 10 --sort score
```

| Opcja | Opis |
|---|---|
| `--sources` | Lista ID po przecinku (domyślnie wszystkie aktywne). |
| `--rating` | `safe`, `questionable`, `explicit` po przecinku. |
| `--media` | `all`, `image`, `gif`, `video`, `animated`. |
| `--min-width/--max-width/--min-height/--max-height` | Rozdzielczość w px. |
| `--min-duration/--max-duration` | Długość wideo/GIF w sekundach (ułamki dozwolone). |
| `--min-score` | Minimalny score. |
| `--sort` | `relevance`, `newest`, `score`, `random`. |
| `--page`, `--limit` | Strona (od 1) i liczba wyników **na źródło** (1..=100, domyślnie 40). |
| `--no-smart` | Wyłącz tłumaczenie słów — traktuj zapytanie jako surowe tagi booru. |
| `--json` | Wypisz wynik jako JSON (pełny `SearchResponse`; z `--save` — obiekt `{search, downloads}`). |
| `--save N` | Pobierz automatycznie N pierwszych wyników (czeka na zakończenie pobierania, maks. 1800 s). |

Przykład: pobierz 5 najlepszych wyników od razu do biblioteki:

```bash
tag-gallery search "cyberpunk city" --rating safe --media image --sort score --save 5
```

### `resolve` — tłumaczenie zapytania

```bash
$ tag-gallery resolve "czerwone włosy 1girl -3d"
Zapytanie:   czerwone włosy 1girl -3d
Wynik:       red_hair 1girl -3d
...
  "czerwone włosy"  →  red_hair
```

Opcje: `--json`, `--no-smart`.

### `download` — pobieranie z JSON-a

```bash
tag-gallery search "kitten" --rating safe --limit 3 --json > wyniki.json
tag-gallery download wyniki.json --top 3
# albo prosto z potoku:
tag-gallery search "kitten" --rating safe --limit 3 --json | tag-gallery download - --json
```

Przyjmuje pojedynczy `Post`, tablicę `Post`-ów lub `SearchResponse` (pole `items`). Czeka na zakończenie pobierania; kończy się kodem ≠ 0, jeśli cokolwiek się nie powiodło.

### `sources` — status źródeł

```bash
tag-gallery sources
```

### `mcp` — serwer Model Context Protocol

```bash
tag-gallery mcp
```

## HTTP API

Pełny kontrakt (typy, kody błędów, przykłady) znajduje się w [`API.md`](API.md). Skrót:

| Metoda i ścieżka | Opis |
|---|---|
| `GET /api/health` | Publiczne. Status, wersja, `auth_required`, `age_gate`, skonfigurowane źródła. |
| `GET /api/sources` | Lista źródeł (`SourceInfo`, bez sekretów). |
| `GET /api/search?...` / `POST /api/search` | Wyszukiwanie (parametry jak w CLI / `SearchRequest`). |
| `GET /api/tags/suggest?q=...&limit=` | Podpowiedzi tagów. |
| `POST /api/tags/resolve` | `{"q":"...","smart":true}` → tłumaczenie zapytania. |
| `POST /api/download` | Kolejkuje pobieranie `Post` (202 lub 200, jeśli od razu gotowe). |
| `POST /api/download/batch` | `{"items":[Post,...]}` (1..=100) → 202. |
| `GET /api/jobs` | Lista zadań pobierania. |
| `POST /api/jobs/:id/cancel` | Anulowanie zadania. |
| `GET /api/library` | Pobrane elementy + `total_bytes`. |
| `DELETE /api/library/:uid` | Usuwa wpis i plik z dysku. |
| `GET /api/files/:filename` | Lokalny plik (obsługa `Range` → 206/416, tylko zwykłe nazwy plików). |
| `GET /api/favorites` | Ulubione (najnowsze pierwsze). |
| `PUT /api/favorites/:uid` | Dodaje/aktualizuje ulubiony `Post` (uid w ścieżce musi zgadzać się z ciałem). |
| `DELETE /api/favorites/:uid` | Usuwa z ulubionych (idempotentne). |
| `GET /api/settings` | Wersja, limity, katalog pobierania, źródła. |
| `GET /api/stats` | Liczniki lokalne (ulubione, biblioteka, joby, bloker). |
| `GET /api/proxy/media?url=` | Proxy mediów z wbudowanym blokerem trackerów (tylko dozwolone CDN-y booru). |
| `PUT /api/sources/:id/credentials` | `{"user_id":"...","api_key":"...","enabled":true}` — zapis, hot-reload, bez zwracania sekretów. |

Przykłady:

```bash
# wyszukiwanie
curl -s 'http://127.0.0.1:3037/api/search?q=czerwone+wlosy+1girl&rating=safe&limit=5' | jq '.items[].file_url'

# z tokenem
curl -s -H 'Authorization: Bearer TWOJ_TOKEN' 'http://127.0.0.1:3037/api/library'

# ustawienie kluczy Rule34
curl -s -X PUT -H 'Content-Type: application/json' \
  -d '{"user_id":"123456","api_key":"twoj_klucz"}' \
  http://127.0.0.1:3037/api/sources/rule34/credentials
```

Gdy token jest ustawiony, wszystkie endpointy `/api/*` poza `GET /api/health` wymagają nagłówka `Authorization: Bearer <token>` (serwer akceptuje też sam token jako wartość nagłówka; 401 + `WWW-Authenticate: Bearer`). Pliki statyczne UI są publiczne, ale nie zawierają danych. Odpowiedzi `/api/*` (z wyjątkiem `/api/files/`, który ma `Cache-Control: private, max-age=3600`) mają `Cache-Control: no-store` i nagłówki bezpieczeństwa (CSP, `X-Content-Type-Options`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`).

## Konfiguracja

Plik `~/.config/tag-gallery/config.toml` (lub `--config <PATH>` / `TAG_GALLERY_CONFIG`). Wszystkie pola są opcjonalne — brakujące przyjmują wartości domyślne. Przykład z opisami:

```toml
[server]
host = "127.0.0.1"        # "0.0.0.0" = dostęp z sieci LAN (wymaga tokenu)
port = 3037
# token = "długi-losowy-token"   # wymagany przy nasłuchu poza 127.0.0.1
open_browser = false      # odpowiednik --open

[search]
default_limit = 40        # wyników na źródło
max_limit = 100
timeout_ms = 15000        # timeout HTTP źródła
cache_ttl_secs = 30       # cache wyników i tagów (0 = wyłączony)
sources = []              # domyślne źródła (puste = wszystkie aktywne)

[downloads]
# dir = "~/Pobrane/Tag-Gallery"
max_concurrent = 3
max_file_mb = 500
extra_allowed_hosts = []  # dodatkowe dozwolone domeny pobierania

[safety]
age_gate = true           # bramka 18+ w UI
extra_blocked_tags = []   # dodatkowo zawsze blokowane tagi

[sources.rule34]
user_id = "123456"
api_key = "..."
# enabled = false

[sources.gelbooru]
user_id = "654321"
api_key = "..."

[sources.e621]
# login = "nick"; api_key = "..."    # opcjonalne
[sources.danbooru]
# login = "nick"; api_key = "..."    # opcjonalne
[sources.safebooru]
[sources.konachan]
[sources.yandere]
```

Kolejność pierwszeństwa: **flagi CLI → zmienne środowiskowe → plik `config.toml` → wartości domyślne**. Zmiany zapisane z UI (klucze, włączanie źródeł) trafiają do pliku i działają natychmiast.

## Zmienne środowiskowe

| Zmienna | Znaczenie |
|---|---|
| `TAG_GALLERY_HOST`, `TAG_GALLERY_PORT` | Adres i port serwera. |
| `TAG_GALLERY_TOKEN` | Token dostępu (Bearer). |
| `TAG_GALLERY_CONFIG` | Ścieżka pliku konfiguracji. |
| `TAG_GALLERY_DATA_DIR` | Katalog danych (`state.json`). |
| `TAG_GALLERY_DOWNLOAD_DIR` | Katalog pobierania. |
| `TAG_GALLERY_RULE34_USER_ID`, `TAG_GALLERY_RULE34_API_KEY` | Klucze Rule34. |
| `TAG_GALLERY_GELBOORU_USER_ID`, `TAG_GALLERY_GELBOORU_API_KEY` | Klucze Gelbooru. |
| `TAG_GALLERY_E621_LOGIN`, `TAG_GALLERY_E621_API_KEY` | Opcjonalne dane e621. |
| `TAG_GALLERY_DANBOORU_LOGIN`, `TAG_GALLERY_DANBOORU_API_KEY` | Opcjonalne dane Danbooru. |
| `RUST_LOG` | Poziom logów (np. `debug`, domyślnie `warn,tag_gallery=info`). Logi idą na stderr. |

## Tłumaczenie zapytań na tagi

Tag Gallery rozumie naturalne zapytania po polsku i angielsku oraz surową składnię booru. Domyślnie włączony jest tryb „smart” (`smart: true`, wyłączany `--no-smart` / `smart: false`):

1. **Leksyka** — zapytanie dzielone jest na słowa i frazy (cudzysłowy zachowują frazy, `-tag` wyklucza, `~tag`/`(a|b)`/`*` są przekazywane w surowej składni).
2. **Słownik** — wbudowane słowniki polskich i angielskich określeń (np. `czerwone włosy` → `red_hair`, `kot` → `cat`, `dziewczyna` → `1girl`, `zachód słońca` → `sunset` (kandydaci: `sunset`, `dusk`), `wysoka rozdzielczość` → `absurdres`/`highres`) z dopasowaniem najdłuższych fraz, odpornym na polskie znaki diakrytyczne i wielkość liter. Gdy słownik podaje kilku kandydatów, resolver wybiera jeden (zwykle pierwszy istniejący w bazach źródeł), a nie emituje wszystkich naraz.
3. **Aliasy i bazy tagów źródeł** — jeśli słowo nie jest w słowniku, równolegle pytane są bazy tagów (sugestie + aliasy: np. `red_hair` ↔ `red_hair`), a wybierany jest tag o największej liczbie postów.
4. **Dopasowanie do istniejących tagów** — kandydaci weryfikowani są względem tagów źródła; jeśli tag nie istnieje, wybierana jest najlepsza alternatywa lub (dla słów nieznanych) oryginalne słowo w formacie tagu (`some_song`).
5. **Zapytanie na źródło** — każde źródło dostaje dopasowaną listę tagów (z uwzględnieniem limitów, np. 2 tagi dla anonimowego Danbooru — nadmiarowe tagi trafiają do filtrów lokalnych).

W UI tłumaczenie widać pod paskiem wyszukiwania („Zapytanie → tagi”), a w CLI/MCP służy do tego `resolve` / `resolve_tags`.

**Filtr bezpieczeństwa** działa zawsze: tagi związane z osobami nieletnimi oraz treścią bez zgody/nielegalną (m.in. `guro`, `bestiality`, `zoophilia`, `snuff`, `rape`) są usuwane z zapytań (gdy limit tagów na to pozwala, a zawsze z wyników — posty z takimi tagami są odrzucane po pobraniu). Listę można rozszerzyć przez `[safety] extra_blocked_tags`.

## Filtry

Filtry działają lokalnie na wynikach ze wszystkich źródeł (po pobraniu strony wyników), dzięki czemu działają jednolicie niezależnie od możliwości źródła:

- **Ocena** (`rating`): `safe`, `questionable`, `explicit` — źródła tłumaczą to na swoje oznaczenia (`s`/`q`/`e`, `general`/`sensitive`/…); Safebooru zawsze zwraca tylko `safe`.
- **Typ mediów** (`media`): `image`, `gif`, `video`, `animated` (GIF + wideo).
- **Rozdzielczość**: `min_width`, `min_height`, `max_width`, `max_height`.
- **Długość** (`min_duration`, `max_duration`, w sekundach): dotyczy tylko plików, dla których źródło podało długość (wideo/GIF).
- **Score**: `min_score`.
- **Treści AI** (`ai`): `all`, `noai` (ukrywa posty otagowane jako AI), `onlyai` (tylko AI). Rozpoznawanie po tagach źródeł (`ai_generated`, `ai_generated_artwork`, `midjourney`, `stable_diffusion`, `novelai`, `dalle` itd.) — to filtr tagowy, nie analiza obrazu; nietagowane treści AI mogą przejść.
- **Puste zapytanie**: kliknięcie *Szukaj* przy pustym polu pokazuje najnowsze posty ze wszystkich źródeł (bez tagów; filtry nadal działają).
- **Wykluczenia**: `-tag` w zapytaniu (np. `1girl -3d`).

Sortowanie: `relevance` (przeplot wyników ze źródeł — sprawiedliwie), `newest` (po dacie utworzenia), `score` (malejąco), `random`.

## Pobieranie i biblioteka

- Pobieranie działa w tle z kolejką (domyślnie 3 równoległe), pokazuje postęp w UI (zakładka *Biblioteka*) i w `GET /api/jobs`.
- **Bezpieczeństwo pobierania**: tylko `https://`, tylko hosty z listy dozwolonych (domeny źródła i ich CDN-y + `extra_allowed_hosts`), walidacja każdego przekierowania, limit rozmiaru (`max_file_mb`, domyślnie 500 MB), odrzucanie odpowiedzi HTML (strony błędów zamiast plików), zapis do pliku `.part` i atomowa zmiana nazwy po zakończeniu.
- Nazwy plików: `<źródło>_<id>.<rozszerzenie>` (np. `e621_123456.jpg`) w katalogu pobierania.
- Pliki lokalne są serwowane przez `GET /api/files/:filename` z obsługą `Range` (przewijanie wideo, iOS Safari) — z tokenem, jeśli token jest włączony.
- Usunięcie elementu z biblioteki usuwa wpis i plik z dysku. Ponowne pobranie tego samego posta nadpisuje plik.
- Maksymalnie 100 ostatnio zakończonych zadań jest trzymanych w historii (aktywne nie są usuwane).

## Bezpieczeństwo i prywatność

- **Domyślnie tylko lokalnie**: nasłuch na `127.0.0.1`, brak tokenu, brak CORS. Serwer **odmówi startu** na adresie nielokalnym bez tokenu.
- **Token Bearer** porównywany w stałym czasie; wymagany na wszystkich `/api/*` poza `/api/health`. UI przechowuje token tylko w `localStorage`.
- **Sekrety** (klucze API, token) nigdy nie są zwracane przez API ani logowane; `config.toml` i `state.json` mają uprawnienia `0600`.
- **Nagłówki bezpieczeństwa** na każdej odpowiedzi: CSP bez inline scriptów, `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, `Cache-Control: no-store` dla API (z wyjątkiem `/api/files/`).
- **Ścieżki plików** walidowane (tylko zwykłe nazwy plików, bez `..`, ukrytych plików i separatorów) — brak path traversal.
- **Ochrona SSRF w pobieraniu**: schemat `https`, lista dozwolonych hostów, walidacja przekierowań.
- **Filtr bezpieczeństwa** (blokada treści z udziałem osób nieletnich oraz treści bez zgody/nielegalnych) jest wbudowany, działa na zapytania i wyniki, nie da się go wyłączyć z UI.
- **Bramka 18+** w UI (można wyłączyć w `config.toml` tylko świadomie: `[safety] age_gate = false`).
- Aplikacja nie zawiera analityki, telemetrii ani zdalnych skryptów; ładuje wyłącznie własne zasoby i media z zewnętrznych serwerów.

## Rozwiązywanie problemów

| Problem | Rozwiązanie |
|---|---|
| „Wymaga klucza API” przy Rule34/Gelbooru | Dodaj `user_id` + `api_key` w *Ustawieniach* (lub zmiennymi środowiskowymi). |
| Danbooru zwraca mało wyników / błąd limitu tagów | Anonimowo Danbooru pozwala na 2 tagi; Tag Gallery automatycznie zawęża zapytanie, ale więcej zyskasz z darmowym kontem i kluczem API. |
| Port 3037 zajęty | `tag-gallery serve --port 3038` lub `TAG_GALLERY_PORT=3038`. |
| Serwer nie startuje na `0.0.0.0` | Podaj token: `--token`, `TAG_GALLERY_TOKEN` lub `[server] token`. |
| Telefon nie łączy się z serwerem | Sprawdź, czy serwer nasłuchuje na `0.0.0.0`, czy firewall (ufw/firewalld) przepuszcza port, i czy telefon jest w tej samej sieci. |
| Brak `xdg-open` / przeglądarka się nie otwiera | Otwórz adres z konsoli ręcznie. |
| Wideo się nie odtwarza | Pobierz plik lokalnie (biblioteka) albo otwórz oryginał w źródle — część CDN-ów blokuje hotlinkowanie. |
| Chcę wyczyścić dane | Usuń `~/.local/share/tag-gallery/state.json` (ulubione/biblioteka) i/lub katalog pobierania. |

Diagnostyka: `RUST_LOG=debug tag-gallery serve` (logi na stderr), `tag-gallery sources`, `curl http://127.0.0.1:3037/api/health`.

## Rozwój i testy

```bash
cargo check
cargo test                # testy jednostkowe + integracyjne (offline, bez sieci)
cargo clippy --all-targets -- -D warnings
cargo build --release     # ~1 plik binarny: target/release/tag-gallery
```

Struktura projektu:

```text
src/
  main.rs          CLI (clap): serve / search / resolve / download / sources / mcp
  lib.rs           eksport modułów (biblioteka + binarka)
  config.rs        config.toml, ścieżki XDG, zmienne środowiskowe, sekrety
  model.rs         wspólny model danych (Post, SearchRequest/Response, Job, ...)
  tags.rs          tłumacz zapytań, cache tagów, filtr bezpieczeństwa
  tag_data.rs      słowniki PL/EN i lista blokad
  search.rs        równoległe wyszukiwanie, filtry, sortowanie
  server.rs        axum: API, statyki (include_str!), auth, Range, nagłówki
  mcp.rs           serwer MCP po stdio
  store.rs         trwały stan: ulubione + biblioteka (state.json, zapis atomowy)
  downloads.rs     kolejka pobierania, allow-lista hostów, progres, anulowanie
  providers/       adaptery źródeł (rule34, gelbooru, dapi, e621, danbooru, safebooru, konachan, yandere, moebooru)
web/               UI: index.html, app.js, styles.css, manifest, ikona (wbudowane w binarkę)
tests/             testy integracyjne (api.rs, providers.rs, store_downloads.rs + fixtures)
scripts/           install.sh, mock-api.mjs (mock serwera do testów UI)
packaging/         tag-gallery.desktop
API.md             kontrakt HTTP API
```

Testy integracyjne nie wymagają internetu (używają lokalnych fixture'ów i serwera HTTP na loopbacku). Testy „live” przeciw prawdziwym źródłom są oznaczone `#[ignore]` — uruchamiane świadomie (`cargo test -- --ignored`) i używają wyłącznie zapytań `safe`.

## Zastrzeżenia prawne

- Tag Gallery to **lokalny klient** do publicznych interfejsów API serwisów trzecich (Rule34.xxx, Gelbooru, e621, Danbooru, Safebooru, Konachan, Yandere, Pornhub). Nie hostuje, nie tworzy i nie rozpowszechnia żadnych treści — jedynie wyświetla i pobiera to, co udostępniają te serwisy.
- Korzystając z aplikacji, akceptujesz regulaminy tych serwisów oraz zobowiązujesz się przestrzegać prawa swojej jurysdykcji. Treści mogą być przeznaczone tylko dla osób dorosłych (18+).
- Twórcy aplikacji nie ponoszą odpowiedzialności za treści dostępne w zewnętrznych serwisach ani za sposób ich wykorzystania.
- Aplikacja zawiera wbudowany filtr blokujący tagi związane z wykorzystywaniem osób nieletnich, ale **nie gwarantuje** kompletności klasyfikacji — w razie wątpliwości zgłoś treść do źródła.
- Klucze API i token dostępu przechowuj w tajemnicy; nie udostępniaj publicznie skonfigurowanego serwera bez HTTPS i silnego tokenu.
