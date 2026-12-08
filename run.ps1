# Start Wispr Local (release build).
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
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
