# Dbnova

Client per database desktop (SQL e NoSQL), alternativa a DBeaver con supporto MongoDB. Rust + egui/eframe 0.37 (wgpu). Usato da Samuele e da alcuni colleghi su Windows, macOS (Intel e Apple Silicon) e Linux. L'app è in italiano e in inglese (`src/i18n.rs`): l'italiano è la lingua del codice, l'inglese sta in `assets/lang/en.json`.

Rispondi a Samuele in italiano.

## Regole
- Nei commit e nelle PR non aggiungere MAI righe di attribuzione (Co-Authored-By, "Generated with…", link di sessione): l'autore è solo Samuele.
- Commit separati per argomento, messaggi in italiano. Non fare push, tag o release se non te lo chiede.
- Il codice è pubblico (`loSbarba/dbnova`, licenza Apache-2.0; anche le release stanno lì, `loSbarba/dbnova-releases` ha solo quelle fino alla 0.8.4): nel codice, nei test, nelle demo e nella documentazione solo dati inventati (niente nomi di tabelle, clienti, host o persone reali, niente percorsi con nomi utente, niente segreti). Le chiavi e i certificati di test vanno generati apposta e segnati come tali.
- Tutto deve compilare e funzionare su Windows, macOS e Linux: niente API solo Windows fuori da `#[cfg(target_os = "windows")]`. Scorciatoie: Ctrl su Windows/Linux, Cmd su macOS.
- Formato di `connections.json`, delle impostazioni e dei file `.dbnova` sempre retrocompatibile: campi nuovi opzionali con default (`#[serde(default)]`).
- Non rompere: aggiornamento automatico (`src/update.rs`, `latest.json`), cifratura delle password (`secrets.rs`, `crypt.rs`), cartelle, export/import `.dbnova`, protezioni di `guard.rs` (sola lettura, conferme, ambienti).
- Sicurezza: nomi sempre tramite `quote_ident`, valori come parametri del driver; mai password, token o stringhe di connessione complete nel log.
- Testi dell'interfaccia: si scrivono in italiano, coerenti con quelli esistenti, e **ogni testo nuovo passa da `t!`** (o `tf!`, `tc!`, `tn!`, vedi sotto) **e ha la sua voce in `assets/lang/en.json`**: il test di controllo fallisce se manca. Verifica tema chiaro e scuro, in tutte e due le lingue.
  - `t!("Salva")` testo fisso; `tf!("Eliminare {nome}?", nome = c.name)` con valori, solo per nome; `tc!("contesto", "Annulla")` quando lo stesso italiano ha più traduzioni (chiave `contesto|Annulla`); `tn!("Chiaro")` nelle tabelle `const`, tradotto con `i18n::tr` dove si mostra.
  - Frasi intere, mai pezzi incollati; singolare e plurale sono due testi interi.
  - Non si traducono: SQL, parole chiave, comandi MongoDB, messaggi di server e driver, ciò che si salva o si confronta (valori delle impostazioni, chiavi, id di egui, nomi di file) e il log, che resta in italiano. Nessuna decisione si prende leggendo un testo mostrato: usa un tipo o un campo. I messaggi di Dbnova da riconoscere dentro un errore stanno in `src/db/own.rs`.
  - Inglese americano, maiuscola solo sulla prima parola, "…" dove c'è in italiano, “ ” al posto di « ». I nomi dei tasti (Maiusc, Invio, Canc, Spazio) in `en.json` restano come in italiano: li traduce solo `theme::kbd`.
  - I test girano in parallelo: mai cambiare la lingua attiva (`i18n::set`) in un test, usa le funzioni con la lingua come parametro (`tf_in!`, `tr_in`).
  - Testi non ancora tradotti: `cargo test texts_left_to_translate -- --ignored --nocapture` (una riga da lasciare in italiano si segna con `i18n:ok`).

