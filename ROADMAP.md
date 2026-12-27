# 🗺️ Tag Gallery Roadmap

From a single-binary Rust booru gallery to a multi-platform local playground (Linux desktop · web/PWA · Android · iOS) in 78 commits and counting. Milestones below are **shipped and verified in releases** unless marked otherwise. No dates are promised — this is direction, not a schedule.

## ✅ Shipped

### Core (v1.0.0 → v1.2.0)
- [x] Rust server + CLI + MCP server, single binary with fully embedded web UI
- [x] **~145k-phrase PL→EN tag dictionary** (compositional: lemmas × inflection × templates) — natural Polish queries resolve in web, desktop and iOS
- [x] Safety filter blocking minors-related and non-consensual/illegal tags
- [x] GitHub Pages landing + standalone web/PWA app (works with **no server at all**, built-in local dictionary)

### Multi-platform distribution (v1.2.0)
- [x] Linux packages: `.tar.gz`, `.rpm`, `.AppImage` + CI builds on tags
- [x] Android APK (WebView shell on the web app)
- [x] Native **iOS app** (standalone, direct source search from the phone, sideloaded via iLoader/AltStore with an auto-updating AltStore source JSON)
- [x] PC server auto-discovery on LAN: mDNS `_taggallery._tcp` + `/api/health` probe (iOS Bonjour)
- [x] 8 sources in parallel: Rule34, Gelbooru, e621, Danbooru, Safebooru, Konachan, Yandere, Pornhub (PC server)
- [x] Library/Downloads with **real video poster thumbnails** (ffmpeg, cached server-side)

### AI chat, gamification & privacy (v1.3.0)
- [x] AI chat with customizable name (generic default), persona + heat level + memory context
- [x] Four ways to run it: in-browser WebLLM · PC server → Ollama · direct Ollama · any OpenAI-compatible cloud API (OpenAI / OpenRouter / Groq / xAI Grok)
- [x] Local LLM stack tuned for real hardware: unrestricted HuggingFace models via Ollama, Vulkan iGPU offload, `think:false` + token caps so CPU-only laptops stay responsive
- [x] Gamification layer: heat level 🔥, fetish profile, scene creator, Story mode with director comments, scene journal, scene sequences
- [x] Privacy vault: PIN + decoy PIN, panic screen, auto-lock; Face ID lock on iOS
- [x] Full haptics: Taptic/CoreHaptics patterns on iPhone mirrored to DualSense, web vibration, video-reactive haptics
- [x] Bilingual releases (EN first, PL below) with SHA256 checksums

## 🚧 In progress (next minor releases)

- [ ] **Streaming AI replies** — token-by-token (SSE from the PC server; web + iOS render progressively) so long answers *feel* instant
- [ ] **Model manager in the UI** — pull / switch / quick-benchmark Ollama models from app settings instead of editing env vars; finish evaluating the Q3 quant vs 4B/9B defaults
- [ ] **Ship pending iOS changes in a new IPA** — 4B direct-Ollama fallback, refreshed persona, CPU caps (code done, build pending)
- [ ] **Source health & keys UX** — in-app status for every booru source (incl. Gelbooru/Yandere) and guided API-key setup
- [ ] **Shareable scene codes** — export/import a scene + sequence as a short code/link
- [ ] **Chat speed meter** — live tok/s + first-token time per model in chat settings (always see what the last reply cost)
- [ ] **Library auto-tagging** — a local vision model suggests tags for your own files; one tap applies them (nothing leaves the machine)
- [ ] **Download manager 2.0** — visible queue, speed limits, automatic retries, “night-only” downloads
- [ ] **Chat export** — conversations out to Markdown/JSON and back in on any device
- [ ] **Persona studio** — avatar + trait presets (flirt level, humor, voice) saved as switchable characters
- [ ] **PWA storage manager** — see cache/download sizes, prune on demand, clear offline indicator
- [ ] **Batch library editor** — bulk rename/retag your own files with a change preview

## 🔭 Mid-term (1.5 → 2.0)

