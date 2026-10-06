# Phase 6 verify — widget window evidence (overlay.session seeded with mode=Widget).
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
$ErrorActionPreference = "Stop"
$dir = Split-Path -Parent $MyInvocation.MyCommand.Path

function Shot-Desktop([string]$name) {
  Start-Sleep -Milliseconds 800
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.X, $b.Y, 0, 0, $bmp.Size)
  $bmp.Save("$dir\$name", [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose()
  Write-Host "SHOT $name"
}

Start-Process -FilePath "D:\DEV\acc0mplish\Calendar\target\release\calendar.exe"
Start-Sleep -Seconds 10
Shot-Desktop "phase6_widget_boot.png"
# 창 목록 기록 — 위젯 프레임리스 창 존재 증거
Get-Process calendar -ErrorAction SilentlyContinue | ForEach-Object {
  Write-Host "PROC $($_.Id) title=$($_.MainWindowTitle)"
}
Stop-Process -Name calendar -Force -ErrorAction SilentlyContinue
Write-Host "DONE"