## Repository pubblico
Tutto ciò che finisce su GitHub è pubblico e ci resta (anche nella cronologia): niente dati personali di Samuele né dati di lavoro.
- Mai committare dati personali o di lavoro: email, nomi utente e percorsi del PC, host/IP/URL reali, stringhe di connessione reali, password, token, chiavi, nomi di database, schemi, tabelle o collezioni presi da sistemi reali, nomi di aziende o clienti.
- Test, demo, screenshot e documentazione usano solo dati inventati: domini `example.com` / `example.internal`, nomi come `acme`, IP di documentazione `192.0.2.x`, `198.51.100.x`, `203.0.113.x`, percorsi `C:\Users\utente`.
- Mai nei commit: screenshot, log, file della cartella dati (`connections.json`, `history.db`, `snippets.json`…), export `.dbnova`, `dist/`, `shots/`.
- Le stesse regole valgono per messaggi di commit, `CHANGELOG.md`, descrizioni e note delle release, frasi dei tag, issue, PR e qualsiasi altro testo pubblicato su GitHub.
- Prima di ogni commit controlla il diff (`git diff --cached`) e il messaggio: se qualcosa somiglia a un dato reale, fermati e chiedi a Samuele.
- I termini specifici da non pubblicare sono in `.claude/termini-privati.txt` (file locale, non versionato; un termine per riga, `#` per i commenti): leggilo prima di committare, non copiarlo mai altrove e non citarne il contenuto in file versionati, messaggi o testi pubblicati.
- Controllo prima del commit: `tools/controllo-pubblico.ps1`, avviato dagli hook versionati `.githooks/pre-commit` (righe aggiunte dei file in stage) e `.githooks/commit-msg` (messaggio). Blocca termini privati, token GitHub, chiavi private fuori da `tests/data`, `password=` con valori che non sono segnaposto, percorsi `C:\Users\<nome>` diversi da `C:\Users\utente` e i file elencati sopra; stampa solo file e riga. Dopo ogni clone attivalo una volta con `git config core.hooksPath .githooks` (serve PowerShell: su macOS e Linux `pwsh`). Controllo di tutti i file versionati: `pwsh -File tools/controllo-pubblico.ps1 -Tutti`. Non saltarlo mai con `--no-verify`; per dati di test inventati che sembrano segreti o percorsi usa valori segnaposto o aggiungi `controllo-pubblico:ok` alla riga.
- Su GitHub il workflow `.github/workflows/segreti.yml` passa gitleaks su tutta la cronologia a ogni push e pull request e fallisce se trova un segreto. Eccezioni solo per dati di test: `.gitleaks.toml` (chiavi in `tests/data`) e `.gitleaksignore` (falsi allarmi già nella cronologia).

