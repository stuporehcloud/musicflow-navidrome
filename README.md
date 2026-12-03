# MusicFlow

Native Navidrome client for Windows and Android, built on top of a shared Rust core (`navi-core`).

I built this because I wanted a Subsonic/Navidrome player that doesn't pull in Electron, Chromium, or a desktop JVM. Windows is a single portable `.exe` (~14 MB private RAM idle) and Android is a standard Compose + Media3 app sharing the same Rust networking, cache, database, and EQ code.

## Features

- **Navidrome / OpenSubsonic (`1.16.1`)**: standard salted MD5 token auth (`t = md5(password + salt)` generated per request). Passwords are stored in Windows Credential Manager on desktop and Android Keystore (AES-256-GCM) on mobile. Optional toggle for self-signed HTTPS certificates.
- **10-band equalizer**: 31 Hz to 16 kHz (±12 dB) plus preamp, implemented as 64-bit biquad peaking filters in Rust. Runs identically on Windows and Android (via a zero-copy JNI `AudioProcessor` in Media3), with live coefficient updates and built-in/custom presets (Rock, Pop, Jazz, Classical, Bass Boost, Vocal, etc.).
- **Offline downloads & prefetching**: download individual tracks, albums, or playlists for offline playback, with a dedicated queue view and an Android foreground service. While streaming, the app caches the currently playing track progressively and prefetches the next 3 tracks in the queue (respecting shuffle, repeat, and queue reordering).
- **Gapless playback & crossfade**: configurable crossfade (0–12 s) and gapless transitions.
- **Wishlist**: local SQLite list where you can jot down tracks or albums you want to add later and check with one click (`search3`) if they've shown up on your Navidrome server.
- **Native integration**: Windows SMTC (media keys and system overlay), Android `MediaSessionService` (lock screen, Bluetooth/headset controls), two dark themes (Cyber-Glass and OLED Pure Dark), and English / Italian UI.

## Usage

### Connecting to a server

1. Launch the app and open the connection screen.
2. Enter your Navidrome URL (e.g. `http://192.168.1.10:4533` or `https://music.example.com`), username, and password.
3. Enable **Self-signed HTTPS certificates** only if your server uses a local self-signed cert.
4. Click **Test connection** to verify `ping`, then **Save and connect**.

### Windows

Run `dist/navidrome-windows.exe` directly — it's portable, statically linked against the MSVC CRT, and needs no installer or runtime. App data is saved in `%APPDATA%\MusicFlow`.

Shortcuts:
- `Space` — Play / Pause
- `Ctrl + Right` / `Ctrl + Left` — Next / Previous track
- `Ctrl + Up` / `Ctrl + Down` — Volume up / down
- `Ctrl + K` — Quick search

You can also test local decoding and the EQ directly without a server:

```powershell
.\dist\navidrome-windows.exe --play-file path\to\track.flac
```

To open the 10-band equalizer, click the EQ icon in the bottom-right corner (or expand it to the main view from the EQ panel).

### Android

Install `dist/navidrome-android.apk` directly on the phone or via `adb`:

```bash
adb install -r dist/navidrome-android.apk
```

Open the full-screen player from the mini-player and tap **EQ** to adjust bands or switch presets while music is playing. Downloads run in the background with a progress notification.

### Settings & offline behavior

From **Settings** you can switch between the Cyber-Glass (`#131317`) and OLED (`#08070D`) themes, change language (English / Italian), adjust crossfade duration, set the LRU cache cap, and pick the downloads folder. Manual downloads are protected from LRU cache eviction.

## Building from source

### Prerequisites

- **Rust** stable (1.80+)
- **Windows**: `x86_64-pc-windows-msvc` target and Visual Studio C++ Build Tools
- **Android**: JDK 17, Android SDK Platform 35, Build-Tools 35.0.0, NDK r27 (`27.0.12077973`), Gradle 8.9, `cargo-ndk`, and Rust targets `aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android`

On Windows, `scripts/setup-android-toolchain.ps1` downloads and wires up the JDK, Android SDK, NDK, and `cargo-ndk` locally without needing Android Studio.

### Run tests

```powershell
cargo test
```

Covers Subsonic auth vectors, ping/error handling, 10-band EQ frequency response and preamp, 3-track prefetch planning (shuffle, repeat, queue edits), LRU cache protection for manual downloads, download queue state, mid-track network drop playback continuity, and Windows UI rendering snapshots.

