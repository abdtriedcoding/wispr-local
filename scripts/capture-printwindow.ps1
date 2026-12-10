param(
    [string]$Title = "Wispr Local",
    [string]$Out = ""
)
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class PW {
    public delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    public struct RECT { public int Left, Top, Right, Bottom; }
}
"@
$pids = @(Get-Process -Name "wispr-local" -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Id)
$script:target = [IntPtr]::Zero
$cb = {
    param($h, $l)
    $p = [uint32]0
    [PW]::GetWindowThreadProcessId($h, [ref]$p) | Out-Null
    if ($pids -contains [int]$p) {
        $sb = New-Object System.Text.StringBuilder 256
        [PW]::GetWindowText($h, $sb, 256) | Out-Null
        if ($sb.ToString() -eq $Title) { $script:target = $h }
    }
    return $true
}
[PW]::EnumWindows($cb, [IntPtr]::Zero) | Out-Null
if ($script:target -eq [IntPtr]::Zero) { "window '$Title' not found"; exit 1 }
"visible=$([PW]::IsWindowVisible($script:target))"
[PW]::ShowWindow($script:target, 5) | Out-Null
[PW]::SetForegroundWindow($script:target) | Out-Null
Start-Sleep -Milliseconds 900
$r = New-Object PW+RECT
[PW]::GetWindowRect($script:target, [ref]$r) | Out-Null
$w = $r.Right - $r.Left; $hgt = $r.Bottom - $r.Top
if (-not $Out) { $Out = Join-Path (Split-Path $PSScriptRoot -Parent) ("capture-" + ($Title -replace '[^a-zA-Z0-9]', '-') + ".png") }
$bmp = New-Object System.Drawing.Bitmap $w, $hgt
$g = [System.Drawing.Graphics]::FromImage($bmp)
$dc = $g.GetHdc()
$ok = [PW]::PrintWindow($script:target, $dc, 2)
$g.ReleaseHdc($dc)
$g.Dispose()
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
"PrintWindow ok=$ok $Title -> $Out (${w}x${hgt})"
