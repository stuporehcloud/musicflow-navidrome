# MusicFlow Android Release Keystore

Il file `musicflow-release.jks` viene utilizzato da Gradle (`app-android/app/build.gradle.kts`) per firmare l'APK di release (`dist/navidrome-android.apk`).

> **Sicurezza**: i file `*.jks` e `*.keystore` sono esclusi in `.gitignore` e **non devono mai essere committati** in un repository pubblico.

## Variabili d'ambiente richieste per la firma release
- `MUSICFLOW_KEYSTORE_PASS`: password del keystore (obbligatoria per abilitare la firma release; se omessa, Gradle firma con la chiave di debug locale)
- `MUSICFLOW_KEY_PASS`: password della chiave (opzionale, default = `MUSICFLOW_KEYSTORE_PASS`)
- `MUSICFLOW_KEY_ALIAS`: alias della chiave (opzionale, default = `musicflow`)

## Come generare o rigenerare la keystore in locale
```powershell
keytool -genkeypair -v `
  -keystore app-android/keystore/musicflow-release.jks `
  -storetype PKCS12 `
  -alias musicflow `
  -keyalg RSA -keysize 2048 -validity 10000 `
  -storepass "<YOUR_KEYSTORE_PASSWORD>" `
  -keypass "<YOUR_KEY_PASSWORD>" `
  -dname "CN=MusicFlow, OU=Audio, O=MusicFlow, C=IT"
```
