param([int]$HoldMs = 2000)

Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class KB {
  [DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr h, StringBuilder sb, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  public struct RECT { public int Left, Top, Right, Bottom; }
}
"@

$script:procId = (Get-Process wispr-local -ErrorAction Stop | Select-Object -First 1).Id
$script:target = [IntPtr]::Zero
$cb = {
    param($h, $l)
    $p = [uint32]0
    [KB]::GetWindowThreadProcessId($h, [ref]$p) | Out-Null
    if ([int]$p -eq $script:procId) {
        $sb = New-Object System.Text.StringBuilder 256
        [KB]::GetWindowText($h, $sb, 256) | Out-Null
        $r = New-Object KB+RECT
        [KB]::GetWindowRect($h, [ref]$r) | Out-Null
        $w = $r.Right - $r.Left
        $ht = $r.Bottom - $r.Top
        if ($sb.ToString() -eq "Wispr Local" -and $w -gt 200 -and $ht -gt 200) {
            $script:target = $h
        }
    }
    return $true
}
[KB]::EnumWindows($cb, [IntPtr]::Zero) | Out-Null

"dashboard hwnd: $($script:target)"
if ($script:target -ne [IntPtr]::Zero) {
    [KB]::SetForegroundWindow($script:target) | Out-Null
    Start-Sleep -Milliseconds 600
}
"foreground now: $([KB]::GetForegroundWindow())"

# Hold Ctrl+Alt+Space
[KB]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero)
[KB]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero)
[KB]::keybd_event(0x20, 0, 0, [UIntPtr]::Zero)
Start-Sleep -Milliseconds $HoldMs
[KB]::keybd_event(0x20, 0, 2, [UIntPtr]::Zero)
[KB]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
[KB]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero)
"chord sent"