## Comandi (PowerShell, nella cartella del progetto)
- Toolchain fissata in `rust-toolchain.toml` (stable-x86_64-pc-windows-gnu, WinLibs; percorsi in `.cargo/`, non versionato). Lavora dal Claude Code di Windows, non da WSL.
- Compilare: `cargo build` (debug) / `cargo build --release`.
- Test: `cargo test`. I test con `#[ignore]` richiedono server reali o rete: lanciali solo se servono, chiedendo prima di avviare container Docker.
- Novità: a ogni commit di funzione o correzione, annota le modifiche visibili agli utenti in `CHANGELOG.md` sotto "## [Non rilasciato]" (### Novità, Miglioramenti, Correzioni, Sicurezza), in italiano comprensibile anche a chi non è tecnico. Da lì vengono la sezione della versione e la descrizione della release.
- Rilasciare: con il comando `/rilascio [X.Y.Z]` (`.claude/commands/rilascio.md`): controlli, test, sezione del changelog e frase del tag da approvare, commit "Versione X.Y.Z", push e tag solo dopo conferma esplicita, controllo della release pubblicata.
- Avviare per uno screenshot: `target\release\dbnova.exe --screenshot <file.png>` (con `--demo <nome>` per i dati di esempio, `--size 900x560` per provare la finestra più piccola e `--lang it|en|pseudo` per la lingua, senza salvarla: `pseudo` mette tra ⟦ ⟧ ogni testo che passa dalla traduzione; vedi `src/launch.rs` e `App::new`). Gli screenshot vanno in `shots/` (non versionata).
- Rilascio (Windows, macOS, Linux, tutto su GitHub Actions): workflow `.github/workflows/release.yml` (passaggi in `.github/scripts/rilascio.sh`). Si alza la versione in `Cargo.toml`, poi `git tag -a vX.Y.Z -m "frase breve per non tecnici"` e `git push origin main vX.Y.Z` (li fa Samuele): il messaggio del tag sono le note. Con il `GITHUB_TOKEN` (permessi `contents: write` solo nei job che servono) crea una release draft su `loSbarba/dbnova`, compila i tre sistemi in parallelo caricando i file nella draft, genera e verifica `latest.json` e pubblica la release come latest; se un job fallisce resta draft e basta "Re-run failed jobs". Avvio manuale (Actions > Rilascio > Run workflow) = prova: draft "PROVA …" mai pubblicata. Dettagli in `INSTALLER.md`.
- Installer Windows in locale, solo per provarlo: `powershell -ExecutionPolicy Bypass -File .\build-installer.ps1 -Notes "frase breve per non tecnici"` → `dist\Dbnova-Setup-<versione>.exe` + `dist\latest.json` (non vanno caricati a mano).
- Licenze delle librerie dopo aver aggiunto o aggiornato dipendenze: `powershell -ExecutionPolicy Bypass -File tools\third-party-licenses.ps1`.
- Linux in locale (Docker): `build-linux.ps1`. I file definitivi dei tre sistemi li fa solo il workflow di rilascio.

## Mappa del codice
- `src/main.rs`: avvio; backend grafico su Windows DX12|GL (Vulkan escluso per un crash dei driver Intel; `WGPU_BACKEND` lo forza).
- `src/app.rs`: interfaccia (`App`): struct e campi, tipi di supporto (`Tab`, `Pending`, finestre…) e `impl eframe::App`. I metodi di `App` sono in blocchi `impl App` nei file di `src/app/`, uno per area:
  - `startup.rs`: `App::new`, dati demo (`--demo`), logica di `--screenshot`.
  - `worker.rs`: stato delle connessioni, invio dei job ai worker e `poll` delle risposte.
  - `tabs.rs`: schede (script, dati), annulla/ricarica/salva/esporta, sessione (salvataggio e ripristino).
  - `run.rs`: esecuzione delle query (avvio, annullamento, keepalive) e salvataggio di modifiche e documenti.
  - `center.rs`: area centrale (editor SQL, risultati, schermata di benvenuto, azioni delle schede).
  - `dataview.rs`: viste dei dati (tabella, documenti, proprietà). `diagram.rs`: diagramma. `autocomplete.rs`: menu di autocompletamento. `snippets.rs`: pannello Finestra > Snippet, finestra di modifica, inserimento e segnaposto nell'editor. `history.rs`: registrazione delle esecuzioni nella cronologia (una voce per istruzione) e pannello Finestra > Cronologia (scheda "Cronologia" del pannello destro). `palette.rs`: palette comandi (Ctrl+P): `Cmd` è l'elenco delle azioni dei menu (`cmd_off` dice se e perché sono disattivate, `run_cmd` le esegue: i menu usano le stesse), ricerca approssimata, elementi recenti.
  - `navigator.rs`: pannello sinistro e albero delle connessioni (righe, cartelle, trascinamento, menu).
  - `side.rs`: pannello destro (dettagli, cronologia, assistente, dashboard). `menu.rs`: menu, barra degli strumenti, scorciatoie, barra di stato.
  - `conn_files.rs`: import/export delle connessioni e dei file DBeaver. `certs.rs`: finestre dei certificati TLS e della chiave del server SSH. `updates.rs`: barra e finestra degli aggiornamenti.
  - `widgets.rs`: elementi grafici comuni (etichette ambiente, `card`, `sep`, `error_body`…).
  - `dialogs.rs`: `App::dialogs` chiama in ordine una funzione per finestra, definite in `dialogs/`: `connection.rs` (procedura guidata, elimina, cartelle, rinomina), `transfer.rs` (import/export di connessioni, DBeaver e dati), `password.rs` (password, password principale), `database.rs` (crea database e utente, elimina, conferma a rischio), `general.rs` (valore, informazioni, preferenze, driver, licenze, avvisi).
  - `structure.rs`: gestione della struttura (editor tabella, anteprima SQL).
- `src/db/`: `mod.rs` (worker di connessione, griglia, `sql_literal`, `quote_ident`), un file per driver (`mysql.rs`, `postgres.rs`, `mssql.rs`, `sqlite.rs`, `mongo.rs`, `mongo_wire.rs` per MongoDB < 4.4), `ddl.rs` (SQL di struttura per database), `net.rs` (connessione a localhost IPv4/IPv6), `tls.rs` (certificati), `ssh.rs` (tunnel SSH: inoltro della porta, known_hosts, agente), `mysql_tls.rs` (TLS di MySQL fatto dal tunnel col nome reale), `own.rs` (messaggi di Dbnova da riconoscere dentro un errore, in ogni lingua), `it.rs` (test con server reali, `#[ignore]`), `import.rs`, `export.rs`, `csv.rs`, `shell.rs` (comandi stile mongosh).
- `i18n.rs`: lingua attiva, macro `t!`/`tf!`/`tc!`/`tn!`, `Store.language` ("it", "en", "auto"); `i18n/check.rs`: controllo di `en.json` ed elenco dei testi da tradurre.
- `model.rs`: `ConnectionConfig`. `guard.rs`: protezioni. `session.rs`: ripristino schede. `dbeaver.rs`: import da DBeaver. `transfer.rs`: export/import `.dbnova`. `wizard.rs`: nuova connessione. `connurl.rs`: "Connetti tramite: Host / URL" (indirizzo dai campi e campi dall'indirizzo, parti non rappresentabili). `grid.rs`, `docview.rs`: viste dei dati. `complete.rs`: autocompletamento. `sqlfmt.rs`: Editor SQL > Formatta (token per dialetto, controllo che il significato non cambi, JSON di MongoDB). `history.rs`: cronologia delle query (`history.db` SQLite nella cartella dati, thread di scrittura e ricerca, conservazione, password sostituite da `***`, migrazione delle voci vecchie di `connections.json`). `snippets.rs`: libreria degli snippet (`snippets.json`, predefiniti, ambito, segnaposto `${nome}` e `${cursore}`, unione all'import). `theme.rs`, `icons.rs`, `logos.rs`, `licenses.rs`, `applog.rs` (log e filtro `redact` dei segreti), `diagnostics.rs` (Aiuto > Copia diagnostica, anonimizzazione), `update.rs`.
- `MECHANICS.md`: comportamento di Dbnova (impostazioni predefinite, protocolli, compromessi) e versioni dei server su cui è stato provato. `INSTALLER.md`: installer, aggiornamenti, licenze. `CODE_SIGNING.md`: Code signing policy (SignPath: cosa si firma, ruoli, privacy, disinstallazione), linkata da README, Aiuto > Informazioni e descrizione delle release: tienila allineata al codice.

## Aggiornamenti
L'app legge `https://github.com/loSbarba/dbnova/releases/latest/download/latest.json` all'avvio (se Preferenze > Generale > "Controlla gli aggiornamenti all'avvio", `check_updates`, è attivo) e da Aiuto > Cerca aggiornamenti (`DBNOVA_UPDATE_URL` lo sostituisce nei test): campi `version`, `url`, `sha256`, `notes` più `platforms` (`windows-x64`, `macos-arm64`, `macos-x64`, `linux-x64`). Su Windows scarica l'installer, verifica lo SHA-256 e lo esegue in silenzio; su Mac/Linux apre il link.

## Anteprima
Quando finisci un lavoro che cambia l'app, compila con `cargo build --release` e avvia l'anteprima, così Samuele la prova prima dell'installer. Da PowerShell:
`$env:DBNOVA_UPDATE_URL='http://127.0.0.1:9/nessun-aggiornamento'; Start-Process .\target\release\dbnova.exe`
L'indirizzo finto impedisce che l'anteprima proponga di installare la release pubblicata sopra la versione installata. L'anteprima usa le connessioni vere (`%APPDATA%\dbnova`); per una cartella separata (impostazioni, password e log) aggiungi `$env:DBNOVA_DATA_DIR='<cartella>'`. I test scrivono il log in `%TEMP%\dbnova-test-log`. Non costruire l'installer finché Samuele non ti dice che va bene.
