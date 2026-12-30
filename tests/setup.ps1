# Setup auf einem Wegwerf-Rechner prüfen: installieren, starten, darüber installieren, deinstallieren.
# Ändert Autostart und installierte Programme, darum nur auf GitHub.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = "Stop"
if (-not $env:GITHUB_ACTIONS) { throw "Nur für GitHub Actions" }

$env:SOULSCRAFT_SERVER = "http://127.0.0.1:9"
$folder = "$env:LOCALAPPDATA\Programs\World of Soulscraft Companion"
$exe = "$folder\WorldOfSoulscraft-Companion.exe"
$log = "$env:LOCALAPPDATA\SoulscraftApp\logs\app.log"
$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\World of Soulscraft Companion.lnk"
$kept = "$env:APPDATA\SoulscraftApp\settings.json", "$env:LOCALAPPDATA\SoulscraftApp\backups\probe.txt"

function Confirm-That($Fine, $What) { if (-not $Fine) { throw "FEHLER: $What" }; "OK   $What" }
function Invoke-Setup($File, $Options) {
    $p = Start-Process $File "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART $Options" -PassThru
    if (-not $p.WaitForExit(90000)) { throw "$File hängt" }
    Confirm-That ($p.ExitCode -eq 0) "$(Split-Path $File -Leaf) endet mit $($p.ExitCode)"
}
function Get-Autostart { (Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run").SoulscraftCompanion }
function Get-App { Get-Process WorldOfSoulscraft-Companion -ErrorAction SilentlyContinue }
function Start-App { Start-Process $exe "--tray"; Start-Sleep 5; Confirm-That (Get-App) "App läuft" }

Invoke-Setup $Setup "/TASKS=autostart"
Confirm-That ((Get-Item $exe).VersionInfo.ProductVersion -like "$Version*") "Version $Version installiert"
Confirm-That (Test-Path $link) "Eintrag im Startmenü"
Confirm-That ((Get-Autostart) -eq "`"$exe`" --tray") "Autostart eingetragen"
Start-App
Confirm-That ((Get-Content $log -Raw) -match "Start App $Version") "Protokoll geschrieben"
$kept | ForEach-Object { New-Item (Split-Path $_) -ItemType Directory -Force | Out-Null; if (-not (Test-Path $_)) { "{}" | Set-Content $_ } }

Invoke-Setup $Setup ""
Confirm-That (-not (Get-App)) "Update beendet die laufende App"
Confirm-That ((Get-Autostart) -eq "`"$exe`" --tray") "Autostart bleibt beim Update"

Start-App
$old = (Get-App).Id
Invoke-Setup $Setup "/update=1 /relaunch=--tray"
Start-Sleep 5
$new = Get-CimInstance Win32_Process -Filter "Name = 'WorldOfSoulscraft-Companion.exe'"
Confirm-That (@($new).Count -eq 1 -and $new.ProcessId -ne $old -and $new.CommandLine -like "*--tray*") "Update aus der App startet sie im Infobereich neu"
Invoke-Setup "$folder\unins000.exe" ""
for ($i = 0; $i -lt 30 -and (Test-Path $folder); $i++) { Start-Sleep 1 }
Confirm-That (-not (Test-Path $folder)) "Programmordner weg"
Confirm-That (-not (Get-App)) "App beendet"
Confirm-That (-not (Get-Autostart)) "Autostart weg"
Confirm-That (-not (Test-Path $link)) "Startmenü-Eintrag weg"
$kept | ForEach-Object { Confirm-That (Test-Path $_) "bleibt: $_" }
