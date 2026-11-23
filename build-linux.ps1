# Builds the Linux version from Windows, inside Docker (Docker Desktop must be running).
# Result in dist\: Dbnova-<version>-linux-x86_64.tar.gz and dbnova_<version>_amd64.deb.
# Runs build-linux.sh in a Debian 11 container, so the program also works on older
# distributions (glibc 2.31+: Ubuntu 20.04+, Debian 11+, Fedora 32+, Mint 20+).
# Docker writes progress on stderr: errors are judged by exit codes, not by that output.
$ErrorActionPreference = "Continue"
Set-Location $PSScriptRoot
docker version --format "{{.Server.Version}}" *> $null
if ($LASTEXITCODE -ne 0) { throw "Docker non risponde: avvia Docker Desktop e riprova" }
$image = "rust:1-bullseye"
$cache = "dbnova-cargo-cache"   # Docker volume: downloaded crates are kept between builds
docker volume create $cache | Out-Null
$app = (Resolve-Path .).Path
docker run --rm `
    -v "${app}:/src" `
    -v "${cache}:/usr/local/cargo/registry" `
    -w /src `
    -e RUSTUP_TOOLCHAIN=stable `
    -e CARGO_TARGET_DIR=/src/target/linux `
    $image `
    bash -c "apt-get update -qq && apt-get install -y -qq pkg-config perl libfontconfig1-dev >/dev/null && sed -i 's/\r$//' build-linux.sh && bash build-linux.sh"
if ($LASTEXITCODE -ne 0) { throw "Linux build failed" }
Get-ChildItem dist -Filter "*linux*" | Select-Object Name, Length
Get-ChildItem dist -Filter "*.deb" | Select-Object Name, Length
