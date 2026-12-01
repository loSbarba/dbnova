# Windows installer

Run `build-installer.ps1` (right-click → "Esegui con PowerShell", or
`powershell -ExecutionPolicy Bypass -File build-installer.ps1`). It:

1. builds the optimised program (`cargo build --release`);
2. packs it with Inno Setup 6 into `dist\Dbnova-Setup-<version>.exe`.

The installer:
- speaks Italian (English also available);
- installs for the current user without administrator rights (the person can pick "all users");
- adds Dbnova to the Start menu, optionally to the desktop, and registers an uninstaller
  ("App installate" in Windows Settings);
- keeps connections, scripts and the sample database (in `%APPDATA%\dbnova`) when uninstalling
  or updating. Installing a newer version over an older one updates it in place.

The program is a single file with no extra libraries to install. The installer is not
digitally signed, so on first run Windows SmartScreen may say "Windows ha protetto il PC":
click "Ulteriori informazioni" → "Esegui comunque".

The script is for trying the installer locally. Published versions are built by GitHub
Actions (see "Releasing a new version" below), with the same script and the same `dbnova.iss`.

## Third-party licences

The licence texts of every Rust library built into Dbnova live in
`assets/licenses/rust-crates.txt` and are embedded in the program (Aiuto > Informazioni >
Licenze di terze parti), together with `THIRD-PARTY.md` (the database logos). After adding or
updating a dependency, regenerate the file and commit it:

```powershell
powershell -ExecutionPolicy Bypass -File tools\third-party-licenses.ps1
```

(`pwsh tools/third-party-licenses.ps1` works the same on macOS and Linux.) It reads
`cargo metadata` for every system Dbnova is built for and copies each library's own LICENSE /
COPYING / NOTICE files, grouping identical texts; it does what `cargo about` does, without
installing it.

## Automatic updates

Give the friend the installer **once**. After that, the program checks `latest.json` at every start
(unless Preferenze > Generale > "Controlla gli aggiornamenti all'avvio" is off: then no request
at start) and from Aiuto → Cerca aggiornamenti; if the version there is newer it shows a banner
"Nuova versione disponibile" and "Aggiorna ora" downloads the installer (SHA-256 checked), runs it
silently, and the program reopens updated. The last page of the installer says that Dbnova looks
for updates on github.com and where to turn it off.

`MANIFEST_URL` in `src\update.rs` is
`https://github.com/loSbarba/dbnova/releases/latest/download/latest.json`: code, workflows and
releases (compiled files and `latest.json`) all live in the public `loSbarba/dbnova` (Apache-2.0).
The releases up to 0.8.3 were published only in `loSbarba/dbnova-releases`; 0.8.4 is published in
both (bridge below), then that repository is archived. Its `latest.json` stays at 0.8.4, which
already reads the new address, so copies updated late still get here.

For tests, the environment variable `DBNOVA_UPDATE_URL` overrides `MANIFEST_URL`.

## Releasing a new version

Everything is done by the workflow `.github/workflows/release.yml` (steps in
`.github/scripts/rilascio.sh`) when a `vX.Y.Z` tag is pushed:

1. move the entries of "Non rilasciato" in `CHANGELOG.md` to a new section
   `## [X.Y.Z] - YYYY-MM-DD`, change `version` in `Cargo.toml` and commit (the `/rilascio`
   command of Claude Code does all of this and the steps below, asking for confirmation);
2. create an **annotated** tag whose message is the update note (one short sentence for
   non-technical people), and push it:
   ```powershell
   git tag -a v0.9.0 -m "Cosa cambia, in una frase"
   git push origin main v0.9.0
   ```

The workflow then:
- checks that the tag equals `v<version>` of `Cargo.toml` and that it has a message (a plain
  tag, or an empty message, stops it with an error), and that `CHANGELOG.md` has a non-empty
  section `## [X.Y.Z]` (if not it stops before touching GitHub; a trial run uses a placeholder);
- stops if `loSbarba/dbnova` already has a **published** release with that tag; a **draft**
  left by an earlier run is reused;
