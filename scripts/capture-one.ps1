param(
    [string]$Title = "Wispr Local",
    [string]$Out = "",
    [string]$ProcessName = "wispr-local"
)

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class WinCap {
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc cb, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr after, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int cmd);
    public struct RECT { public int Left, Top, Right, Bottom; }
}
"@

$pids = @(Get-Process -Name $ProcessName -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Id)
if (-not $pids) { "Process '$ProcessName' is not running"; exit 1 }

$script:target = [IntPtr]::Zero
$script:helper = New-Object System.Collections.ArrayList
$cb = {
    param($h, $l)
    $p = [uint32]0
    [WinCap]::GetWindowThreadProcessId($h, [ref]$p) | Out-Null
    if ($pids -contains [int]$p) {
        $sb = New-Object System.Text.StringBuilder 256
        [WinCap]::GetWindowText($h, $sb, 256) | Out-Null
        if ($sb.ToString() -eq $Title) { $script:target = $h }
        elseif ($sb.ToString() -eq "Wispr Local widget" -and $Title -ne "Wispr Local widget") { }
    } else {
        $sb = New-Object System.Text.StringBuilder 256
        [WinCap]::GetWindowText($h, $sb, 256) | Out-Null
        if ($sb.ToString() -eq "tray_icon_app") { $null = $script:helper.Add($h) }
    }
    return $true
}
[WinCap]::EnumWindows($cb, [IntPtr]::Zero) | Out-Null

# tray-icon's hidden message window sometimes gets forced visible by capture tools
foreach ($h in $script:helper) { [WinCap]::ShowWindow($h, 0) | Out-Null }
if ($script:target -eq [IntPtr]::Zero) { "window '$Title' not found"; exit 1 }

# Bring the target to the top without activating it.
[WinCap]::SetWindowPos($script:target, [IntPtr](-1), 0, 0, 0, 0, 0x13) | Out-Null
Start-Sleep -Milliseconds 600

$r = New-Object WinCap+RECT
[WinCap]::GetWindowRect($script:target, [ref]$r) | Out-Null
$w = $r.Right - $r.Left
$hgt = $r.Bottom - $r.Top
if ($w -le 0 -or $hgt -le 0) { "empty rect"; exit 1 }
$bmp = New-Object System.Drawing.Bitmap $w, $hgt
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($r.Left, $r.Top, 0, 0, $bmp.Size)
$g.Dispose()
if (-not $Out) { $Out = Join-Path (Split-Path $PSScriptRoot -Parent) ("capture-" + ($Title -replace '[^a-zA-Z0-9]', '-') + ".png") }
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
"$Title -> $Out ($w x $hgt)"