- [ ] iOS Measure photo auto-analyze on-device (Vision framework; today: ruler + manual lines)
- [ ] Apple Watch companion (blocked on tooling: xtool on Linux cannot embed watch apps — needs an Xcode/macOS project)
- [ ] **Semantic search** over the local library (offline embeddings index, opt-in)
- [ ] **Offline-first sync** — favorites/history/journal sync between web, phone and PC server when back online
- [ ] **EN UI localization toggle** (PL/EN) across web and iOS strings
- [ ] **Plugin sources** — user-added booru-compatible endpoints via config
- [ ] **Hardware profiles** — one-click Ollama tuning profiles (CPU-only / iGPU Vulkan / discrete GPU) from the app
- [ ] **Duplicate finder** — perceptual-hash scan of the library with a review-and-merge screen
- [ ] **Tag watch alerts** — local notifications when tracked tags/sources get fresh posts
- [ ] **Keyboard-first gallery** — vim-style navigation and quick actions for power users
- [ ] **Watch-later queue** — a playlist across sources, synced phone ↔ PC
- [ ] **Smart collections** — saved searches that stay alive with a “new results” counter
- [ ] **QR pairing** — pair the phone to the PC by scanning a code (no IP/token typing)
- [ ] **Private notes per post** — local annotations stored with the file, included in backups
- [ ] **Folder/Hydrus import** — watch a folder and auto-ingest new files into the library
- [ ] **TV mode** — lean-back fullscreen browsing tuned for big screens and remotes

## 🌙 Moonshots

- [ ] Prompt → scene: describe a scene in words, get a tag query + a narrated Story sequence back
- [ ] Multi-device haptics choreography (phone + DualSense patterns driven by the same timeline)
- [ ] Curated public demo dataset (works with zero external sources)
- [ ] **Ambient mode** — the library as a living TV wall/screensaver with slow drift and scene-of-the-hour picks
- [ ] **Voice browsing** — local, offline speech-to-query (“show me forest scenes”)
- [ ] **Haptic timelines** — choreographed vibration tracks saved and exported together with scenes
- [ ] **Year wrapped** — your local stats recap card (top tags, heat curve, scenes) as a shareable image
- [ ] **Poster maker** — printable collages/posters generated locally from your library (PDF)

---

## 🇵🇱 Wersja polska

Od jednobinarnej galerii booru w Rust do lokalnego placu zabaw multi-platform (desktop Linux · web/PWA · Android · iOS) — w 78 commitach i rośnie. Pozycje poniżej są **dowiezione i zweryfikowane w wydaniach**, chyba że zaznaczono inaczej. Bez dat — to kierunek, nie harmonogram.

### ✅ Dowiezione

- Serwer Rust + CLI + MCP, jeden plik binarny z wbudowanym UI WWW
- **Słownik PL→EN ~145 tys. fraz** (kompozycyjny: lematy × odmiana × szablony) — naturalne polskie zapytania działają w webie, na desktopie i iOS
- Filtr bezpieczeństwa (blokada tagów o treści nieletniej/bez zgody)
- Landing + samodzielna aplikacja webowa/PWA na GitHub Pages (działa **bez serwera**)
- Paczki Linux: `.tar.gz`, `.rpm`, `.AppImage` + CI; APK na Androida; natywna aplikacja **iOS** (standalone, instalacja przez iLoader/AltStore)
- Auto-wykrywanie serwera PC w LAN (mDNS + probe `/api/health`, Bonjour na iOS)
- 8 źródeł równolegle: Rule34, Gelbooru, e621, Danbooru, Safebooru, Konachan, Yandere, Pornhub (przez serwer PC)
- Biblioteka/Pobierania z prawdziwymi miniaturkami wideo (ffmpeg, cache serwera)
- Czat AI z konfigurowalnym imieniem (domyślnie generyczne), persona + heat + pamięć; cztery drogi: WebLLM w przeglądarce · serwer PC→Ollama · bezpośrednia Ollama · dowolne API zgodne z OpenAI (OpenAI/OpenRouter/Groq/xAI Grok)
- Lokalny stos LLM dostrojony do sprzętu: modele unrestricted z HuggingFace przez Ollamę, offload Vulkan na iGPU, `think:false` i limity tokenów dla laptopów CPU-only
- Warstwa gamifikacji: heat 🔥, profil fetyszy, kreator sceny, Story z reżyserem, dziennik scen, sekwencje + sejf PIN (wabik, panic, autoblokada; Face ID na iOS)
- Haptyka: wzorce Taptic/CoreHaptics lustrzane na DualSense, wibracje web, haptyka reaktywna na wideo
- Wydania dwujęzyczne (EN na górze, PL niżej) z sumami SHA256

### 🚧 W trakcie (najbliższe wydania)

