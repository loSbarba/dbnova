# Dbnova

[Italiano](README.md) · **English**

**One client for all your databases, SQL and NoSQL.**

Dbnova is a desktop database client, designed as a modern, lightweight alternative to DBeaver, with native support for MongoDB too. The layout of its interface (menus, connection tree, connection wizard) is inspired by DBeaver Community. It is written in Rust with [egui](https://github.com/emilk/egui) and is a single program, with no Java and no libraries to install. It runs on Windows, macOS (Intel and Apple Silicon) and Linux.

## Preview

![Main window](docs/screenshots/en/schermata-principale.png)

![Data grid](docs/screenshots/en/dati-tabella.png)

![Table diagram](docs/screenshots/en/diagramma.png)

![Multiple selection](docs/screenshots/en/selezione-multipla.png)

## Features

- **Connections**:
  - folders and environments (PROD, STAGING, TEST) with a label and a color;
  - read-only mode and confirmations for risky statements (UPDATE/DELETE without WHERE, DROP, TRUNCATE);
  - passwords encrypted in the system's store;
  - SSH tunnel;
  - automatic reconnection.
- **SQL and MongoDB editor**:
  - syntax highlighting and autocompletion;
  - snippets with placeholders (abbreviation + Tab);
  - formatting (Ctrl+Shift+F);
  - query cancellation and time limit.
- **Data**:
  - editable grid (add, edit and delete rows);
  - List / JSON / Table views for MongoDB documents;
  - CSV import and export.
- **Structure**:
  - create and edit tables, columns, indexes, foreign keys, views, schemas, databases and collections;
  - SQL preview before every change;
  - table diagram.
- **Productivity**:
  - command palette (Ctrl+P);
  - searchable query history (Ctrl+Shift+H);
  - tabs restored at startup.
- **Connection import and export**:
  - `.dbnova` files, optionally protected by a password;
  - import from DBeaver (`data-sources.json`).
- **More**:
  - interface in English and Italian (Preferences > General);
  - light, dark or automatic theme;
  - automatic updates;
  - Help > Copy diagnostics to report problems without exposing sensitive data.

On macOS the shortcuts use Cmd instead of Ctrl.

## Supported databases

| Database | Versions tested on real servers |
|---|---|
| PostgreSQL and compatible | 9.6, 17 |
| MySQL | 5.7, 8.4 |
| MariaDB | 10.3, 10.5 |
| SQL Server | 2017, 2022 |
| SQLite | built into the program |
| MongoDB | from 3.2 to 9.0. Versions before 4.4 use an internal protocol client; 2.6 and 3.0 are implemented but not tested |

The details of how it behaves (defaults, protocols, trade-offs) are in [MECHANICS.md](MECHANICS.md) (in Italian).

## Installation

Published versions can be downloaded from the **[releases of loSbarba/dbnova](https://github.com/loSbarba/dbnova/releases/latest)**. Versions up to 0.8.4 are also in `loSbarba/dbnova-releases`, which is no longer updated.

- **Windows:** `Dbnova-Setup-<version>.exe`. It installs for the current user, without administrator rights. The installer is not signed: if SmartScreen warns you, choose "More info" → "Run anyway".
- **macOS:** `Dbnova-<version>-macos.dmg`, one program for both Intel and Apple Silicon. It is not signed by Apple: the first time you have to allow it.
  - macOS 15 and later: open Dbnova once and close the warning; then go to System Settings > Privacy & Security, scroll to the bottom and choose **Open Anyway**. The button appears only after you have tried to open the app, and stays for about an hour;
  - macOS 14 and earlier: right-click Dbnova > **Open**;
  - alternatively, on any version, from the Terminal: `xattr -dr com.apple.quarantine /Applications/Dbnova.app`.
- **Linux (x86_64):**
  - Debian, Ubuntu, Mint: `sudo apt install ./dbnova_<version>_amd64.deb`;
  - other distributions: unpack `Dbnova-<version>-linux-x86_64.tar.gz` and run `./install.sh`;
  - glibc 2.31 or later is required.

On a new installation the interface follows the system's language: Italian if the system is in Italian, English in all other cases. You can change it in Preferences > General.

After the first installation Dbnova checks for updates at every start (you can turn this off in Preferences > General > "Check for updates at startup") and from Help > Check for updates:

- on Windows it updates itself;
- on macOS and Linux it opens the download of the right file.

## Data and privacy

- Settings, connections, session, snippets, history and log are kept in the app's data folder:
  - Windows: `%APPDATA%\dbnova`;
  - macOS: `~/Library/Application Support/dbnova`;
  - Linux: `~/.config/dbnova`.
  The `DBNOVA_DATA_DIR` variable uses another folder. The log (`dbnova.log`, in Italian) opens from Help > Open log folder.
- Passwords are encrypted:
  - Windows: Credential Manager;
  - macOS: Keychain;
  - Linux: encrypted file.
  They are never in plain text in the configuration files.
- The text of the tabs and the query history are saved in plain text. Passwords in statements such as `CREATE USER … IDENTIFIED BY` are replaced with `***`. Both features can be turned off in Preferences.
- Apart from the databases you configure, Dbnova connects to the Internet only to check for and download updates from github.com. The check at startup can be turned off in Preferences > General; the details are in the [Code signing policy](CODE_SIGNING.en.md#privacy).

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

What is signed, who approves the signatures and which data leaves your computer: [Code signing policy](CODE_SIGNING.en.md). The application to SignPath has not been submitted yet: for now the Windows installer is not signed.

## Development

The code comments are in English; the commit messages, the changelog and the guide for contributors ([CLAUDE.md](CLAUDE.md)) are in Italian.

### Requirements

- **Rust:** the toolchain is pinned in [`rust-toolchain.toml`](rust-toolchain.toml).
  - Windows: `stable-x86_64-pc-windows-gnu` with GCC (WinLibs, configured in `.cargo/`, which is not versioned).
  - macOS and Linux: use the normal toolchain by setting `RUSTUP_TOOLCHAIN=stable`.
- **Windows:** [Inno Setup 6](https://jrsoftware.org/isinfo.php) for the installer.
- **Linux:** `build-essential perl pkg-config libfontconfig1-dev`. OpenSSL is compiled into the program.
- **macOS:** Xcode tools (`xcode-select --install`).

### Commands

```powershell
cargo build --release          # build
cargo test                     # tests (those with #[ignore] need real servers)
target\release\dbnova.exe      # run
```

Useful options:

- `--screenshot <file.png>`: saves a screenshot and closes;
- `--demo <name>`: opens a sample situation, for trials and screenshots;
- `--lang it|en|pseudo`: the language of this run only, without saving it (`pseudo` puts every translatable text between ⟦ ⟧);
- `--size <width>x<height>`: initial size of the window (e.g. `900x560`, the minimum);
- `DBNOVA_UPDATE_URL=<url>`: another update manifest (for trials that don't touch the published release);
- `WGPU_BACKEND=dx12|gl|vulkan`: forces the graphics backend. On Windows the default is DX12 with OpenGL as a fallback; Vulkan is excluded because of a crash in some Intel drivers.

Installer and packages built locally, for trials:

```powershell
powershell -ExecutionPolicy Bypass -File .\build-installer.ps1 -Notes "prova" -NotesEn "trial"   # Windows → dist\
.\build-linux.ps1                                                                                # Linux, with Docker
```

```bash
bash build-macos.sh    # macOS, on a Mac
```

After adding or updating dependencies, regenerate the third-party licenses:

```powershell
powershell -ExecutionPolicy Bypass -File tools\third-party-licenses.ps1
```

### Code structure

- `src/main.rs`: startup and graphics backend.
- `src/app.rs` and `src/app/`: interface, one module per area (tree, editor, grid, diagram, structure, dialogs, history, palette, snippets, updates…).
- `src/db/`: connections and drivers.
  - `mysql`, `postgres`, `mssql`, `sqlite`, `mongo`, `mongo_wire`;
  - structure SQL (`ddl`), SSH tunnel (`ssh`), TLS (`tls`), network (`net`);
  - tests with real servers (`it`), import/export.
- `src/i18n.rs` and `assets/lang/en.json`: the language of the interface. Italian is the language of the texts in the code, the English ones are in the JSON file.
- `src/model.rs` (connections), `secrets.rs` and `crypt.rs` (passwords), `guard.rs` (safeguards), `sqlfmt.rs` (formatter), `history.rs`, `snippets.rs`, `session.rs`, `update.rs`, `transfer.rs` (`.dbnova`), `dbeaver.rs` (import from DBeaver).

The complete map and the rules for working on the code are in [CLAUDE.md](CLAUDE.md) (in Italian).

## Releases

Releases are automatic with GitHub Actions ([`.github/workflows/release.yml`](.github/workflows/release.yml)):

```powershell
# version updated in Cargo.toml and committed
git push
git tag -a vX.Y.Z -m "Frase per gli utenti su cosa cambia." -m "EN: Sentence for users about what changes."
git push origin vX.Y.Z
```

1. The tag starts the build for Windows, macOS and Linux.
2. The files are uploaded to a draft release of this repository (`loSbarba/dbnova`), with the workflow's `GITHUB_TOKEN`.
3. The workflow generates and verifies `latest.json` and publishes the release only if everything is right.
4. The tag message becomes the text of the update popup: the Italian sentence first, then the English one on a line that starts with `EN: `.

The details and the known issues are in [INSTALLER.md](INSTALLER.md) and [BUILD-MAC-LINUX.md](BUILD-MAC-LINUX.md) (the latter in Italian).

## Third-party licenses

The licenses of the libraries used and the credits for the database logos (Simple Icons, CC0; Devicon, MIT) are in Help > About > Third-party licenses, in [THIRD-PARTY.md](THIRD-PARTY.md) and in `assets/licenses/rust-crates.txt`. The logos belong to their respective owners and only indicate the supported databases.

## License

Dbnova is distributed under the [Apache-2.0](LICENSE) license. © 2026 Samuele Sbarbaro.

The ready-to-install programs can be downloaded from the [releases of loSbarba/dbnova](https://github.com/loSbarba/dbnova/releases/latest).

Some interface texts and defaults are inspired by [DBeaver Community](https://github.com/dbeaver/dbeaver), distributed under the Apache-2.0 license.
