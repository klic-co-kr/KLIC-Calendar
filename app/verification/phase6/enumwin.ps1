Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class EW {
  public delegate bool EnumProc(IntPtr hWnd, IntPtr lParam);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lParam);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT r);
  [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr hWnd, StringBuilder sb, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
  public struct RECT { public int Left, Top, Right, Bottom; }
}
"@
$target = (Get-Process calendar).Id
$cb = [EW+EnumProc]{ param($h, $l)
  $pid2 = 0
  [EW]::GetWindowThreadProcessId($h, [ref]$pid2) | Out-Null
  if ($pid2 -eq $target -and [EW]::IsWindowVisible($h)) {
    $r = New-Object EW+RECT
    [EW]::GetWindowRect($h, [ref]$r) | Out-Null
    $sb = New-Object System.Text.StringBuilder 256
    [EW]::GetWindowText($h, $sb, 256) | Out-Null
    Write-Host ("HWND {0} rect=({1},{2})-({3},{4}) size={5}x{6} title='{7}'" -f $h, $r.Left, $r.Top, $r.Right, $r.Bottom, ($r.Right-$r.Left), ($r.Bottom-$r.Top), $sb.ToString())
  }
  return $true
}
[EW]::EnumWindows($cb, [IntPtr]::Zero) | Out-Null
Write-Host "ENUM-DONE target=$target"
