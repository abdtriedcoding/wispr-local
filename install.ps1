# Install Wispr Local for the current user: desktop and Start Menu shortcuts
# (with the app icon) plus an App Paths entry so Windows search finds it.
$root = $PSScriptRoot
$exe = Join-Path $root "app\target\release\wispr-local.exe"
# Preferred engine: Parakeet GGUF (transcribe.cpp). Whisper .bin still works.
$model = Join-Path $root "models\parakeet-unified-en-0.6b-Q8_0.gguf"
if (-not (Test-Path $model)) {
    $model = Join-Path $root "models\ggml-small.en.bin"
}

if (-not (Test-Path $exe)) {
    throw "wispr-local.exe not found. Build it first: cd app; cargo build --release"
}
if (-not (Test-Path $model)) {
    throw "No model found in models\\. Download parakeet-unified-en-0.6b-Q8_0.gguf (recommended) or ggml-small.en.bin into models\\ first (see README)."
}

# The exe links against the MinGW runtime. Copy it next to the binary so the
# shortcut also works on a PATH that does not include MinGW (otherwise the
# app exits instantly with STATUS_DLL_NOT_FOUND / 0xC0000135).
$mingwBin = $null
$gccCommand = Get-Command "gcc" -ErrorAction SilentlyContinue
if ($gccCommand) { $mingwBin = Split-Path $gccCommand.Source }
if (-not $mingwBin) {
    $wingetPackages = Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages"
    if (Test-Path $wingetPackages) {
        $gcc = Get-ChildItem $wingetPackages -Recurse -Filter "gcc.exe" -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match 'WinLibs|mingw64' } |
            Select-Object -First 1
        if ($gcc) { $mingwBin = $gcc.DirectoryName }
    }
}
if ($mingwBin) {
    foreach ($dll in @("libgcc_s_seh-1.dll", "libstdc++-6.dll", "libwinpthread-1.dll")) {
        $src = Join-Path $mingwBin $dll
        if (Test-Path $src) {
            Copy-Item $src (Join-Path $root "app\target\release") -Force
            Write-Host "dll: $dll"
        }
    }
} else {
    Write-Warning "MinGW runtime DLLs not copied (gcc not found). If the app exits instantly, copy libgcc_s_seh-1.dll, libstdc++-6.dll and libwinpthread-1.dll from your MinGW bin folder next to wispr-local.exe."
}

$ws = New-Object -ComObject WScript.Shell
foreach ($dir in @(
    (Join-Path $env:USERPROFILE "Desktop"),
    (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs")
)) {
    $lnk = $ws.CreateShortcut((Join-Path $dir "Wispr Local.lnk"))
    $lnk.TargetPath = $exe
    $lnk.Arguments = "desktop --model `"$model`""
    $lnk.WorkingDirectory = $root
    $lnk.IconLocation = "$exe,0"
    $lnk.Description = "Private, offline dictation"
    $lnk.Save()
    Write-Host "shortcut: $(Join-Path $dir 'Wispr Local.lnk')"
}

$key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\App Paths\wispr-local.exe"
New-Item -Path $key -Force | Out-Null
Set-ItemProperty -Path $key -Name "(Default)" -Value $exe
Set-ItemProperty -Path $key -Name "Path" -Value $root
Write-Host "registered: $key"
Write-Host "Done. Launch Wispr Local from your desktop or the Start Menu."
