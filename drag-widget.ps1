param([int]$X = 700, [int]$Y = 400)

Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class KB4 {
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
    [KB4]::GetWindowThreadProcessId($h, [ref]$p) | Out-Null
    if ([int]$p -eq $script:procId) {
        $sb = New-Object System.Text.StringBuilder 256
        [KB4]::GetWindowText($h, $sb, 256) | Out-Null
        if ($sb.ToString() -eq "Wispr Local widget") {
            $r = New-Object KB4+RECT
            [KB4]::GetWindowRect($h, [ref]$r) | Out-Null
            $script:widget = $r
        }
    }
    return $true
}
[KB4]::EnumWindows($cb, [IntPtr]::Zero) | Out-Null
if (-not $script:widget) { "widget window not found"; exit 1 }

$r = $script:widget
$startX = [int](($r.Left + $r.Right) / 2)
$startY = [int](($r.Top + $r.Bottom) / 2)
"dragging from $startX,$startY to $X,$Y"
[KB4]::SetCursorPos($startX, $startY) | Out-Null
Start-Sleep -Milliseconds 250
[KB4]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)
for ($i = 1; $i -le 24; $i++) {
    $nx = [int]($startX + ($X - $startX) * $i / 24)
    $ny = [int]($startY + ($Y - $startY) * $i / 24)
    [KB4]::SetCursorPos($nx, $ny) | Out-Null
    Start-Sleep -Milliseconds 120
}
[KB4]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
"drag complete"
