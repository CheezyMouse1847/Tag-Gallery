# Tag Gallery — aplikacja Android (WebView)

Cienki kontener WebView (czysty Android framework, bez Gradle/Kotlin/AndroidX),
który ładuje webową wersję aplikacji Tag Gallery. Domyślny adres to wersja
hostowana na GitHub Pages:

```
https://cheezymouse1847.github.io/Tag-Gallery/app/
```

## Budowanie

Wymagania:

- JDK (javac + keytool; skrypt szuka ich w `$JAVA_HOME`, w PATH,
  w `/usr/lib/jvm/*/bin` oraz w `~/opt/jdk*/bin`),
- Android SDK z `platforms/android-34` oraz `build-tools/34.0.0`
  (aapt2, d8, zipalign, apksigner),
- narzędzie `zip` w PATH.

SDK jest szukane w zmiennej `$ANDROID_HOME`, a w razie jej braku w
`~/opt/android-sdk`.

```bash
./scripts/build-apk.sh
```

Skrypt wykonuje ręczny pipeline: `aapt2 compile` → `javac` (próba
`--release 17`, fallback `--release 11`) → `d8` → `aapt2 link` →
`zip` (classes.dex) → `zipalign` → `apksigner`. Wynik trafia do:

- `android/build/outputs/tag-gallery.apk`
- `~/Pobrane/tag-gallery.apk`

## Podpisywanie

APK jest podpisywany lokalnym kluczem wygenerowanym przez skrypt:

```
~/.local/share/tag-gallery/android-signing.keystore
(alias: tagallery, hasła: android/android)
```

Klucz **nie** należy do repozytorium — jest tworzony jednorazowo na maszynie
budującej. Dzięki temu kolejne buildy zachowują tę samą tożsamość podpisu
i da się instalować aktualizacje bez odinstalowywania aplikacji.

## Adres serwera PC na telefonie

Domyślnie aplikacja otwiera wersję Pages. Aby połączyć się z serwerem
uruchomionym na komputerze (np. w sieci LAN):

1. Otwórz aplikację i stuknij menu ⋮ (górny prawy róg).
2. Wybierz **„Adres serwera…”**.
3. Wpisz adres serwera PC, np. `http://192.168.1.50:3037`, i stuknij **Zapisz**.

Adres jest zapisywany w SharedPreferences i używany przy kolejnych
uruchomieniach. Opcja **„Wersja webowa (Pages)”** w tym samym menu resetuje
adres do domyślnego (GitHub Pages). Telefon i komputer muszą być w tej samej
sieci; aplikacja zezwala na ruch cleartext (`usesCleartextTraffic`), aby
możliwe było połączenie po http do serwera LAN.

## Instalacja na telefonie (adb)

```bash
adb install ~/Pobrane/tag-gallery.apk
```

Telefon musi mieć włączone debugowanie USB. Aktualizacja istniejącej
instalacji (podpisanej tym samym kluczem):
`adb install -r ~/Pobrane/tag-gallery.apk`.
