# Writes assets/licenses/rust-crates.txt: the licence texts of every Rust library built into
# Dbnova (all systems: Windows, macOS, Linux), as their MIT / Apache-2.0 / BSD licences ask for
# binary distributions. The app shows the file in Aiuto > Informazioni > Licenze di terze parti.
#
# Run it after adding or updating a dependency (from the app folder):
#   powershell -ExecutionPolicy Bypass -File tools\third-party-licenses.ps1
# (pwsh works too, also on macOS and Linux). It needs only cargo; nothing is downloaded beyond
# what `cargo metadata` fetches for the build anyway.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

$meta = cargo metadata --format-version 1 --locked | ConvertFrom-Json
$root = $meta.resolve.root
$nodes = @{}
foreach ($n in $meta.resolve.nodes) { $nodes[$n.id] = $n }
$pkgs = @{}
foreach ($p in $meta.packages) { $pkgs[$p.id] = $p }

# every library reachable from Dbnova through normal and build dependencies (not dev-only)
$seen = @{}
$todo = New-Object System.Collections.Generic.Queue[string]
$todo.Enqueue($root)
while ($todo.Count -gt 0) {
    $id = $todo.Dequeue()
    if ($seen.ContainsKey($id)) { continue }
    $seen[$id] = $true
    foreach ($d in $nodes[$id].deps) {
        # kind is null for normal dependencies, "build" or "dev" otherwise
        $all = @($d.dep_kinds)
        $notDev = @($all | Where-Object { $_.kind -ne 'dev' })
        if ($all.Count -eq 0 -or $notDev.Count -gt 0) { $todo.Enqueue($d.pkg) }
    }
}
$seen.Remove($root)

$sections = [ordered]@{}   # licence text -> list of "name version (licence)"
$missing = New-Object System.Collections.Generic.List[string]
foreach ($id in ($seen.Keys | Sort-Object { $pkgs[$_].name })) {
    $p = $pkgs[$id]
    $dir = Split-Path $p.manifest_path -Parent
    $label = "$($p.name) $($p.version) ($($p.license))"
    $files = @(Get-ChildItem -Path $dir -File -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|NOTICE|UNLICENSE|COPYRIGHT)' } | Sort-Object Name)
    if ($p.license_file) {
        $lf = Join-Path $dir $p.license_file
        if (Test-Path $lf) { $files += Get-Item $lf }
    }
    if ($files.Count -eq 0) {
        $missing.Add($label)
        continue
    }
    $text = ($files | Select-Object -Unique FullName | ForEach-Object { [IO.File]::ReadAllText($_.FullName).Trim() }) -join "`n`n----------------------------------------`n`n"
    $text = $text -replace "`r`n", "`n"
    if (-not $sections.Contains($text)) { $sections[$text] = New-Object System.Collections.Generic.List[string] }
    $sections[$text].Add($label)
}

$out = New-Object System.Text.StringBuilder
[void]$out.Append("Licenze delle librerie Rust incluse in Dbnova (generato da tools/third-party-licenses.ps1).`n")
[void]$out.Append("Ogni sezione elenca le librerie che hanno lo stesso testo di licenza.`n`n")
foreach ($text in $sections.Keys) {
    $names = $sections[$text] -join ', '
    [void]$out.Append("=== $names ===`n$text`n`n")
}
if ($missing.Count -gt 0) {
    $mit = "Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the `"Software`"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions: The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software. THE SOFTWARE IS PROVIDED `"AS IS`", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED."
    [void]$out.Append("=== $($missing -join ', ') ===`nQueste librerie non includono un file di licenza nel pacchetto: valgono i testi standard delle licenze indicate tra parentesi (SPDX). Testo MIT:`n$mit`nApache-2.0: https://www.apache.org/licenses/LICENSE-2.0`n`n")
}
$target = Join-Path (Get-Location) 'assets\licenses\rust-crates.txt'
New-Item -ItemType Directory -Force (Split-Path $target -Parent) | Out-Null
[IO.File]::WriteAllText($target, $out.ToString(), (New-Object System.Text.UTF8Encoding($false)))
Write-Host "Scritto $target : $($seen.Count) librerie, $($sections.Count) testi diversi, $($missing.Count) senza file di licenza"
