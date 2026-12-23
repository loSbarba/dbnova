# Builds the release program and the Windows installer (dist\Dbnova-Setup-<version>.exe).
# Needs: Rust (rustup), the WinLibs GCC tools and Inno Setup 6.
param(
    # Folder URL where you upload the files, WITHOUT trailing slash, e.g.
    # https://github.com/USER/REPO/releases/latest/download   (GitHub Releases)
    [string]$BaseUrl = "https://github.com/loSbarba/dbnova/releases/latest/download",
    [string]$Notes = "",
    # the same sentence in English ("notes_en"); without it the program shows $Notes in English too
    [string]$NotesEn = ""
)
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

# The GNU toolchain needs a MinGW gcc: WINLIBS_BIN if set, else WinLibs installed by winget,
# else whatever gcc is on the PATH. Nothing here is specific to one computer.
$winlibs = $env:WINLIBS_BIN
if (-not $winlibs) {
    $winlibs = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages" -Directory -Filter "BrechtSanders.WinLibs*" -ErrorAction SilentlyContinue |
        ForEach-Object { Join-Path $_.FullName "mingw64\bin" } | Where-Object { Test-Path (Join-Path $_ "gcc.exe") } | Select-Object -First 1
}
if (-not $winlibs) {
    $gcc = Get-Command gcc.exe -ErrorAction SilentlyContinue
    if ($gcc) { $winlibs = Split-Path $gcc.Source }
}
if (-not $winlibs) { throw "gcc (MinGW) non trovato: installa WinLibs (winget install BrechtSanders.WinLibs.POSIX.UCRT) o imposta WINLIBS_BIN" }
$env:Path = "$env:USERPROFILE\.cargo\bin;$winlibs;$env:Path"
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = Join-Path $winlibs "gcc.exe"
$env:CC_x86_64_pc_windows_gnu = Join-Path $winlibs "gcc.exe"
$env:AR_x86_64_pc_windows_gnu = Join-Path $winlibs "ar.exe"
$env:WINDRES = Join-Path $winlibs "windres.exe"

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
Write-Host "Building Dbnova $version (release)..."
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

$iscc = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 not found (winget install JRSoftware.InnoSetup)" }

& $iscc "/DAppVersion=$version" "installer\dbnova.iss"
if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }
Write-Host "Installer ready: $(Resolve-Path "dist\Dbnova-Setup-$version.exe")"

# latest.json: what the installed programs download to learn that a new version exists.
# The first-level version/url/sha256/notes are for Windows and must stay (copies already
# installed read only those). "platforms" adds every system whose file is in dist\:
#   Dbnova-<version>-macos.dmg            (universal: Apple Silicon and Intel)
#   Dbnova-<version>-macos-arm64.dmg / Dbnova-<version>-macos-x64.dmg   (separate, if built so)
#   Dbnova-<version>-linux-x86_64.tar.gz  (linux-x64)
#   dbnova_<version>_amd64.deb            (linux-x64-deb: the copies installed from the .deb)
# Put the macOS / Linux files built elsewhere into dist\ before running this, or run it again.
$setup = "dist\Dbnova-Setup-$version.exe"
$hash = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower()
$base = if ($BaseUrl) { $BaseUrl } else { "https://CHANGE-ME" }
$url = "$base/Dbnova-Setup-$version.exe"
$platforms = [ordered]@{ "windows-x64" = [ordered]@{ url = $url; sha256 = $hash } }
function Add-Platform([string]$key, [string]$file) {
    $p = Join-Path "dist" $file
    if (Test-Path $p) {
        $platforms[$key] = [ordered]@{ url = "$base/$file"; sha256 = (Get-FileHash $p -Algorithm SHA256).Hash.ToLower() }
    }
}
Add-Platform "macos-arm64" "Dbnova-$version-macos.dmg"
Add-Platform "macos-x64" "Dbnova-$version-macos.dmg"
Add-Platform "macos-arm64" "Dbnova-$version-macos-arm64.dmg"
Add-Platform "macos-x64" "Dbnova-$version-macos-x64.dmg"
Add-Platform "linux-x64" "Dbnova-$version-linux-x86_64.tar.gz"
Add-Platform "linux-x64-deb" "dbnova_${version}_amd64.deb"
$latest = [ordered]@{ version = $version; url = $url; sha256 = $hash; notes = $Notes }
if ($NotesEn) { $latest["notes_en"] = $NotesEn }
$latest["platforms"] = $platforms
$json = $latest | ConvertTo-Json -Depth 5
[System.IO.File]::WriteAllText((Join-Path (Resolve-Path dist) "latest.json"), $json, (New-Object System.Text.UTF8Encoding($false)))
Write-Host "latest.json: sistemi inclusi = $($platforms.Keys -join ', ')"
Write-Host "Upload these files: dist\Dbnova-Setup-$version.exe, dist\latest.json (and the macOS / Linux files listed in it)"
