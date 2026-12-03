$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot

try {
    $envJson = Join-Path $repoRoot ".toolchain-env.json"
    if (Test-Path $envJson) {
        $cfg = Get-Content $envJson | ConvertFrom-Json
        $env:JAVA_HOME = $cfg.java_home
        $env:ANDROID_HOME = $cfg.android_sdk_root
        $env:ANDROID_SDK_ROOT = $cfg.android_sdk_root
        $env:ANDROID_NDK_HOME = $cfg.android_ndk_home
        $env:PATH = "$($cfg.java_home)\bin;$($cfg.gradle_home)\bin;$($cfg.android_sdk_root)\platform-tools;$env:PATH"
    }

    Write-Host "=== 1. Ensuring Android Release Keystore ==="
    $ksDir = Join-Path $repoRoot "app-android\keystore"
    New-Item -ItemType Directory -Force -Path $ksDir | Out-Null
    $ksFile = Join-Path $ksDir "musicflow-release.jks"
    $ksAlias = if ($env:MUSICFLOW_KEY_ALIAS) { $env:MUSICFLOW_KEY_ALIAS } else { "musicflow" }
    $ksPass = $env:MUSICFLOW_KEYSTORE_PASS
    $keyPass = if ($env:MUSICFLOW_KEY_PASS) { $env:MUSICFLOW_KEY_PASS } else { $ksPass }
    if (-not (Test-Path $ksFile) -and $ksPass) {
        & keytool -genkeypair -v `
            -keystore $ksFile `
            -storetype PKCS12 `
            -alias $ksAlias `
            -keyalg RSA -keysize 2048 -validity 10000 `
            -storepass $ksPass `
            -keypass $keyPass `
            -dname "CN=MusicFlow, OU=Audio, O=MusicFlow, C=IT"
    } elseif (-not (Test-Path $ksFile)) {
        Write-Host "INFO: MUSICFLOW_KEYSTORE_PASS not set and no keystore found -> APK will be signed with debug key."
    }

    Write-Host "=== 2. Building Rust navi-core via cargo-ndk (arm64-v8a, armeabi-v7a, x86_64) ==="
    $jniLibsDir = Join-Path $repoRoot "app-android\app\src\main\jniLibs"
    cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -P 24 -o $jniLibsDir build --release -p navi-core

    Write-Host "=== 3. Refreshing UniFFI Kotlin Bindings ==="
    cargo build -p navi-core
    & "$repoRoot\target\debug\uniffi-bindgen.exe" generate `
        --library "$repoRoot\target\debug\navi_core.dll" `
        --language kotlin `
        --out-dir "$repoRoot\app-android\app\src\main\java"

    Write-Host "=== 4. Building Signed Release APK with R8 ==="
    $androidDir = Join-Path $repoRoot "app-android"
    $sdkEscaped = $env:ANDROID_SDK_ROOT.Replace('\', '\\')
    "sdk.dir=$sdkEscaped" | Set-Content -Path (Join-Path $androidDir "local.properties") -Encoding ASCII

    Push-Location $androidDir
    try {
        if (-not (Test-Path ".\gradlew.bat")) {
            gradle wrapper --gradle-version 8.9
        }
        .\gradlew.bat assembleRelease --no-daemon
    } finally {
        Pop-Location
    }

    $distDir = Join-Path $repoRoot "dist"
    New-Item -ItemType Directory -Force -Path $distDir | Out-Null

    $apkSrc = Join-Path $androidDir "app\build\outputs\apk\release\app-release.apk"
    $apkDst = Join-Path $distDir "navidrome-android.apk"
    Copy-Item -Path $apkSrc -Destination $apkDst -Force

    $apkInfo = Get-Item $apkDst
    $sizeMb = [math]::Round($apkInfo.Length / 1MB, 2)
    $hash = (Get-FileHash -Path $apkDst -Algorithm SHA256).Hash.ToLower()

    Write-Host "SUCCESS: $apkDst"
    Write-Host "Size: $sizeMb MB ($($apkInfo.Length) bytes)"
    Write-Host "SHA-256: $hash"
} finally {
    Pop-Location
}
