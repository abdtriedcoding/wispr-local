# Build-environment setup for Wispr Local (Windows, GNU/MinGW toolchain).
#
# Dot-source this in the same PowerShell window before running cargo:
#
#     . .\env.ps1
#     cd app; cargo build --release
#
# It locates your Rust, MinGW-w64, CMake and libclang installs and puts them
# on PATH / in the variables the whisper-rs bindgen step needs. Paths are
# auto-detected (WinGet packages, PATH, Python site-packages); preset
# environment variables always win, so you can override any location:
#
#     $env:WISPR_MINGW_BIN  = "C:\path\to\mingw64\bin"
#     $env:LIBCLANG_PATH   = "C:\path\to\clang\native"
#
# See "Prerequisites" and "Troubleshooting" in README.md if a tool is
# reported missing below.

if (-not $env:CARGO_HOME)  { $env:CARGO_HOME  = "$env:USERPROFILE\.cargo" }
if (-not $env:RUSTUP_HOME) { $env:RUSTUP_HOME = "$env:USERPROFILE\.rustup" }

# --- MinGW-w64 (gcc / g++ for Rust's GNU target and the whisper.cpp build) ---
$mingwBin = $null
if ($env:WISPR_MINGW_BIN -and (Test-Path (Join-Path $env:WISPR_MINGW_BIN "gcc.exe"))) {
    $mingwBin = $env:WISPR_MINGW_BIN
}
if (-not $mingwBin) {
    $wingetPackages = Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages"
    if (Test-Path $wingetPackages) {
        $gcc = Get-ChildItem $wingetPackages -Recurse -Filter "gcc.exe" -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match 'WinLibs|mingw64' } |
            Select-Object -First 1
        if ($gcc) { $mingwBin = $gcc.DirectoryName }
    }
}
if (-not $mingwBin) {
    $gccCommand = Get-Command "gcc" -ErrorAction SilentlyContinue
    if ($gccCommand) { $mingwBin = Split-Path $gccCommand.Source }
}
if ($mingwBin) {
    $mingwRoot = Split-Path $mingwBin
} else {
    $mingwRoot = Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64"
    $mingwBin = Join-Path $mingwRoot "bin"
    Write-Host "env.ps1: MinGW gcc.exe not found - install WinLibs (see README Prerequisites) or set `$env:WISPR_MINGW_BIN." -ForegroundColor Yellow
}

# --- CMake (drives the whisper.cpp C++ build) ---
$cmakeDir = $null
$cmakeExe = Get-ChildItem (Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages") -Recurse -Filter "cmake.exe" -ErrorAction SilentlyContinue |
    Select-Object -First 1
if ($cmakeExe) {
    $cmakeDir = $cmakeExe.DirectoryName
} else {
    $cmakeCommand = Get-Command "cmake" -ErrorAction SilentlyContinue
    if ($cmakeCommand) { $cmakeDir = Split-Path $cmakeCommand.Source }
}
if (-not $cmakeDir) {
    Write-Host "env.ps1: CMake not found - install it (see README Prerequisites)." -ForegroundColor Yellow
    $cmakeDir = ""
}

# --- libclang (bindgen reads the whisper.cpp headers through it) ---
if (-not $env:LIBCLANG_PATH) {
    $pythonRoot = Join-Path $env:APPDATA "Python"
    if (Test-Path $pythonRoot) {
        $libclangDir = Get-ChildItem $pythonRoot -Directory -ErrorAction SilentlyContinue |
            Sort-Object Name -Descending |
            ForEach-Object { Join-Path $_.FullName "site-packages\clang\native" } |
            Where-Object { Test-Path (Join-Path $_ "libclang.dll") } |
            Select-Object -First 1
        if ($libclangDir) { $env:LIBCLANG_PATH = $libclangDir }
    }
}
if (-not $env:LIBCLANG_PATH -or -not (Test-Path (Join-Path $env:LIBCLANG_PATH "libclang.dll"))) {
    Write-Host "env.ps1: libclang not found - run: py -m pip install libclang  (see README Prerequisites)." -ForegroundColor Yellow
}

# --- PATH and compiler pins for this session ---
foreach ($dir in @("$env:USERPROFILE\.cargo\bin", $mingwBin, $cmakeDir)) {
    if ($dir -and $env:PATH -notlike "*$dir*") { $env:PATH = "$dir;$env:PATH" }
}
$env:CMAKE_GENERATOR = "MinGW Makefiles"
$env:CC  = Join-Path $mingwBin "gcc.exe"
$env:CXX = Join-Path $mingwBin "g++.exe"

# Bindgen needs the MinGW headers of the exact GCC that will link the build.
$bindgenArgs = "--target=x86_64-w64-windows-gnu -isystem `"$mingwRoot\x86_64-w64-mingw32\include`""
$gccLibDir = Join-Path $mingwRoot "lib\gcc\x86_64-w64-mingw32"
$gccVersionDir = Get-ChildItem $gccLibDir -Directory -ErrorAction SilentlyContinue | Select-Object -First 1
if ($gccVersionDir) {
    $bindgenArgs += " -isystem `"$($gccVersionDir.FullName)\include`""
}
$env:BINDGEN_EXTRA_CLANG_ARGS = $bindgenArgs

Write-Host "env.ps1: toolchain ready (MinGW: $mingwBin)"
