# Turns the prepared logo pages (made by fetch.js) into 128 px PNGs in assets\logos, with Chrome or
# Edge in headless mode (transparent background, aspect ratio kept). Windows only: it's a tool for
# updating the logos, not part of the program.
#   node tools\logos\fetch.js <app> <work> <simple-icons data.json>
#   powershell -File tools\logos\render.ps1 -Work <work>
#   node tools\logos\third-party.js <work>\logos.json THIRD-PARTY.md <devicon LICENSE>
param([Parameter(Mandatory)] [string]$Work)
$ErrorActionPreference = "Stop"
$app = Split-Path (Split-Path $PSScriptRoot)
$dest = Join-Path $app "assets\logos"
$browser = @("$env:ProgramFiles\Google\Chrome\Application\chrome.exe", "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $browser) { throw "Serve Chrome o Edge" }
$profileDir = Join-Path $Work "browser-profile"
Get-ChildItem (Join-Path $Work "render") -Filter *.html | ForEach-Object {
    $png = Join-Path $dest "$($_.BaseName).png"
    & $browser --headless=new --disable-gpu --hide-scrollbars --no-first-run --user-data-dir="$profileDir" `
        --default-background-color=00000000 --window-size=128,128 --screenshot="$png" "file:///$($_.FullName -replace '\\','/')" 2>&1 | Out-Null
    Write-Host "$($_.BaseName).png"
}
