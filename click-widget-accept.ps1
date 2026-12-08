param([string]$Button = 'accept')

Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class KB3 {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr h, StringBuilder sb, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
  public struct RECT { public int Left, Top, Right, Bottom; }
}
"@

$script:procId = (Get-Process wispr-local -ErrorAction Stop | Select-Object -First 1).Id
$script:widget = $null
$cb = {
    param($h, $l)
    $p = [uint32]0
    [KB3]::GetWindowThreadProcessId($h, [ref]$p) | Out-Null
    if ([int]$p -eq $script:procId) {
        $sb = New-Object System.Text.StringBuilder 256
        [KB3]::GetWindowText($h, $sb, 256) | Out-Null
        if ($sb.ToString() -eq "Wispr Local widget") {
            $r = New-Object KB3+RECT
            [KB3]::GetWindowRect($h, [ref]$r) | Out-Null
            $script:widget = $r
        }
    }
    return $true
}
[KB3]::EnumWindows($cb, [IntPtr]::Zero) | Out-Null

if (-not $script:widget) { "widget window not found"; exit 1 }
$r = $script:widget
$w = $r.Right - $r.Left
$h = $r.Bottom - $r.Top
"widget at $($r.Left),$($r.Top) ${w}x${h}"
if ($w -lt 340) { "widget is not in review mode"; exit 1 }

# Button center: accept = inner right - 16, discard = 44px left of that
$x = $r.Left + ($w - 32) - $(if ($Button -eq "discard") { 44 } else { 0 })
$y = $r.Top + ($h - 32)
"clicking $Button at $x,$y"
[KB3]::SetCursorPos($x, $y) | Out-Null
Start-Sleep -Milliseconds 300
[KB3]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)
[KB3]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