### Build Windows release (`dist/navidrome-windows.exe`)

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-windows.ps1
```

### Build Android release (`dist/navidrome-android.apk`)

Windows (PowerShell):

```powershell
# First-time setup if JDK/SDK/NDK aren't installed:
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\setup-android-toolchain.ps1

# Cross-compile Rust (3 ABIs) + UniFFI bindings + Gradle assembleRelease (R8) + signing:
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-android.ps1
```

Linux / macOS:

```bash
./scripts/build-android.sh
```

### Android release signing

Release builds look for a local PKCS12 keystore at `app-android/keystore/musicflow-release.jks` (gitignored). Set `MUSICFLOW_KEYSTORE_PASS` before running the build script (optional: `MUSICFLOW_KEY_PASS`, `MUSICFLOW_KEY_ALIAS` defaulting to `musicflow`). If `MUSICFLOW_KEYSTORE_PASS` is unset, Gradle falls back to the local debug key.

To create a keystore:

```powershell
$env:MUSICFLOW_KEYSTORE_PASS = "<your-password>"
$env:MUSICFLOW_KEY_PASS = "<your-password>"
keytool -genkeypair -v `
  -keystore app-android/keystore/musicflow-release.jks `
  -storetype PKCS12 `
  -alias musicflow `
  -keyalg RSA -keysize 2048 -validity 10000 `
  -storepass $env:MUSICFLOW_KEYSTORE_PASS `
  -keypass $env:MUSICFLOW_KEY_PASS `
  -dname "CN=MusicFlow, OU=Audio, O=MusicFlow, C=IT"
```

## Project structure

```text
.
├── Cargo.toml                 # Rust workspace (opt-level=3, fat LTO, strip, panic=abort)
├── navi-core/                 # Shared Rust library
│   └── src/
│       ├── subsonic/          # OpenSubsonic HTTP client, auth, DTOs (reqwest + rustls)
│       ├── db/                # SQLite (WAL mode) catalog, cache index, presets, history
│       ├── dsp/               # 10-band biquad EQ (lock-free coefficient swap)
│       ├── prefetch/          # 3-track lookahead planner & progressive stream caching
│       ├── cache/             # LRU disk cache (keeps manual downloads pinned)
│       ├── downloads/         # Offline download manager
│       ├── wishlist/          # Local wishlist + Navidrome availability lookup
│       ├── ffi/               # UniFFI + JNI bindings for Android
│       └── i18n.rs            # EN / IT strings
├── app-windows/               # Native Windows app
│   ├── src/
│   │   ├── audio/             # symphonia decoder -> resampler -> EQ -> cpal WASAPI
│   │   ├── platform/          # WinCred credential storage & SMTC media controls
│   │   └── main.rs
│   └── ui/                    # Slint UI files (theme, widgets, views, panels)
├── app-android/               # Native Android app (Kotlin + Jetpack Compose)
│   └── app/src/main/java/com/musicflow/navidrome/
│       ├── player/            # Media3 MediaSessionService & JNI EQ AudioProcessor
│       ├── download/          # Foreground service for offline downloads
│       ├── security/          # Android Keystore AES-256-GCM credential storage
│       ├── ui/                # Compose screens, player/EQ sheets, theme
│       └── viewmodel/         # App state bridging to navi-core via UniFFI
├── assets/fonts/              # Shared fonts (Plus Jakarta Sans, Inter, Material Symbols)
├── designdesktop/             # Desktop UI design references
├── designmobile/              # Mobile UI design references
├── scripts/                   # Build and Android toolchain setup scripts
└── dist/                      # Output directory for release binaries (gitignored)
```

### Architecture notes

- **Why `winit-software` on Windows**: Slint's OpenGL backend (`winit-femtovg`) pulled in ~150 MB of NVIDIA driver overhead on desktop (~163 MB private bytes idle) and woke up the dGPU on laptops. Switching to Slint's dirty-region software renderer dropped idle private RAM to ~14 MB (~15.6 MB playing with the 10-band EQ enabled) while keeping CPU usage under 0.1% total.
- **Audio path on Android**: `NaviRustEqAudioProcessor` passes direct PCM `ByteBuffer` pointers straight to `navi-core` over JNI (`GetDirectBufferAddress`), avoiding per-buffer Kotlin heap allocations. The Tokio runtime inside `navi-core` is capped at 2 worker threads.

## License

GPL-3.0-only (matching Slint's open-source license for the Windows app).
