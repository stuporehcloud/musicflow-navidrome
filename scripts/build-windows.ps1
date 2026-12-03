$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot

try {
    Write-Host "=== Building MusicFlow Windows Portable Executable (x86_64-pc-windows-msvc, +crt-static, LTO) ==="
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = "-C target-feature=+crt-static"

    cargo build --release -p app-windows --target x86_64-pc-windows-msvc

    $distDir = Join-Path $repoRoot "dist"
    New-Item -ItemType Directory -Force -Path $distDir | Out-Null

    $srcExe = Join-Path $repoRoot "target\x86_64-pc-windows-msvc\release\navidrome-windows.exe"
    $dstExe = Join-Path $distDir "navidrome-windows.exe"
    Copy-Item -Path $srcExe -Destination $dstExe -Force

    $fileInfo = Get-Item $dstExe
    $sizeMb = [math]::Round($fileInfo.Length / 1MB, 2)
    $hash = (Get-FileHash -Path $dstExe -Algorithm SHA256).Hash.ToLower()

    Write-Host "SUCCESS: $dstExe"
    Write-Host "Size: $sizeMb MB ($($fileInfo.Length) bytes)"
    Write-Host "SHA-256: $hash"
} finally {
    Pop-Location
}
