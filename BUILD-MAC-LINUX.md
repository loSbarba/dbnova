# Dbnova per macOS e Linux

Il codice è lo stesso per i tre sistemi. Le parti solo Windows (risorse e icona .ico,
installer, aggiornamento automatico con `curl.exe`, grafica DX12) sono dietro
`#[cfg(target_os = "windows")]` e non vengono compilate altrove.

## Toolchain Rust

`rust-toolchain.toml` fissa la toolchain Windows (`stable-x86_64-pc-windows-gnu`). Su macOS e
Linux va sostituita con quella normale impostando la variabile d'ambiente
`RUSTUP_TOOLCHAIN=stable` (gli script `build-macos.sh` e `build-linux.sh` lo fanno già;
il workflow di rilascio la mette nell'`env` dei job macOS e Linux).

## Linux

Pacchetti per compilare (Ubuntu/Debian):

    sudo apt-get install -y build-essential perl pkg-config libfontconfig1-dev

- OpenSSL non serve installarlo: viene compilato dentro il programma (feature `vendored`,
  solo su Linux), così il programma gira sia con OpenSSL 1.1 sia con OpenSSL 3.
- Finestra, tastiera, X11 e Wayland si caricano mentre il programma gira: per compilare non
  servono i loro pacchetti `-dev`.
- I dialoghi "Apri/Salva file" usano il portale del desktop (xdg-desktop-portal), senza GTK.

Poi `bash build-linux.sh`, oppure dal PC Windows `.\build-linux.ps1` (con Docker Desktop
acceso). In `dist/`:

- `Dbnova-<versione>-linux-x86_64.tar.gz`: per qualsiasi distribuzione (Ubuntu 20.04+,
  Debian 11+, Fedora, Mint…); si scompatta e si lancia `./install.sh`.
- `dbnova_<versione>_amd64.deb`: per Debian / Ubuntu / Mint; installa da solo le librerie che
  servono per farlo girare (OpenGL/EGL, xkbcommon, fontconfig, xdg-utils…).

## macOS (Apple Silicon e Intel)

Va compilato su un Mac (o su un runner macOS): servono gli strumenti Xcode
(`xcode-select --install`) e Rust. `bash build-macos.sh` crea in `dist/`
`Dbnova-<versione>-macos.dmg`, un solo programma per entrambi i processori (macOS 10.13+).

**Icona:** build.rs disegna `installer/app.png` (1024 px) quando il target non è Windows;
`build-macos.sh` ne ricava `Dbnova.icns` con `sips` e `iconutil` (strumenti di macOS).
Linux usa direttamente il PNG.

Il programma nel `.dmg` non è firmato da Apple: la prima volta va autorizzato.

- macOS 15 e successivi: si apre Dbnova una volta e si chiude l'avviso; poi in Impostazioni di
  Sistema > Privacy e sicurezza, in fondo, **Apri comunque**. Il pulsante compare solo dopo aver
  provato ad aprire l'app e resta per circa un'ora.
- macOS 14 e precedenti: tasto destro > **Apri**.
- In alternativa, con qualsiasi versione: `xattr -dr com.apple.quarantine /Applications/Dbnova.app`.

Con un certificato sviluppatore: `SIGN_ID="Developer ID Application: …" bash build-macos.sh`.

## Aggiornamenti

Tutti i sistemi controllano `latest.json` all'avvio. Windows scarica e installa da solo.
macOS e Linux mostrano "Scarica", che apre nel browser il file del proprio sistema preso da
`platforms` (`macos-arm64`, `macos-x64`, `linux-x64`). Se manca, apre la pagina delle versioni.

Su Linux le copie installate dal pacchetto `.deb` (programma sotto `/usr`, oppure pacchetto
`dbnova` presente in dpkg) scaricano `linux-x64-deb` e la finestra mostra il comando
`sudo apt install ./dbnova_<versione>_amd64.deb` con il pulsante "Copia comando". Se la chiave
manca usano `linux-x64` (il `.tar.gz`), come le copie installate con `install.sh`.

## Rilascio (GitHub Actions)

Le versioni pubblicate le compila il workflow `.github/workflows/release.yml` al push di un tag
annotato `vX.Y.Z` (il messaggio del tag sono le note): Windows, macOS e Linux in parallelo,
ognuno carica i suoi file in una release draft su `loSbarba/dbnova`; quando tutti e
tre sono riusciti il workflow crea e verifica `latest.json` con tutte le chiavi di `platforms`
e pubblica la release. La procedura completa, la modalità di prova e la cache di compilazione
sono in `INSTALLER.md` ("Releasing a new version").

Sul runner macOS `build-macos.sh` lascia la cartella di compilazione (`target/macos`) perché la
cache del workflow la salvi; la cancella solo se restano meno di 10 GB liberi.

In locale `build-installer.ps1` aggiunge a `platforms` i file che trova in `dist\` con questi
nomi: `Dbnova-<versione>-macos.dmg` (oppure `-macos-arm64.dmg` / `-macos-x64.dmg`),
`Dbnova-<versione>-linux-x86_64.tar.gz` e `dbnova_<versione>_amd64.deb`. Serve solo per le prove:
il `latest.json` pubblicato lo genera il workflow.
