# Phase 5 final gate v3 — click webview center first (document focus), then keys.
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Win {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, UIntPtr e);
  public struct RECT { public int Left, Top, Right, Bottom; }
}
"@
[Win]::SetProcessDPIAware() | Out-Null
$ErrorActionPreference = "Stop"
$dir = Split-Path -Parent $MyInvocation.MyCommand.Path

function Shot-Window([string]$name, [IntPtr]$h) {
  Start-Sleep -Milliseconds 700
  $r = New-Object Win+RECT
  [Win]::GetWindowRect($h, [ref]$r) | Out-Null
  $w = $r.Right - $r.Left; $ht = $r.Bottom - $r.Top
  $bmp = New-Object System.Drawing.Bitmap $w, $ht
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($r.Left, $r.Top, 0, 0, (New-Object System.Drawing.Size($w, $ht)))
  $bmp.Save("$dir\$name", [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose()
  Write-Host "SHOT $name"
}
function Click-Center([IntPtr]$h) {
  $r = New-Object Win+RECT
  [Win]::GetWindowRect($h, [ref]$r) | Out-Null
  $x = [int](($r.Left + $r.Right) / 2); $y = [int](($r.Top + $r.Bottom) / 2)
  [Win]::SetCursorPos($x, $y) | Out-Null
  Start-Sleep -Milliseconds 150
  [Win]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)  # LEFTDOWN
  [Win]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)  # LEFTUP
  Start-Sleep -Milliseconds 400
}

$exe = "D:\DEV\acc0mplish\Calendar\target\release\calendar.exe"
Start-Process -FilePath $exe
Start-Sleep -Seconds 10
$proc = Get-Process calendar -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if (-not $proc) { Write-Host "FAIL: no window"; exit 1 }
$h = $proc.MainWindowHandle
[Win]::ShowWindow($h, 3) | Out-Null
[Win]::SetForegroundWindow($h) | Out-Null
Start-Sleep -Seconds 2
function Click-At([IntPtr]$h, [double]$fx, [double]$fy) {
  $r = New-Object Win+RECT
  [Win]::GetWindowRect($h, [ref]$r) | Out-Null
  $x = [int]($r.Left + ($r.Right - $r.Left) * $fx)
  $y = [int]($r.Top + ($r.Bottom - $r.Top) * $fy)
  [Win]::SetCursorPos($x, $y) | Out-Null
  Start-Sleep -Milliseconds 150
  [Win]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
  [Win]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
  Start-Sleep -Milliseconds 600
}
# Topbar 탭(월/주/일) 좌표 클릭 — SendKeys는 한글 IME 조합으로 뷰 전환이 불안정
[Win]::SetForegroundWindow($h) | Out-Null
Start-Sleep -Milliseconds 400
Shot-Window "phase5_boot_month.png" $h
Click-At $h 0.015 0.095      # 사이드바 주 버튼
[Win]::SetForegroundWindow($h) | Out-Null
Start-Sleep -Milliseconds 300
Shot-Window "phase5_week_timegrid.png" $h
Click-At $h 0.015 0.143      # 사이드바 일 버튼
[Win]::SetForegroundWindow($h) | Out-Null
Start-Sleep -Milliseconds 300
Shot-Window "phase5_day_sbs.png" $h
Stop-Process -Name calendar -Force -ErrorAction SilentlyContinue
Write-Host "DONE"
