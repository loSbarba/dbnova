# Dbnova

**Italiano** · [English](README.en.md)

**Un solo client per tutti i tuoi database, SQL e NoSQL.**

Dbnova è un client per database desktop, pensato come alternativa moderna e leggera a DBeaver, con supporto nativo anche a MongoDB. Per l'organizzazione dell'interfaccia (menu, albero delle connessioni, procedura guidata) si ispira a DBeaver Community. È scritto in Rust con [egui](https://github.com/emilk/egui) ed è un unico programma, senza Java né librerie da installare. Gira su Windows, macOS (Intel e Apple Silicon) e Linux.

## Anteprima

![Schermata principale](docs/screenshots/schermata-principale.png)

![Griglia dati](docs/screenshots/dati-tabella.png)

![Diagramma delle tabelle](docs/screenshots/diagramma.png)

![Selezione multipla](docs/screenshots/selezione-multipla.png)

## Funzionalità

- **Connessioni**:
  - cartelle e ambienti (PROD, STAGING, TEST) con etichetta e colore;
  - sola lettura e conferme per le istruzioni rischiose (UPDATE/DELETE senza WHERE, DROP, TRUNCATE);
  - password cifrate nell'archivio del sistema;
  - tunnel SSH;
  - riconnessione automatica.
- **Editor SQL e MongoDB**:
  - evidenziazione della sintassi e autocompletamento;
  - snippet con segnaposto (abbreviazione + Tab);
  - formattazione (Ctrl+Shift+F);
  - annullamento delle query e limite di tempo.
- **Dati**:
  - griglia modificabile (aggiunta, modifica ed eliminazione di righe);
  - viste Elenco / JSON / Tabella per i documenti MongoDB;
  - import ed export CSV.
- **Struttura**:
  - creazione e modifica di tabelle, colonne, indici, chiavi esterne, viste, schemi, database e collezioni;
  - anteprima dell'SQL prima di ogni modifica;
  - diagramma delle tabelle.
- **Produttività**:
  - palette comandi (Ctrl+P);
  - cronologia delle query con ricerca (Ctrl+Shift+H);
  - ripristino delle schede all'avvio.
- **Import ed export delle connessioni**:
  - file `.dbnova`, anche protetti da password;
  - import da DBeaver (`data-sources.json`).
- **Altro**:
  - interfaccia in italiano e in inglese (Preferenze > Generale);
  - tema chiaro, scuro o automatico;
  - aggiornamento automatico;
  - Aiuto > Copia diagnostica per segnalare problemi senza esporre dati sensibili.

Su macOS le scorciatoie usano Cmd al posto di Ctrl.

## Database supportati

| Database | Versioni provate su server reali |
|---|---|
| PostgreSQL e compatibili | 9.6, 17 |
| MySQL | 5.7, 8.4 |
| MariaDB | 10.3, 10.5 |
| SQL Server | 2017, 2022 |
| SQLite | incluso nel programma |
| MongoDB | da 3.2 a 9.0. Le versioni precedenti alla 4.4 usano un client di protocollo interno; 2.6 e 3.0 sono implementate ma non provate |

I dettagli sul comportamento (impostazioni predefinite, protocolli, compromessi) sono in [MECHANICS.md](MECHANICS.md).

## Installazione

Le versioni pubblicate si scaricano dalle **[release di loSbarba/dbnova](https://github.com/loSbarba/dbnova/releases/latest)**. Le versioni fino alla 0.8.4 sono anche in `loSbarba/dbnova-releases`, che non viene più aggiornato.

- **Windows:** `Dbnova-Setup-<versione>.exe`. Si installa per l'utente corrente, senza diritti di amministratore. L'installer non è firmato: se SmartScreen avvisa, scegli "Ulteriori informazioni" → "Esegui comunque".
- **macOS:** `Dbnova-<versione>-macos.dmg`, un solo programma per Intel e Apple Silicon. Non è firmato da Apple: la prima volta va autorizzato.
  - macOS 15 e successivi: apri Dbnova una volta e chiudi l'avviso; poi in Impostazioni di Sistema > Privacy e sicurezza, in fondo, scegli **Apri comunque**. Il pulsante compare solo dopo aver provato ad aprire l'app e resta per circa un'ora;
  - macOS 14 e precedenti: tasto destro su Dbnova > **Apri**;
  - in alternativa, con qualsiasi versione, dal Terminale: `xattr -dr com.apple.quarantine /Applications/Dbnova.app`.
- **Linux (x86_64):**
  - Debian, Ubuntu, Mint: `sudo apt install ./dbnova_<versione>_amd64.deb`;
  - altre distribuzioni: scompatta `Dbnova-<versione>-linux-x86_64.tar.gz` e lancia `./install.sh`;
  - serve glibc 2.31 o successiva.

Dopo la prima installazione Dbnova controlla gli aggiornamenti a ogni avvio (si può disattivare in Preferenze > Generale > "Controlla gli aggiornamenti all'avvio") e da Aiuto > Cerca aggiornamenti:

- su Windows si aggiorna da solo;
- su macOS e Linux apre il download del file giusto.

## Dati e privacy

- Impostazioni, connessioni, sessione, snippet, cronologia e log stanno nella cartella dati dell'app:
  - Windows: `%APPDATA%\dbnova`;
  - macOS: `~/Library/Application Support/dbnova`;
  - Linux: `~/.config/dbnova`.
  La variabile `DBNOVA_DATA_DIR` usa un'altra cartella. Il log (`dbnova.log`) si apre da Aiuto > Apri cartella log.
- Le password sono cifrate:
  - Windows: Gestione credenziali;
  - macOS: Portachiavi;
  - Linux: file cifrato.
  Nei file di configurazione non sono mai in chiaro.
- Il testo delle schede e la cronologia delle query sono salvati in chiaro. Le password nelle istruzioni come `CREATE USER … IDENTIFIED BY` vengono sostituite da `***`. Entrambe le funzioni si possono disattivare nelle Preferenze.
- Oltre ai database che configuri, Dbnova si collega a Internet solo per controllare e scaricare gli aggiornamenti da github.com. Il controllo all'avvio si disattiva in Preferenze > Generale; i dettagli sono nella [Code signing policy](CODE_SIGNING.md#privacy).

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

Cosa viene firmato, chi approva le firme e quali dati escono dal computer: [Code signing policy](CODE_SIGNING.md). La domanda a SignPath non è ancora stata presentata: per ora l'installer per Windows non è firmato.

## Sviluppo

### Requisiti

- **Rust:** la toolchain è fissata in [`rust-toolchain.toml`](rust-toolchain.toml).
  - Windows: `stable-x86_64-pc-windows-gnu` con GCC (WinLibs, configurato in `.cargo/`, che non è versionato).
  - macOS e Linux: si usa la toolchain normale impostando `RUSTUP_TOOLCHAIN=stable`.
- **Windows:** [Inno Setup 6](https://jrsoftware.org/isinfo.php) per l'installer.
- **Linux:** `build-essential perl pkg-config libfontconfig1-dev`. OpenSSL viene compilato dentro il programma.
- **macOS:** strumenti Xcode (`xcode-select --install`).

### Comandi

```powershell
cargo build --release          # compila
cargo test                     # test (quelli con #[ignore] richiedono server reali)
target\release\dbnova.exe      # avvia
```

Opzioni utili:

- `--screenshot <file.png>`: salva una schermata e chiude;
- `--demo <nome>`: apre una situazione di esempio, per prove e screenshot;
- `--lang it|en|pseudo`: la lingua solo per questo avvio, senza salvarla (`pseudo` mette tra ⟦ ⟧ ogni testo traducibile);
- `--size <larghezza>x<altezza>`: dimensione iniziale della finestra (es. `900x560`, la minima);
- `DBNOVA_UPDATE_URL=<url>`: un altro manifesto degli aggiornamenti (per provare senza toccare la release pubblicata);
- `WGPU_BACKEND=dx12|gl|vulkan`: forza il backend grafico. Su Windows il default è DX12 con OpenGL di riserva; Vulkan è escluso per un crash di alcuni driver Intel.

Installer e pacchetti in locale, per le prove:

```powershell
powershell -ExecutionPolicy Bypass -File .\build-installer.ps1 -Notes "prova"   # Windows → dist\
.\build-linux.ps1                                                               # Linux, con Docker
```

```bash
bash build-macos.sh    # macOS, su un Mac
```

Dopo aver aggiunto o aggiornato dipendenze, rigenera le licenze di terze parti:

```powershell
powershell -ExecutionPolicy Bypass -File tools\third-party-licenses.ps1
```

### Struttura del codice

- `src/main.rs`: avvio e backend grafico.
- `src/app.rs` e `src/app/`: interfaccia, un modulo per area (albero, editor, griglia, diagramma, struttura, finestre di dialogo, cronologia, palette, snippet, aggiornamenti…).
- `src/db/`: connessioni e driver.
  - `mysql`, `postgres`, `mssql`, `sqlite`, `mongo`, `mongo_wire`;
  - SQL di struttura (`ddl`), tunnel SSH (`ssh`), TLS (`tls`), rete (`net`);
  - test con server reali (`it`), import/export.
- `src/i18n.rs` e `assets/lang/en.json`: la lingua dell'interfaccia. I testi nel codice sono in italiano, quelli inglesi nel file JSON.
- `src/model.rs` (connessioni), `secrets.rs` e `crypt.rs` (password), `guard.rs` (protezioni), `sqlfmt.rs` (formattatore), `history.rs`, `snippets.rs`, `session.rs`, `update.rs`, `transfer.rs` (`.dbnova`), `dbeaver.rs` (import da DBeaver).

La mappa completa e le regole per chi lavora sul codice sono in [CLAUDE.md](CLAUDE.md).

## Rilascio

Il rilascio è automatico con GitHub Actions ([`.github/workflows/release.yml`](.github/workflows/release.yml)):

```powershell
# versione aggiornata in Cargo.toml e committata
git push
git tag -a vX.Y.Z -m "Frase per gli utenti su cosa cambia." -m "EN: La stessa frase in inglese."
git push origin vX.Y.Z
```

1. Il tag avvia la build di Windows, macOS e Linux.
2. I file vengono caricati in una release draft di questo repository (`loSbarba/dbnova`), con il `GITHUB_TOKEN` del workflow.
3. Il workflow genera e verifica `latest.json` e pubblica la release solo se è tutto a posto.
4. Il messaggio del tag diventa il testo del popup di aggiornamento: prima la frase in italiano, poi quella in inglese su una riga che inizia con `EN: `.

I dettagli e i problemi noti sono in [INSTALLER.md](INSTALLER.md) e [BUILD-MAC-LINUX.md](BUILD-MAC-LINUX.md).

## Licenze di terze parti

Le licenze delle librerie usate e i crediti dei loghi dei database (Simple Icons, CC0; Devicon, MIT) sono in Aiuto > Informazioni > Licenze di terze parti, in [THIRD-PARTY.md](THIRD-PARTY.md) e in `assets/licenses/rust-crates.txt`. I loghi appartengono ai rispettivi proprietari e indicano solo i database supportati.

## Licenza

Dbnova è distribuito con licenza [Apache-2.0](LICENSE). © 2026 Samuele Sbarbaro.

I programmi pronti da installare si scaricano dalle [release di loSbarba/dbnova](https://github.com/loSbarba/dbnova/releases/latest).

Alcuni testi dell'interfaccia e impostazioni predefinite si ispirano a [DBeaver Community](https://github.com/dbeaver/dbeaver), distribuito con licenza Apache-2.0.
