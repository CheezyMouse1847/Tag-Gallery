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

## 🔭 Mid-term (1.5 → 2.0)

- [ ] iOS Measure photo auto-analyze on-device (Vision framework; today: ruler + manual lines)
- [ ] Apple Watch companion (blocked on tooling: xtool on Linux cannot embed watch apps — needs an Xcode/macOS project)
- [ ] **Semantic search** over the local library (offline embeddings index, opt-in)
- [ ] **Offline-first sync** — favorites/history/journal sync between web, phone and PC server when back online
- [ ] **EN UI localization toggle** (PL/EN) across web and iOS strings
- [ ] **Plugin sources** — user-added booru-compatible endpoints via config
- [ ] **Hardware profiles** — one-click Ollama tuning profiles (CPU-only / iGPU Vulkan / discrete GPU) from the app

## 👥 With 1,000 users: community & scale

1,000 users don't need a central cloud — they need frictionless self-hosting, effortless sharing and a community that makes the project bigger than one maintainer. Local-first stays the architecture; scale comes from everything around it:

- **5-minute onboarding** — first-run wizard (source keys, model pull, LAN pairing) with per-hardware presets; one-command **Docker Compose** and **NAS images**; community Windows/macOS builds welcome
- **Sharing without accounts** — signed **scene codes v2** (scene + sequence + haptics timeline) and an opt-in, **federated scene feed** hosted on plain GitHub repos/static pages: no central server, no tracking, moderation by repo maintainers
- **Dictionary as a commons** — crowd-sourced PL→EN alias submissions (PR templates + CI validation per alias), per-fandom glossaries, “alias of the month” highlights
- **Translations by the community** — UI i18n packs (10+ languages) versioned in-repo, translator credits in release notes
- **The hardware lab** — opt-in, anonymous benchmark reports (model × GPU × tok/s) feeding a public “will it run on my laptop?” checker and the hardware-profiles directory
- **Curated model packs** — one-click installs from settings: *Fast chat pack*, *Quality pack*, *Polish-first pack*, each safety-labeled and size-noted
- **Trust at scale** — signed releases + checksums (already), beta channel, reproducible CI; **opt-in** telemetry only (off by default, payload fully visible in settings)
- **Support that scales** — docs site (EN/PL + community translations), FAQ grown from real issues, **community chat** (Discord/Matrix), monthly “scene prompt” events using shared codes
- **Governance** — CONTRIBUTING guide, code of conduct, good-first-issue ladder, release rota; **sponsorship/coffee fund pays for signing, notarization and distro packaging** (AUR/Flatpak) — money buys trust, never data
- **Safety at any size** — the safety filter is a hard line at 1,000 users too; per-source etiquette (rate limits), abuse-report flow for shared codes, age gate by default on public-facing instances
- **Recognition** — wall of setups (opt-in screenshots), release-note shout-outs, contributor credits — 1,000 self-hosters, 1,000 different feral setups

## 🌙 Moonshots

- [ ] Prompt → scene: describe a scene in words, get a tag query + a narrated Story sequence back
- [ ] Multi-device haptics choreography (phone + DualSense patterns driven by the same timeline)
- [ ] Curated public demo dataset (works with zero external sources)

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

### 🔭 Średni termin (1.5 → 2.0)

- [ ] Auto-analiza zdjęcia w Miarze na iOS (VisionKit na urządzeniu; dziś: miarka + linie ręczne)
- [ ] Aplikacja Apple Watch (blokada narzędziowa: xtool na Linuksie nie osadza watch apps — potrzeba projektu Xcode/macOS)
- [ ] **Wyszukiwanie semantyczne** po lokalnej bibliotece (indeks embeddingów offline, opcjonalny)
- [ ] **Sync offline-first** — ulubione/historia/dziennik między webem, telefonem i serwerem PC
- [ ] **Przełącznik języka UI PL/EN** (web + iOS)
- [ ] **Źródła-wtyczki** — własne endpointy zgodne z booru przez konfigurację
- [ ] **Profile sprzętowe** — jedno kliknięcie stroi Ollamę (CPU-only / iGPU Vulkan / karta dedykowana)

### 🌙 Pomysły duże

- [ ] Prompt → scena: opisujesz scenę słowami, dostajesz zapytanie tagów + narraną sekwencję Story
- [ ] Choreografia haptyki multi-device (telefon + DualSense z jednej osi czasu)
- [ ] Publiczne demo z kuratorowaną paczką danych (zero zewnętrznych źródeł)

### 👥 Przy 1 000 użytkowników: społeczność i skala

1 000 użytkowników nie potrzebuje centralnej chmury — potrzebuje bezbolesnego self-hostingu, łatwego dzielenia się i społeczności, która uniesie projekt ponad jednego opiekuna. Local-first zostaje architekturą; skala bierze się z otoczenia:

- **Onboarding w 5 minut** — kreator pierwszego uruchomienia (klucze źródeł, pobranie modelu, parowanie LAN) z presetami pod sprzęt; **Docker Compose** i **obrazy NAS** jedną komendą; mile widziane buildy Windows/macOS od społeczności
- **Dzielenie bez kont** — podpisane **kody scen v2** (scena + sekwencja + oś haptyki) i opt-in, **sfederowany feed scen** na zwykłych repozytoriach GitHub/stronach statycznych: bez centralnego serwera i śledzenia, moderacja po stronie opiekunów repo
- **Słownik jako dobro wspólne** — aliasy PL→EN od społeczności (szablony PR + walidacja CI per alias), glosariusze per fandom, „alias miesiąca”
- **Tłumaczenia społeczności** — paczki i18n UI (10+ języków) wersjonowane w repo, podziękowania dla tłumaczy w notatkach wydań
- **Laboratorium sprzętowe** — opt-in, anonimowe raporty benchmarków (model × GPU × tok/s) zasilające publiczny sprawdzacz „czy to ruszy na moim laptopie?” i katalog profili sprzętowych
- **Kuratorowane paczki modeli** — instalacja jednym kliknięciem z ustawień: *Fast chat pack*, *Quality pack*, *Polish-first pack*, z etykietami bezpieczeństwa i rozmiarem
- **Zaufanie w skali** — podpisane wydania + sumy (już jest), kanał beta, odtwarzalne CI; **opt-in** telemetria (domyślnie wyłączona, payload w pełni widoczny w ustawieniach)
- **Wsparcie, które się skaluje** — strona dokumentacji (EN/PL + tłumaczenia społeczności), FAQ rosnące z prawdziwych zgłoszeń, **czat społeczności** (Discord/Matrix), comiesięczne „tematy scen” na kodach współdzielenia
- **Zarządzanie** — CONTRIBUTING, kodeks postępowania, drabinka „good first issue”, rotacja wydań; **fundusz sponsorski/kawa płaci za podpisywanie, notaryzację i pakiety distro** (AUR/Flatpak) — pieniądze kupują zaufanie, nigdy danych
- **Bezpieczeństwo w każdej skali** — filtr bezpieczeństwa to twarda linia także przy 1 000 użytkowników; etykieta per źródło (limity), ścieżka zgłaszania nadużyć kodów scen, bramka wieku domyślnie na instancjach publicznych
- **Rozpoznanie** — ściana setupów (zdjęcia opt-in), podziękowania w notatkach wydań, kredyty współtwórców — 1 000 self-hosterów, 1 000 różnych dzikich konfiguracji
