# Code signing policy

[Italiano](CODE_SIGNING.md) · **English**

**How the files of Dbnova are signed.**

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

> Status: the application to SignPath has not been submitted yet and the releases are not signed. This page describes how they will be signed once it is approved.

## What is signed

- The Windows installer `Dbnova-Setup-<version>.exe` and the program `dbnova.exe` it contains.
- Only files built from this repository ([loSbarba/dbnova](https://github.com/loSbarba/dbnova)), with the workflow [`.github/workflows/release.yml`](.github/workflows/release.yml) on GitHub Actions, starting from a version tag `vX.Y.Z`.
- Every signing request is approved by hand before the file is signed and published in the [releases of loSbarba/dbnova](https://github.com/loSbarba/dbnova/releases).

The third-party libraries included in the program are not signed as code of this project. Their licenses are in [THIRD-PARTY.md](THIRD-PARTY.md) and in Help → About → Third-party licenses.

## Roles

| Role | Who |
|---|---|
| Committers | [Samuele Sbarbaro (@loSbarba)](https://github.com/loSbarba) |
| Reviewers | [Samuele Sbarbaro (@loSbarba)](https://github.com/loSbarba) |
| Approvers | [Samuele Sbarbaro (@loSbarba)](https://github.com/loSbarba) |

The GitHub account uses two-factor authentication. On SignPath it will be turned on together with the account.

## Privacy

Dbnova does not transfer any information to other networked systems, except in the following cases, all requested by the user or described here:

- **Database connections:** Dbnova connects only to the servers (and to the SSH servers, if any) that you configure.
- **Update check:** at startup, and when you choose Help → Check for updates, Dbnova downloads the public file [`latest.json`](https://github.com/loSbarba/dbnova/releases/latest/download/latest.json) from the releases of [loSbarba/dbnova](https://github.com/loSbarba/dbnova/releases) on `github.com` to find out whether there is a new version. It is a normal download request: it contains no data about your connections or your usage, and GitHub receives only what it receives from any download (for example the IP address). The check at startup can be turned off in Preferences → General → "Check for updates at startup": when it is off, Dbnova makes no requests at startup; Help → Check for updates is always available.
- **Update download:** it happens only when you ask for it from the update message. On Windows ("Update now") Dbnova downloads the installer from the release, checks its SHA-256 against the one in `latest.json` and runs it; on macOS and Linux ("Download") it opens the download in the browser.

Settings, connections, scripts, history and log stay on your computer, in the data folder (see [Uninstalling](#uninstalling)). Passwords are saved in the system's store (Windows Credential Manager, macOS Keychain) or, on Linux, in an encrypted file in the data folder, which can be protected with a master password. Help → Copy diagnostics prepares a text without passwords or keys, with users, servers and the names of connections and databases replaced by placeholders: it shows it to you first, you copy or save it yourself, and you send it only if you want to.

Third-party services used:
- GitHub, to download updates: [GitHub Privacy Statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement).

## Uninstalling

Uninstalling removes the program and leaves the data, so nothing is lost if you reinstall. To remove the data too, delete the data folder and the saved passwords.

- **Windows:** Settings → Apps → Installed apps → Dbnova → Uninstall (or Control Panel → Programs and Features). The data is in `%APPDATA%\dbnova`; the passwords are in Credential Manager → Windows Credentials, under the Dbnova entries.
- **macOS:** drag Dbnova from Applications to the Trash. The data is in `~/Library/Application Support/dbnova`; the passwords are in Keychain, under the "Dbnova" entries.
- **Linux:** for the `.deb` package, `sudo apt remove dbnova`. For the `.tar.gz`, which `install.sh` installs only for your user, delete the files it copied:
  `rm ~/.local/bin/dbnova ~/.local/share/applications/dbnova.desktop ~/.local/share/icons/hicolor/1024x1024/apps/dbnova.png`.
  The data, encrypted passwords included, is in `~/.config/dbnova` (or in `$XDG_CONFIG_HOME/dbnova`).

## Checking the signature

On Windows, right-click the file → Properties → Digital Signatures: the signer must be **SignPath Foundation**.
