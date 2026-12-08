# Start Wispr Local (release build).
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
# Put the toolchain (cargo + MinGW) on PATH for this session: the build
# needs it, and the exe needs the MinGW runtime DLLs from that PATH.
if (Test-Path (Join-Path $root "env.ps1")) { . (Join-Path $root "env.ps1") }
$exe = Join-Path $root "app\target\release\wispr-local.exe"
if (-not (Test-Path $exe)) {
    Write-Host "Release binary not found. Building..." -ForegroundColor Yellow
    Push-Location (Join-Path $root "app")
    cargo build --release
    Pop-Location
}
Push-Location $root
& $exe desktop --model (Join-Path $root "models\ggml-base.en.bin")
Pop-Location
