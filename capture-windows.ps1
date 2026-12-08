param(
    [string]$ProcessName = "wispr-local",
    [string]$OutDir = "C:\Users\abdullah\Projects\wispr-local\shots"
)

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class Win32 {
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc cb, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
    [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern int GetClassName(IntPtr hWnd, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int cmd);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    public struct RECT { public int Left, Top, Right, Bottom; }
}
"@

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$procs = Get-Process -Name $ProcessName -ErrorAction SilentlyContinue
if (-not $procs) { "Process '$ProcessName' is not running"; exit 1 }
$pids = $procs | Select-Object -ExpandProperty Id

$found = New-Object System.Collections.ArrayList
$callback = {
    param($hWnd, $lParam)
    $pid_value = [uint32]0
    [Win32]::GetWindowThreadProcessId($hWnd, [ref]$pid_value) | Out-Null
    if ($pids -contains [int]$pid_value) {
        $sb = New-Object System.Text.StringBuilder 256
        [Win32]::GetWindowText($hWnd, $sb, 256) | Out-Null
        $cls = New-Object System.Text.StringBuilder 256
        [Win32]::GetClassName($hWnd, $cls, 256) | Out-Null
        $rect = New-Object Win32+RECT
        [Win32]::GetWindowRect($hWnd, [ref]$rect) | Out-Null
        $null = $found.Add([PSCustomObject]@{
            Handle  = $hWnd
            Title   = $sb.ToString()
            Class   = $cls.ToString()
            Visible = [Win32]::IsWindowVisible($hWnd)
            Left    = $rect.Left
            Top     = $rect.Top
            Width   = $rect.Right - $rect.Left
            Height  = $rect.Bottom - $rect.Top
        })
    }
    return $true
}
[Win32]::EnumWindows($callback, [IntPtr]::Zero) | Out-Null

foreach ($w in $found) {
    [Win32]::ShowWindow($w.Handle, 9) | Out-Null
}
Start-Sleep -Seconds 2

$index = 0
foreach ($w in $found) {
    if ($w.Width -le 0 -or $w.Height -le 0 -or -not $w.Visible) { continue }
    $bmp = New-Object System.Drawing.Bitmap $w.Width, $w.Height
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($w.Left, $w.Top, 0, 0, $bmp.Size)
    $safe = ($w.Title -replace '[^a-zA-Z0-9\- ]', '') -replace ' ', '-'
    if (-not $safe) { $safe = "window" }
    $file = Join-Path $OutDir ("{0}-{1}.png" -f $index, $safe)
    $bmp.Save($file, [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bmp.Dispose()
    [PSCustomObject]@{ Title = $w.Title; Class = $w.Class; Rect = "$($w.Left),$($w.Top) $($w.Width)x$($w.Height)"; File = $file }
    $index++
}
