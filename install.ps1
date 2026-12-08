# Install Wispr Local for the current user: desktop and Start Menu shortcuts
# (with the app icon) plus an App Paths entry so Windows search finds it.
$root = $PSScriptRoot
$exe = Join-Path $root "app\target\release\wispr-local.exe"
$model = Join-Path $root "models\ggml-base.en.bin"

if (-not (Test-Path $exe)) {
    throw "wispr-local.exe not found. Build it first: cd app; cargo build --release"
}
if (-not (Test-Path $model)) {
    throw "Model not found at $model. Download ggml-base.en.bin into models\\ first."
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
