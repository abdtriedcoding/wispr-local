param([int]$HoldMs = 9000)

Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class KB2 {
  [DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr h, StringBuilder sb, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  public struct RECT { public int Left, Top, Right, Bottom; }
}
"@

$script:procId = (Get-Process wispr-local -ErrorAction Stop | Select-Object -First 1).Id
$script:target = [IntPtr]::Zero
$cb = {
    param($h, $l)
    $p = [uint32]0
    [KB2]::GetWindowThreadProcessId($h, [ref]$p) | Out-Null
    if ([int]$p -eq $script:procId) {
        $sb = New-Object System.Text.StringBuilder 256
        [KB2]::GetWindowText($h, $sb, 256) | Out-Null
        $r = New-Object KB2+RECT
        [KB2]::GetWindowRect($h, [ref]$r) | Out-Null
        if ($sb.ToString() -eq "Wispr Local" -and ($r.Right - $r.Left) -gt 200) {
            $script:target = $h
        }
    }
    return $true
}
[KB2]::EnumWindows($cb, [IntPtr]::Zero) | Out-Null
if ($script:target -ne [IntPtr]::Zero) {
    [KB2]::SetForegroundWindow($script:target) | Out-Null
    Start-Sleep -Milliseconds 400
}

$player = New-Object System.Media.SoundPlayer "C:\Users\abdullah\Projects\wispr-local\test.wav"
# Hold Ctrl+G while the sample plays through the speakers.
[KB2]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero)
[KB2]::keybd_event(0x58, 0, 0, [UIntPtr]::Zero)
$player.Play()
Start-Sleep -Milliseconds $HoldMs
[KB2]::keybd_event(0x58, 0, 2, [UIntPtr]::Zero)
[KB2]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero)
"chord released"