- creates a draft release "Dbnova X.Y.Z" on `loSbarba/dbnova` (drafts are invisible to users and
  ignored by `releases/latest`), whose description is the tag message, the section of
  `CHANGELOG.md`, the installation instructions for the three systems and the links to the source
  code and to the [Code signing policy](CODE_SIGNING.md) (the update popup and `notes` in
  `latest.json` stay the tag message only);
- builds in parallel Windows (`windows-latest`, toolchain gnu with GCC from MSYS2 UCRT64,
  `build-installer.ps1` and Inno Setup), Linux (`build-linux.sh` in `rust:1-bullseye`) and macOS
  (`build-macos.sh`); each job uploads its files straight into the draft (no GitHub artifacts);
- when all three succeeded, downloads the files from the draft and writes `latest.json`
  (`version`, `url`, `sha256`, `notes` for Windows, plus `platforms`: `windows-x64`,
  `macos-arm64`, `macos-x64`, `linux-x64`, `linux-x64-deb`); it checks every key, that every url
  is a file of the release and that every sha256 matches both the downloaded file and the digest
  GitHub computed. Anything wrong stops it without publishing;
- uploads `latest.json` and publishes the release as "latest", then checks that
  `releases/latest/download/latest.json` is the new one.

Why gnu on the Windows runner: `rust-toolchain.toml` already pins it, and only with gnu does
`build.rs` put the icon and the version information into `dbnova.exe` (windres); with MSVC the
program would come out without them. MSYS2 UCRT64 is the same kind of GCC as WinLibs UCRT used
locally, and also compiles the C code of `ring` and of the bundled SQLite.

If a job fails the release stays a draft: fix the cause if needed and use **Re-run failed jobs**
on the run. If the code itself must change, delete the tag (`git tag -d vX.Y.Z` and
`git push origin :refs/tags/vX.Y.Z`), commit the fix and tag again: the draft is reused.

**Trial run** (no release): Actions > Rilascio > Run workflow (optionally with a note). It
builds everything and creates a draft "PROVA Dbnova X.Y.Z" with tag `vX.Y.Z-prova-<run>`,
`latest.json` included, and never publishes it. Delete it afterwards from GitHub or with
`gh release delete vX.Y.Z-prova-<run> --repo loSbarba/dbnova`.

**Compilation cache:** each build job uses `Swatinem/rust-cache` (Actions cache, 10 GB per
repository, separate from the artifact quota), with one key per system and toolchain. A missing
cache just means a full build; if a build fails after restoring a cache, it is retried once from
scratch. GitHub lets a tag run read only the caches of that tag and of `main`: a trial run
started on `main` (for example after updating dependencies) fills the cache the next release uses.

**Token:** the workflow uses its own `GITHUB_TOKEN`. The default permissions are read-only;
`contents: write` is given only to the jobs that create the release or upload to it (prepara,
windows, linux, macos, pubblica, specchio).

**Temporary bridge to `loSbarba/dbnova-releases`** (only for 0.8.4): when the repository variable
`MIRROR_REPO` is set (Settings > Secrets and variables > Actions > Variables, value
`loSbarba/dbnova-releases`), the job `specchio` runs after `pubblica`: it downloads the four files
and the description of the release just published and publishes the same release on that
repository, with a `latest.json` pointing to the files there (checked like the main one). Only
that step uses the secret `RELEASES_TOKEN` (token with "Contents: Read and write" on
`dbnova-releases` only). In a trial run the copy stays a draft "PROVA ..." there as well. If it
fails, the main release is already published: **Re-run failed jobs** repeats only the copy.
Afterwards: delete the variable `MIRROR_REPO` and the secret `RELEASES_TOKEN`, then archive
`dbnova-releases`. To remove the bridge from the code: the job `specchio` in `release.yml` and the
commands `scarica` and `specchio` in `rilascio.sh` (and their tests).

`build-installer.ps1` also writes a `dist\latest.json` with the files it finds in `dist\`: it is
only for local trials, the published one is made by the workflow.
