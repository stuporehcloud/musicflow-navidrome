# MusicFlow • Navidrome Spatial Studio

Applicazione di streaming musicale ad altissima efficienza per server **Navidrome** (API **Subsonic / OpenSubsonic** `1.16.1`), progettata come **due applicazioni native indipendenti** (Windows Desktop `.exe` portable e Android `.apk` installabile) costruite attorno a una libreria Rust comune (`navi-core`).

Priorità architetturale assoluta: **consumo minimo di CPU, RAM e batteria**, assenza totale di runtime pesanti (niente Electron, WebView, Chromium o JVM desktop) e fedeltà al design system *Cyber-Glass Audio* (`designdesktop/` e `designmobile/`).

---

## 1. Artefatti di Release Pronti all'Uso (`dist/`)

Entrambe le build di produzione sono state compilate, ottimizzate, firmate e verificate nella cartella `dist/`:

| Piattaforma | Percorso File | Dimensione | Checksum SHA-256 |
| :--- | :--- | :--- | :--- |
| **Windows 10/11 x64** (Portable `.exe`, CRT statico, LTO) | `dist/navidrome-windows.exe` | **31,29 MB** (`32.805.888` byte) | `a50dc8de450717f9c207b1eb44d57956f66d24e27d661832739a3a0fd667dd12` |
| **Android 7.0+ (`minSdk 24`, `targetSdk 35`)** (Signed Release `.apk`, R8 + 3 ABI) | `dist/navidrome-android.apk` | **17,01 MB** (`17.834.482` byte) | `0738900b18d2e90995d09fc86359128ae4297b94996382b7448bba4c028afc07` |

### Verifiche binarie eseguite
- **Windows (`dumpbin /dependents`)**: nessun runtime esterno da installare; il CRT MSVC è collegato staticamente (`+crt-static`, nessuna dipendenza da `vcruntime140.dll`, `msvcp140.dll` o `opengl32.dll`; esclusivamente DLL di sistema standard di Windows 10/11). I dati utente vengono salvati in `%APPDATA%\MusicFlow`.
- **Android (`apksigner verify --verbose`)**: firma verificata con **APK Signature Scheme v2**, codice Kotlin/Java minificato con **R8** (`isMinifyEnabled = true`, `isShrinkResources = true`) e librerie native Rust `libnavi_core.so` compilate per `arm64-v8a` (`4,91 MB`), `armeabi-v7a` (`3,74 MB`) e `x86_64` (`5,35 MB`).

---

## 2. Struttura del Repository e Scelte Architetturali

```text
musicflow app/
├── Cargo.toml                 # Workspace Rust (opt-level=3, fat LTO, codegen-units=1, panic=abort, strip)
├── navi-core/                 # Libreria Rust condivisa (Subsonic, SQLite WAL, DSP EQ 10 bande, Cache LRU, Prefetch, UniFFI + JNI)
├── app-windows/               # App nativa Windows 10/11 (Slint UI + symphonia + cpal WASAPI + WinCred + SMTC + winres)
├── app-android/               # App nativa Android (Kotlin + Jetpack Compose + Media3/ExoPlayer + Foreground Download + JNI EQ)
├── assets/fonts/              # Font tipografici condivisi (Plus Jakarta Sans, Inter, Material Symbols Outlined)
├── scripts/                   # Script automatizzati di setup toolchain e build release (Windows e Android)
└── dist/                      # File finali pronti alla distribuzione (navidrome-windows.exe, navidrome-android.apk)
```

