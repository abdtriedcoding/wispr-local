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
# Preferred engine: Parakeet GGUF (transcribe.cpp); fall back to Whisper .bin.
$model = Join-Path $root "models\parakeet-unified-en-0.6b-Q8_0.gguf"
if (-not (Test-Path $model)) { $model = Join-Path $root "models\ggml-small.en.bin" }
& $exe desktop --model $model
Pop-Location