- [ ] **Streaming odpowiedzi AI** — token po tokenie (SSE z serwera; web + iOS renderują na bieżąco)
- [ ] **Menedżer modeli w UI** — pobieranie/przełączanie/benchmark modeli Ollamy w ustawieniach; domknięcie wyboru kwantyzacji Q3 vs 4B/9B
- [ ] **Nowe IPA z zaległymi zmianami iOS** — fallback 4B direct, odświeżona persona, limity CPU (kod gotowy, build czeka)
- [ ] **UX zdrowia źródeł i kluczy** — status każdego źródła (w tym Gelbooru/Yandere) i prowadzony setup kluczy API w aplikacji
- [ ] **Kody scen do udostępniania** — eksport/import sceny i sekwencji jako krótki kod/link
- [ ] **Licznik prędkości czatu** — tok/s i czas pierwszej odpowiedzi per model w ustawieniach czatu (zawsze widać koszt ostatniej odpowiedzi)
- [ ] **Auto-tagowanie biblioteki** — lokalny model wizyjny proponuje tagi do własnych plików; jedno kliknięcie aplikuje (nic nie wychodzi z maszyny)
- [ ] **Menedżer pobierania 2.0** — widoczna kolejka, limity prędkości, automatyczne ponawianie, tryb „tylko nocą”
- [ ] **Eksport czatu** — rozmowy do Markdown/JSON i import z powrotem na dowolnym urządzeniu
- [ ] **Studio persony** — avatar + presety cech (poziom flirtu, humor, głos) jako przełączalne postacie
- [ ] **Menedżer pamięci PWA** — rozmiary cache/pobrań, czyszczenie na żądanie, czytelny wskaźnik offline
- [ ] **Edytor wsadowy biblioteki** — masowa zmiana nazw/tagów własnych plików z podglądem zmian

### 🔭 Średni termin (1.5 → 2.0)

- [ ] Auto-analiza zdjęcia w Miarze na iOS (VisionKit na urządzeniu; dziś: miarka + linie ręczne)
- [ ] Aplikacja Apple Watch (blokada narzędziowa: xtool na Linuksie nie osadza watch apps — potrzeba projektu Xcode/macOS)
- [ ] **Wyszukiwanie semantyczne** po lokalnej bibliotece (indeks embeddingów offline, opcjonalny)
- [ ] **Sync offline-first** — ulubione/historia/dziennik między webem, telefonem i serwerem PC
- [ ] **Przełącznik języka UI PL/EN** (web + iOS)
- [ ] **Źródła-wtyczki** — własne endpointy zgodne z booru przez konfigurację
- [ ] **Profile sprzętowe** — jedno kliknięcie stroi Ollamę (CPU-only / iGPU Vulkan / karta dedykowana)
- [ ] **Wykrywacz duplikatów** — skan biblioteki hashem percepcyjnym z ekranem przeglądu i łączenia
- [ ] **Alerty nowych postów** — lokalne powiadomienia, gdy śledzone tagi/źródła mają świeże posty
- [ ] **Galeria klawiaturowa** — nawigacja w stylu vim i szybkie akcje dla zaawansowanych
- [ ] **Kolejka „obejrzę później”** — playlista między źródłami, synchronizowana telefon ↔ PC
- [ ] **Inteligentne kolekcje** — żywe zapisane wyszukiwania z licznikiem nowych wyników
- [ ] **Parowanie QR** — parowanie telefonu z PC skanowaniem kodu (bez wpisywania IP/tokena)
- [ ] **Prywatne notatki per post** — lokalne adnotacje przy pliku, w backupach
- [ ] **Import folderu/Hydrus** — obserwowanie folderu i auto-import nowych plików do biblioteki
- [ ] **Tryb TV** — wygodne przeglądanie pełnoekranowe pod duże ekrany i piloty

### 🌙 Pomysły duże

- [ ] Prompt → scena: opisujesz scenę słowami, dostajesz zapytanie tagów + narraną sekwencję Story
- [ ] Choreografia haptyki multi-device (telefon + DualSense z jednej osi czasu)
- [ ] Publiczne demo z kuratorowaną paczką danych (zero zewnętrznych źródeł)
- [ ] **Tryb ambient** — biblioteka jako żywa ściana TV/wygaszacz z wolnym dryfem i „sceną godziny”
- [ ] **Przeglądanie głosem** — lokalne, offline zapytania mową („pokaż sceny w lesie”)
- [ ] **Osie haptyki** — choreograficzne ścieżki wibracji zapisywane i eksportowane razem ze scenami
- [ ] **Roczne podsumowanie** — lokalna karta statystyk (top tagi, krzywa heat, sceny) jako obraz do udostępnienia
- [ ] **Kreator plakatów** — drukowalne kolaże/plakaty z biblioteki generowane lokalnie (PDF)