### Motivazione delle scelte tecnologiche
1. **`navi-core` (Rust puro, condiviso)**:
   - Client HTTP/TLS asincrono (`reqwest` + `rustls` con `ring` + `tokio` limitato a 2 worker thread I/O) con autenticazione Subsonic standard `t = md5(password + salt)` generato con CSPRNG ad ogni richiesta (password mai inviata in chiaro in rete né registrata nei log).
   - Database locale **SQLite** (`rusqlite` `bundled` in modalità WAL) per catalogo offline, stato download, cache LRU, preset EQ, cronologia e lista *Desiderati*.
   - **DSP Equalizzatore a 10 bande** (`31 Hz – 16 kHz`, `±12 dB` + Preamp): filtri biquad peaking calcolati in virgola mobile a `64 bit` con coefficienti aggiornati *lock-free* (`ArcSwap`/double-buffer atomico) in tempo reale senza interrompere né causare click sull'audio.
   - **Pianificatore di Prefetch puro e deterministico** (`navi_core::prefetch::planner`): finestra scorrevole sui **prossimi 3 brani reali** della coda (rispettando shuffle, `Repeat All`/`One` e riordino coda), priorità sequenziale `1° -> 2° -> 3°`, cancellazione immediata dei download obsoleti e **scrittura progressiva in cache del brano in riproduzione**, così un'interruzione di rete a brano iniziato consente di completare il brano corrente e i 3 successivi senza interruzioni.
2. **`app-windows` (Slint `winit-software` + `symphonia` + `cpal`)**:
   - **Slint** compila il markup dichiarativo direttamente in codice macchina Rust nativo. L'uso del backend dirty-region `winit-software` (con shaping OpenType `Parley`/`Swash` e supporto completo a gradienti, trasparenze *Cyber-Glass* e ombre soffuse) evita il caricamento dei driver OpenGL discreti desktop (~150 MB risparmiati e nessun risveglio della GPU dedicata sui laptop), riducendo la RAM privata a soli **14,01 MB**.
   - Catena audio interamente in Rust (`symphonia` -> resampler -> `EqualizerEngine` 10 bande -> `cpal` WASAPI) su thread dedicato sincronizzato con `Condvar` (zero busy-wait), con transizioni **gapless**, **crossfade configurabile** (`0–12 s`), **Windows Credential Manager (`WinCred`)** e integrazione **SMTC** (controlli multimediali di sistema e tasti media hardware).
3. **`app-android` (Kotlin + Jetpack Compose + Media3/ExoPlayer + JNI DSP)**:
   - **Jetpack Compose** nativo garantisce pieno supporto alle API Android moderne, consumi minimi grazie a ricomposizioni mirate e integrazione impeccabile con **Media3 `MediaSessionService`** (notifica multimediale, lock screen, comandi cuffie/Bluetooth).
   - **Equalizzatore identico a Windows**: `NaviRustEqAudioProcessor` implementa `androidx.media3.common.audio.AudioProcessor` passando i `ByteBuffer` diretti PCM zero-copy via JNI (`GetDirectBufferAddress`) direttamente al motore biquad Rust di `navi-core`.
   - **Credenziali cifrate** con `AES-256-GCM` tramite **Android Keystore** (`SecureCredentialStore`) e download offline in background tramite **Foreground Service (`dataSync`)** con notifica di avanzamento.

---

## 3. Metriche di Efficienza Rilevate e Ottimizzazioni

Misure effettuate sull'eseguibile di release `dist/navidrome-windows.exe` su Windows x64 (24 core logici, finestra di campionamento di `5,01 s` dopo inizializzazione completa di UI, SQLite WAL, Tokio, SMTC e device audio WASAPI):

| Scenario | RAM Private Bytes | RAM Working Set | CPU (Sistema) | CPU (1 Core Logico) |
| :--- | :--- | :--- | :--- | :--- |
| **Windows a riposo (Idle)** | **14,01 MB** | **47,07 MB** | **0,013%** | **0,31%** (`15,6 ms` su `5,01 s`) |
| **Windows in riproduzione + EQ 10 bande attivo (`Rock`)** | **15,64 MB** | **50,71 MB** | **0,026%** | **0,62%** (`31,2 ms` su `5,01 s`) |

