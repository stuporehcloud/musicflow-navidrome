$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$repoRoot = Split-Path -Parent $PSScriptRoot
Write-Host "=== Checking Drive Space ==="
$driveC = [System.IO.DriveInfo]::new("C")
$driveF = [System.IO.DriveInfo]::new("F")
$freeC_GB = [math]::Round($driveC.AvailableFreeSpace / 1GB, 1)
$freeF_GB = [math]::Round($driveF.AvailableFreeSpace / 1GB, 1)
Write-Host "Free space -> C: ${freeC_GB} GB | F: ${freeF_GB} GB"

if ($freeC_GB -ge 12) {
    $toolBase = Join-Path $env:LOCALAPPDATA "MusicFlowToolchain"
    $sdkRoot = Join-Path $env:LOCALAPPDATA "Android\Sdk"
} else {
    $toolBase = "F:\musicflow\.android-toolchain"
    $sdkRoot = Join-Path $toolBase "Sdk"
}

New-Item -ItemType Directory -Force -Path $toolBase | Out-Null
New-Item -ItemType Directory -Force -Path $sdkRoot | Out-Null

Write-Host "=== 1. Adding Rust Android Targets ==="
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android

Write-Host "=== 2. Installing cargo-ndk ==="
if (-not (Get-Command cargo-ndk -ErrorAction SilentlyContinue)) {
    cargo install cargo-ndk
} else {
    Write-Host "cargo-ndk already installed"
}

Write-Host "=== 3. Ensuring JDK 17 ==="
$jdkRoot = Join-Path $toolBase "jdk-17"
$javacExe = Get-ChildItem -Path $jdkRoot -Filter "javac.exe" -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $javacExe) {
    $jdkZip = Join-Path $toolBase "temurin17.zip"
    Write-Host "Downloading Eclipse Temurin JDK 17..."
    Invoke-WebRequest -Uri "https://api.adoptium.net/v3/binary/latest/17/ga/windows/x64/jdk/hotspot/normal/eclipse" -OutFile $jdkZip
    New-Item -ItemType Directory -Force -Path $jdkRoot | Out-Null
    Expand-Archive -Path $jdkZip -DestinationPath $jdkRoot -Force
    Remove-Item $jdkZip -Force
    $javacExe = Get-ChildItem -Path $jdkRoot -Filter "javac.exe" -Recurse | Select-Object -First 1
}
$javaHome = Split-Path -Parent (Split-Path -Parent $javacExe.FullName)
$env:JAVA_HOME = $javaHome
$env:PATH = "$javaHome\bin;$env:PATH"
Write-Host "JAVA_HOME = $javaHome"
& "$javaHome\bin\java.exe" -version

Write-Host "=== 4. Ensuring Android Command-Line Tools, SDK 35 & NDK 27 ==="
$cmdlineLatest = Join-Path $sdkRoot "cmdline-tools\latest"
$sdkManager = Join-Path $cmdlineLatest "bin\sdkmanager.bat"
if (-not (Test-Path $sdkManager)) {
    $cmdZip = Join-Path $toolBase "cmdline-tools.zip"
    Write-Host "Downloading Android Command-Line Tools..."
    Invoke-WebRequest -Uri "https://dl.google.com/android/repository/commandlinetools-win-11076708_latest.zip" -OutFile $cmdZip
    $tmpExtract = Join-Path $toolBase "cmdline-extract"
    if (Test-Path $tmpExtract) { Remove-Item $tmpExtract -Recurse -Force }
    Expand-Archive -Path $cmdZip -DestinationPath $tmpExtract -Force
    New-Item -ItemType Directory -Force -Path (Join-Path $sdkRoot "cmdline-tools") | Out-Null
    if (Test-Path $cmdlineLatest) { Remove-Item $cmdlineLatest -Recurse -Force }
    Move-Item -Path (Join-Path $tmpExtract "cmdline-tools") -Destination $cmdlineLatest
    Remove-Item $tmpExtract -Recurse -Force
    Remove-Item $cmdZip -Force
}

$env:ANDROID_HOME = $sdkRoot
$env:ANDROID_SDK_ROOT = $sdkRoot

Write-Host "Accepting Android SDK licenses and installing Platform 35, Build-Tools 35.0.0, and NDK 27..."
$yesInput = ("y`n" * 40)
$yesInput | & $sdkManager --sdk_root="$sdkRoot" --licenses | Out-Null
$yesInput | & $sdkManager --sdk_root="$sdkRoot" "platform-tools" "platforms;android-35" "build-tools;35.0.0" "ndk;27.0.12077973"

$ndkHome = Join-Path $sdkRoot "ndk\27.0.12077973"

Write-Host "=== 5. Ensuring Gradle 8.9 Distribution ==="
$gradleRoot = Join-Path $toolBase "gradle-8.9-dir"
$gradleBat = Get-ChildItem -Path $gradleRoot -Filter "gradle.bat" -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $gradleBat) {
    $gradleZip = Join-Path $toolBase "gradle-8.9-bin.zip"
    Write-Host "Downloading Gradle 8.9..."
    Invoke-WebRequest -Uri "https://services.gradle.org/distributions/gradle-8.9-bin.zip" -OutFile $gradleZip
    New-Item -ItemType Directory -Force -Path $gradleRoot | Out-Null
    Expand-Archive -Path $gradleZip -DestinationPath $gradleRoot -Force
    Remove-Item $gradleZip -Force
    $gradleBat = Get-ChildItem -Path $gradleRoot -Filter "gradle.bat" -Recurse | Select-Object -First 1
}
$gradleHome = Split-Path -Parent (Split-Path -Parent $gradleBat.FullName)

$envConfig = @{
    java_home = $javaHome
    android_sdk_root = $sdkRoot
    android_ndk_home = $ndkHome
    gradle_home = $gradleHome
}
$envJsonPath = Join-Path $repoRoot ".toolchain-env.json"
$envConfig | ConvertTo-Json | Set-Content -Path $envJsonPath -Encoding UTF8

Write-Host "=== 6. Fetching Open-Source UI Fonts (Plus Jakarta Sans, Inter, Material Symbols) ==="
$fontsDir = Join-Path $repoRoot "assets\fonts"
New-Item -ItemType Directory -Force -Path $fontsDir | Out-Null
$fontSources = @(
    @{ Name = "PlusJakartaSans.ttf"; Url = "https://raw.githubusercontent.com/google/fonts/main/ofl/plusjakartasans/PlusJakartaSans%5Bwght%5D.ttf" },
    @{ Name = "Inter.ttf"; Url = "https://raw.githubusercontent.com/google/fonts/main/ofl/inter/Inter%5Bopsz%2Cwght%5D.ttf" },
    @{ Name = "MaterialSymbolsOutlined.ttf"; Url = "https://raw.githubusercontent.com/google/material-design-icons/master/variablefont/MaterialSymbolsOutlined%5BFILL%2CGRAD%2Copsz%2Cwght%5D.ttf" }
)
foreach ($f in $fontSources) {
    $dest = Join-Path $fontsDir $f.Name
    if (-not (Test-Path $dest)) {
        try {
            Write-Host "Downloading $($f.Name)..."
            Invoke-WebRequest -Uri $f.Url -OutFile $dest
        } catch {
            Write-Warning "Optional font download skipped for $($f.Name): $_"
        }
    }
}

Write-Host "=== Toolchain Setup Complete! ==="
Get-Content $envJsonPath
