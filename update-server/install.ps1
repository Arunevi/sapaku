# Pemasang Sapaku untuk Windows, tanpa peringatan SmartScreen.
# Pakai (PowerShell): irm https://sapaku.temuhati.site/update/install.ps1 | iex
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$base = 'https://sapaku.temuhati.site/update'

Write-Host '-> Mencari versi terbaru Sapaku...'
$latest = Invoke-RestMethod "$base/latest.json"
$url = $null
foreach ($p in $latest.platforms.PSObject.Properties) {
  if ($p.Name -like 'windows-x86_64*' -and $p.Value.url -like '*.exe') { $url = $p.Value.url; break }
}
if (-not $url) { throw 'Tidak menemukan installer Windows di server update.' }

$exe = Join-Path $env:TEMP "Sapaku-$($latest.version)-setup.exe"
Write-Host "-> Mengunduh Sapaku $($latest.version)..."
Invoke-WebRequest $url -OutFile $exe -UseBasicParsing
Unblock-File $exe
Get-Process Sapaku -ErrorAction SilentlyContinue | Stop-Process -Force
Write-Host '-> Memasang (setujui jendela izin Windows bila muncul)...'
Start-Process $exe -ArgumentList '/P', '/R' -Wait
Remove-Item $exe -ErrorAction SilentlyContinue
Write-Host "OK Sapaku $($latest.version) terpasang."