> **Nota sull'ottimizzazione effettuata prima della consegna**: durante il primo rilevamento con backend OpenGL (`winit-femtovg`), il driver grafico desktop (`nvgpucomp64.dll` + `nvoglv64.dll`) allocava da solo oltre `150 MB` portando i *Private Bytes* a riposo a `162,77 MB`. Passando al renderer dirty-region `winit-software` di Slint (verificato tramite snapshot pixel-level nei test automatici), il consumo di RAM privata è sceso da **162,77 MB a 14,01 MB (-91,4%)**, eliminando anche il risveglio della GPU dedicata sui portatili.

### Scomposizione binaria Android (`dist/navidrome-android.apk`)
- **APK universale firmato (3 ABI)**: `16,98 MB` (`17.809.250` byte)
  - `classes.dex` (Kotlin + Compose + Media3 + UniFFI, compresso e ridotto con R8): `1,86 MB` (`3,85 MB` non compresso)
  - `lib/arm64-v8a/libnavi_core.so`: `4,91 MB`
  - `lib/armeabi-v7a/libnavi_core.so`: `3,74 MB`
  - `lib/x86_64/libnavi_core.so`: `5,35 MB`
- **Misurazione runtime Android**: nell'ambiente di build corrente `adb devices` non rileva dispositivi fisici né emulatori collegati, pertanto non è stato possibile acquisire `dumpsys meminfo` dal vivo; l'architettura evita qualsiasi allocazione sul GC Kotlin lungo il percorso audio grazie ai `ByteBuffer` diretti JNI e limita `tokio` a 2 worker thread nativi.

---

## 4. Prerequisiti e Comandi di Build Riproducibili

### Prerequisiti
- **Rust stable** (`1.80+`) con target `x86_64-pc-windows-msvc` (e Visual Studio C++ Build Tools su Windows).
- Per Android: **JDK 17**, **Android SDK Platform 35**, **Build-Tools 35.0.0**, **NDK r27 (`27.0.12077973`)**, **Gradle 8.9** e **`cargo-ndk`** + target Rust `aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android`.
  - Su Windows è disponibile lo script automatico `scripts/setup-android-toolchain.ps1` che installa e configura l'intera toolchain Android/JDK/NDK/cargo-ndk senza richiedere Android Studio.

### 1. Eseguire tutti i test unitari e di integrazione
```powershell
cargo test
```
Copre: vettori ufficiali MD5 Subsonic, assenza password in chiaro nelle query/log, ping ed errori `code 40` Subsonic, risposta in frequenza e preamp dell'equalizzatore DSP a 10 bande, pianificatore di prefetch a finestra di 3 brani (shuffle, `Repeat All`, riordino/cancellazione, skip brani locali), protezione download manuali nella cache LRU, pausa/ripresa/cancellazione coda download, test integrato di caduta connessione a brano avviato (completamento del brano corrente + 3 brani precaricati) e test di rendering della shell *Cyber-Glass* Windows.

### 2. Compilare l'eseguibile portable Windows (`dist/navidrome-windows.exe`)
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-windows.ps1
```

### 3. Compilare l'APK release firmato Android (`dist/navidrome-android.apk`)
Su Windows (PowerShell):
```powershell
# Solo alla prima configurazione se JDK/Android SDK/NDK non sono già presenti:
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\setup-android-toolchain.ps1

# Compilazione Rust NDK (3 ABI) + generazione binding UniFFI + Gradle assembleRelease con R8 + firma APK:
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-android.ps1
```

Su Linux / macOS (Bash):
```bash
./scripts/build-android.sh
```

---

## 5. Keystore di Release Android

L'APK `dist/navidrome-android.apk` è firmato tramite una keystore locale (esclusa dal repository Git tramite `.gitignore` per sicurezza):
- **Percorso locale**: `app-android/keystore/musicflow-release.jks` (formato `PKCS12`, RSA 2048-bit, validità 10.000 giorni)
- **Variabili d'ambiente per la build firmata**:
  - `MUSICFLOW_KEYSTORE_PASS` (password del keystore; se assente, Gradle usa automaticamente la chiave di debug locale)
  - `MUSICFLOW_KEY_PASS` (opzionale, default uguale a `MUSICFLOW_KEYSTORE_PASS`)
  - `MUSICFLOW_KEY_ALIAS` (opzionale, default `musicflow`)

Per generare da zero la propria keystore locale (come documentato anche in `app-android/keystore/README.md`):
```powershell
$env:MUSICFLOW_KEYSTORE_PASS = "<YOUR_KEYSTORE_PASSWORD>"
$env:MUSICFLOW_KEY_PASS = "<YOUR_KEY_PASSWORD>"
keytool -genkeypair -v `
  -keystore app-android/keystore/musicflow-release.jks `
  -storetype PKCS12 `
  -alias musicflow `
  -keyalg RSA -keysize 2048 -validity 10000 `
  -storepass $env:MUSICFLOW_KEYSTORE_PASS `
  -keypass $env:MUSICFLOW_KEY_PASS `
  -dname "CN=MusicFlow, OU=Audio, O=MusicFlow, C=IT"
```

---

## 6. Licenza

Questo progetto è distribuito con licenza **GPL-3.0-only** (in linea con la licenza open source di Slint per l'applicazione Windows).

---

## 7. Come Testare le Applicazioni

1. **Avvio**:
   - **Windows**: avvia direttamente `dist\navidrome-windows.exe` (nessuna installazione richiesta; scorciatoie: `Spazio` play/pausa, `Ctrl+Freccia Destra/Sinistra` traccia successiva/precedente, `Ctrl+Su/Giù` volume, `Ctrl+K` ricerca rapida, più tasti multimediali hardware / overlay SMTC di Windows). È anche possibile testare subito decodifica ed EQ su un file locale con `dist\navidrome-windows.exe --play-file percorso\brano.flac`.
   - **Android**: installa `dist/navidrome-android.apk` su smartphone (`adb install -r dist/navidrome-android.apk` oppure copiando il file `.apk` sul telefono).
2. **Connessione a Navidrome**:
   - Inserisci URL del server (es. `http://192.168.1.10:4533` o `https://...`), utente e password; attiva *"Certificati HTTPS self-signed"* solo se utilizzi un certificato autofirmato locale. Premi **Prova connessione** (`ping`) e poi **Salva e connetti**.
3. **Equalizzatore a 10 bande**:
   - Su **Windows**, apri il pannello laterale destro (`320px`) cliccando l'icona equalizzatore in basso a destra (oppure premi **Espandi** nel tab `EQ` per aprire la console EQ estesa a centro pagina).
   - Su **Android**, apri il player a schermo intero dal mini-player e tocca **EQ** per aprire il bottom sheet a 10 bande. Muovi gli slider o cambia preset (`Rock`, `Pop`, `Jazz`, `Classica`, `Bassi potenziati`, `Voce`, o salva un preset personalizzato) durante la riproduzione per verificare la risposta istantanea senza interruzioni.
4. **Download Offline, Prefetch 3 Brani e Temi**:
   - Scarica singoli brani, interi album o playlist e controlla l'avanzamento/spazio nella vista **Download**.
   - Avvia una coda di almeno 4 brani, attendi pochi secondi il precaricamento silenzioso dei successivi 3 brani e scollega la rete: il brano corrente (grazie alla cache progressiva) e i 3 successivi proseguiranno senza alcuna interruzione.
   - In **Impostazioni** puoi commutare in tempo reale il tema scuro tra **Cyber-Glass (`#131317`)** e **OLED Pure Dark (`#08070D`)**, la lingua (**Italiano / English**), il crossfade, il limite della cache LRU e la cartella dei download.
   - In **Desiderati** puoi annotare brani/album nella wishlist SQLite locale e verificare con un clic (`search3`) se sono nel frattempo diventati disponibili sul tuo server Navidrome.
