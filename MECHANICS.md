# Come si comporta Dbnova

Questo documento descrive il comportamento di Dbnova che non si vede subito dal codice: le
impostazioni predefinite, i protocolli usati, le versioni dei server su cui è stato provato e le
scelte fatte (con i compromessi).

Per l'organizzazione dell'interfaccia (menu, albero delle connessioni, procedura guidata) Dbnova
si ispira a DBeaver Community.

## Avvio e opzioni della riga di comando — `src/launch.rs`
- Opzioni proprie: `--screenshot <file.png>` (salva una schermata e chiude), `--demo <nome>`
  (apre una situazione di esempio, per le prove e gli screenshot) e `--size <larghezza>x<altezza>`
  (dimensione iniziale della finestra in punti, es. `900x560`, la minima).
- Gli avvii con `--screenshot` o `--demo` guardano soltanto (`model::look_only`): non scrivono
  niente nella cartella dati, nemmeno quella vera. Restano com'erano connessioni e impostazioni
  (`connections.json`), schede salvate (`session.json`, che non viene nemmeno letto), snippet,
  cronologia (tenuta in memoria), script (salvarli o eliminarli mostra un avviso) e password
  (archivio di sistema o file cifrato). Il database di esempio è una copia in
  `<cartella temporanea>/dbnova-demo`, così le prove non toccano quello vero. Il log invece
  viene scritto.
- Per compatibilità con il launcher Eclipse, Dbnova accetta anche alcune sue opzioni, così
  collegamenti e file `.ini` già pronti continuano a funzionare:
  - gli argomenti in più si leggono da `<nome del programma>.ini` accanto all'eseguibile (uno per
    riga), oppure dal file indicato con `--launcher.ini <file>`, e vanno **prima** di quelli della
    riga di comando;
  - il nome del programma (titolo della finestra) è il nome dell'eseguibile senza estensione con
    l'iniziale maiuscola, oppure quello dato con `-name <titolo>`;
  - con `--launcher.suppressErrors` gli errori di avvio vanno su stderr invece che in una finestra;
  - `--launcher.library <percorso>` e `-protect <valore>` sono accettate e ignorate; tutto quello che segue `-vmargs` era
    destinato a una macchina virtuale Java ed è ignorato.
- File da aprire: gli argomenti della riga di comando (non del `.ini`) che finiscono in `.sql` o
  `.dbnova` si aprono all'avvio, dopo le schede ripristinate: lo script in un editor (la scheda
  che lo mostra già, se c'è), il `.dbnova` nella finestra di File > Importa connessioni.
- Una sola istanza per cartella dati (`src/instance.rs`): un secondo avvio sulla stessa cartella
  dati effettiva (quella di `DBNOVA_DATA_DIR`, se c'è) passa la richiesta all'istanza aperta, che
  porta la finestra in primo piano (anche ridotta a icona) e apre i file ricevuti, poi esce. Con
  un'altra cartella dati (anteprima, test) parte un'istanza separata; gli avvii con
  `--screenshot` o `--demo` non partecipano. Il nome del canale è un hash della cartella (canonica, senza
  distinguere maiuscole su Windows e macOS) e dell'utente.
  - Windows: named pipe `\\.\pipe\dbnova-<hash>` creata con `FILE_FLAG_FIRST_PIPE_INSTANCE`, DACL
    con il solo SID dell'utente, client remoti rifiutati; ciascun lato controlla l'utente del
    processo all'altro capo, e il client chiama `AllowSetForegroundWindow` per l'istanza aperta.
  - macOS / Linux: socket Unix (0600) in `$XDG_RUNTIME_DIR` o nella cartella temporanea
    dell'utente, con controllo dell'utente all'altro capo (`SO_PEERCRED` / `getpeereid`). Il file
    del socket rimasto da un crash viene tolto solo da chi tiene il `flock` del file `.lock`
    accanto (il sistema lo rilascia quando il processo finisce, comunque finisca).
  - Richiesta: una riga JSON `{"v":1,"files":[…]}` con percorsi assoluti; risposta `ok`, oppure
    `closing` se l'istanza aperta sta uscendo (da `on_exit`): il nuovo avvio riprova finché
    quella non è terminata (al massimo 15 s) e poi parte lui. Così anche l'aggiornamento
    automatico funziona: l'app si chiude, l'installer sostituisce l'eseguibile e lo riavvia.
  - Se il canale non si può usare (per esempio il nome è già preso da un altro utente) Dbnova
    parte comunque, senza controllo, e lo scrive nel log.

## Impostazioni predefinite delle connessioni
| Database | Modello dell'indirizzo | Porta | Utente | Database |
|---|---|---|---|---|
| MySQL | `mysql://{host}[:{port}]/[{database}]` | 3306 | root | – |
| MariaDB | `mariadb://{host}[:{port}]/[{database}]` | 3306 | root | – |
| PostgreSQL | `postgresql://{host}[:{port}]/[{database}]` | 5432 | postgres | postgres |
| SQLite | `sqlite:{file}` | – | – | – |
| SQL Server | `sqlserver://{host}[:{port}][;databaseName={database}]` | 1433 | sa | master |
| MongoDB | `mongodb://{host}[:{port}]/[{database}]` | 27017 | – | admin (database di autenticazione) |

La scheda "Principale" della procedura guidata mostra in anteprima l'indirizzo che "Connetti
tramite: URL" otterrebbe dai campi (`src/connurl.rs`); per SQL Server è il testo
`server=tcp:host,porta;database=…;user=…` che il campo URL accetta.

### Connetti tramite: Host / URL — `src/connurl.rs`
- **Host → URL**: il campo URL mostra l'indirizzo fatto dai campi: host, porta, database, utente
  e, per MongoDB, `authSource`, `authMechanism`, `replicaSet` oppure `directConnection`, `tls` e
  `tlsAllowInvalidCertificates`, cioè quello che MongoDB legge dall'indirizzo in modalità URL. La
  password non entra mai nell'indirizzo: resta nel suo campo e viene aggiunta solo al momento di
  collegarsi. Le impostazioni della scheda Avanzate che valgono in tutte e due le modalità
  (cifratura di MySQL, PostgreSQL e SQL Server, file dei certificati, timeout) restano lì.
- **URL → Host**: i campi si compilano dall'indirizzo; una password scritta nell'indirizzo passa
  nel suo campo. Le opzioni che corrispondono a impostazioni della scheda Avanzate (`sslmode`,
  `connect_timeout`, `sslrootcert` di PostgreSQL, `Encrypt` e `TrustServerCertificate` di SQL
  Server, `tlsCAFile` di MongoDB) vengono spostate lì, e la finestra lo dice.
- Se l'indirizzo contiene parti che i campi non sanno rappresentare (più server, `mongodb+srv://`,
  istanze con nome di SQL Server, meccanismi di autenticazione o opzioni senza un campo), la
  finestra resta su URL ed elenca quelle parti (delle opzioni solo il nome, mai il valore).
- SQL Server accetta nel testo di connessione solo caratteri ASCII: con lettere accentate nel
  server, nel database, nell'utente o nella password la finestra resta su Host e lo spiega.

Altri valori predefiniti:
- l'editor dei dati legge le prime 200 righe;
- le istruzioni SQL sono separate da `;`, e anche una riga vuota chiude un'istruzione;
- tempo massimo per stabilire la connessione: 10 secondi;
- al primo avvio viene creato un piccolo database SQLite di esempio, che si apre espanso quando è
  l'unica connessione.

## Connessione cifrata (SSL) di MySQL e PostgreSQL
- "Questo computer": l'host scritto è `localhost`, 127.x.x.x, `::1` (anche `::ffff:127.0.0.1`) o un
  socket locale, oppure la connessione passa dal tunnel SSH (cifrato fino al server SSH; per MySQL
  il TLS col database lo fa il tunnel). Conta solo quello che è scritto: un nome che il DNS fa
  puntare qui è "un altro computer". Tutto il resto, reti interne comprese, è "un altro computer".
- Nuove connessioni verso un altro computer: "Obbligatoria", con verifica del certificato (la
  procedura guidata la propone mentre si scrive l'host, finché la persona non sceglie da sé);
  verso questo computer "Se disponibile" (o "Obbligatoria" per i servizi cloud). Le connessioni
  esistenti non cambiano.
- "Se disponibile" verso un altro computer: solo il tentativo cifrato, che non manda niente
  dell'accesso prima che il TLS sia attivo. Se la cifratura non è disponibile o non riesce (per
  un motivo diverso dal certificato, che ha la sua finestra), nessuna credenziale parte e compare
  "Connessione non cifrata" (`db::PLAIN_ASK`): Annulla, Continua questa volta (fino alla chiusura
  di Dbnova, riconnessioni e controllo periodico compresi; chiesto di nuovo se cambiano host,
  porta o impostazioni della cifratura: `plain_fingerprint`), Continua sempre (imposta
  "Disattivata"). Dopo la conferma, o con "Disattivata", valgono tutti i metodi di accesso
  (anche MD5, mysql_native_password, password in chiaro). Verso questo computer resta il
  comportamento di prima: se il server non offre TLS si continua in chiaro, segnalato.
- PostgreSQL "Se disponibile" verso un altro computer: il primo tentativo è `sslmode=require`
  (anche per le connessioni agli altri database della sessione), senza il secondo tentativo con
  "disable" dopo un errore TLS; dopo la conferma e verso questo computer resta `prefer` con il
  secondo tentativo in chiaro di prima.
- MySQL senza TLS: con "Chiave pubblica server" (Avanzate) la password di caching_sha2_password /
  sha256_password è cifrata con quel file invece che con la chiave mandata dal server.

## Database SQL
- Provati su server reali: PostgreSQL 9.6 e 17, MySQL 5.7 e 8.4, MariaDB 10.3, SQL Server 2017 e
  2022 (connessione, navigazione, lettura, filtri, salvataggio delle modifiche, annullamento in
  caso di errore).
- Albero di un server: Database, Utenti (Crea nuovo utente / Elimina utente), Amministrazione >
  Sessioni, Informazioni di sistema > Stato della sessione / globale, Variabili della sessione /
  globali, Motori di archiviazione, Set di caratteri, Privilegi degli utenti, Plugin (MySQL;
  PostgreSQL e SQL Server hanno le loro voci).
- Dashboard di ogni connessione: sessioni attive/inattive/totali, transazioni al secondo (MongoDB:
  operazioni al secondo), I/O dei blocchi al secondo (MongoDB: rete), campionati ogni secondo,
  ultimi 120 campioni. Provata su PostgreSQL 9.6/17, MySQL 8.4, MariaDB 10.3, SQL Server 2022,
  MongoDB 4.4/9.0.

## MongoDB
- Annidamento dei documenti: il client di protocollo proprio (`mongo_wire.rs`, che fa anche la
  prima domanda a ogni server singolo, prima dell'accesso) controlla la profondità di ogni
  documento ricevuto senza ricorsione (`check_depth`, al massimo 150 livelli: MongoDB ne salva
  100, la risposta ne aggiunge qualcuno) prima di leggerlo; più in profondità la risposta è
  rifiutata invece di esaurire lo stack e chiudere l'app. Le viste JSON (`edit_json`,
  `pretty_json`) si fermano alla stessa profondità con un segnaposto. Limite noto: le risposte
  lette dal driver ufficiale (MongoDB 4.4+) sono convertite dal driver stesso, che non permette
  questo controllo prima.
- Trasporto: il driver ufficiale per Rust (3.10) accetta solo le versioni del protocollo da 9 a
  29 (`DRIVER_MIN_WIRE_VERSION` / `DRIVER_MAX_WIRE_VERSION` nel suo `sdam/description/server.rs`),
  cioè MongoDB da 4.4 a 8.x/9.0. Per i server singoli fuori da questo intervallo Dbnova usa un
  client di protocollo proprio (`src/db/mongo_wire.rs`): OP_MSG dal protocollo 6 (3.6+), OP_QUERY
  sotto; `find` con query semplici prima della 3.2 (protocollo < 4); elenchi di collezioni e indici
  da `system.namespaces`/`system.indexes` sulla 2.6; accesso SCRAM-SHA-256 (protocollo ≥ 7),
  SCRAM-SHA-1 (protocollo ≥ 3), MONGODB-CR.
- Provato su server reali: 3.2, 3.4, 3.6, 4.0, 4.4, 9.0.8. La 2.6 e la 3.0 sono implementate ma
  non provate.
- La versione mostrata viene dal comando `buildInfo`. Comandi in stile shell: `show dbs`,
  `show collections`, `db.<coll>.find(filtro, proiezione)`, `.sort()`, `.limit()`, `.skip()`,
  `countDocuments`, `aggregate`, `insertOne/insertMany`, `updateOne/updateMany`,
  `deleteOne/deleteMany`, `db.runCommand(...)`, `db.getCollectionNames()`, `db.version()`.
  I server vecchi usano SCRAM-SHA-1, quelli nuovi SCRAM-SHA-256: la procedura guidata permette di
  scegliere.
- Viste dei documenti: ogni collezione si apre come Elenco (schede con oggetti e array che si
  aprono), JSON (testo colorato) o Tabella; l'ultima scelta viene ricordata (`mongo_view` in
  `connections.json`). Un documento si modifica come JSON (anche con la sintassi della shell) e si
  salva sostituendolo per `_id`; `_id` non si può cambiare; «Clona» inserisce un nuovo documento con gli stessi campi, senza `_id`;
  Elimina chiede conferma sulla scheda. Gli interi a 64 bit restano `{"$numberLong": …}`, così un
  documento salvato mantiene i suoi tipi. Provato su MongoDB 4.4 e 9.0.8.

## Tunnel SSH — `src/db/ssh.rs`
- Libreria: `russh` 0.65 senza il backend predefinito `aws-lc-rs` (richiede cmake/NASM):
  compilata con `ring`, `rsa`, `flate2`; tutto in Rust, nessun pacchetto di sistema; su Windows
  include il supporto a Pageant. Dipende da `ssh-key` **0.7.0-rc** (una pre-release): la versione
  esatta è fissata da `Cargo.lock`, quindi va aggiornata solo di proposito, rilanciando poi i test
  SSH.
- Come `ssh -L`: accesso al server SSH, ascolto su `127.0.0.1:<porta libera>`, ogni connessione lì
  diventa un canale `direct-tcpip` verso host:porta del database *come li vede il server SSH*.
  `db::open` apre prima il tunnel, poi il driver con `ConnectionConfig::via` = l'indirizzo locale;
  la sessione (`Tunneled`) possiede il tunnel, quindi riconnessioni, connessioni di KILL/annullamento
  e le connessioni per database di PostgreSQL passano tutte da lì, e una nuova sessione apre un
  nuovo tunnel.
- Porta locale del tunnel (127.0.0.1, porta a caso, aperta finché la sessione è aperta): accetta
  solo le connessioni aperte da Dbnova stesso. Windows: la tabella TCP del sistema dice quale
  processo ha aperto la connessione (`GetExtendedTcpTable`); macOS e Linux: la connessione deve
  partire da uno dei socket di Dbnova (`/dev/fd` o `/proc/self/fd` + `getsockname`). Un altro
  programma, o un altro utente dello stesso computer, si vede chiudere la connessione (riga nel
  log) e non passa dall'accesso SSH. Se il sistema non permette il controllo, le connessioni
  vengono accettate come con `ssh -L` (riga nel log, una volta).
- Keepalive ogni 15 s, la connessione si chiude dopo 3 risposte mancate; un tunnel chiuso fa
  fallire il `ping` con un errore di "connessione chiusa", che il worker tratta come una
  connessione caduta (stato, riconnessione automatica, tunnel compreso).
- TLS mantiene il nome reale del database: PostgreSQL riceve `host` = nome reale + `hostaddr`/porta
  del tunnel; SQL Server (tiberius) riceve il flusso TCP del tunnel con il nome reale nella
  configurazione; MongoDB: il TLS lo fa il tunnel (rustls, nome reale, file CA / certificato fissato
  / "accetta qualsiasi" come configurato) e il driver parla in chiaro con 127.0.0.1, quindi MongoDB
  attraverso un tunnel è un solo server (niente `mongodb+srv://`, niente replica set).
- MySQL/MariaDB: alla libreria `mysql` non si può dare un nome TLS diverso dall'indirizzo a cui si
  collega (127.0.0.1 del tunnel), quindi il TLS col server lo fa il tunnel (`mysql_tls.rs`), sulla
  stessa connessione che porta l'accesso: legge il saluto del server, inoltra la richiesta SSL del
  driver, fa il TLS col nome reale con il TLS del sistema (native-tls, come il driver da solo:
  autorità del sistema, file CA, "accetta qualsiasi" come configurato; funziona anche con MySQL 5.7,
  che offre solo DHE), poi fa TLS anche col driver su 127.0.0.1 (certificato creato all'avvio con
  `rcgen`, che il driver accetta: è Dbnova stesso) e passa i byte da un TLS all'altro. Il driver
  vede una connessione cifrata e si comporta come senza tunnel (per esempio con
  `caching_sha2_password` manda la password dentro TLS). Ogni connessione sulla porta del tunnel,
  anche quella di KILL QUERY, passa dallo stesso controllo. "Obbligatoria" con un server senza TLS:
  la connessione si ferma prima dell'accesso; "Se disponibile": prosegue in chiaro (segnalato) solo
  se il server non offre TLS, mai dopo un TLS non riuscito. Con il tunnel il driver non passa mai
  a un socket locale (`prefer_socket` spento: altrimenti chiederebbe `@@socket` al server e
  rifarebbe l'accesso fuori dal tunnel).
- Il TLS di MongoDB (diretto e attraverso il tunnel), fatto con rustls, usa le autorità di
  certificazione del sistema (`rustls-native-certs`, lette una volta); se non si
  possono leggere, quelle incluse (`webpki-roots`), con una riga nel log.
- Chiave del server: prima l'impronta salvata nella connessione (`ssh.host_key`, il formato
  `SHA256:…` di OpenSSH); senza, il known_hosts dell'utente (`%USERPROFILE%\.ssh\known_hosts` su
  Windows, `~/.ssh/known_hosts` altrove; solo letto, mai scritto): nomi cifrati `|1|salt|hash`
  (HMAC-SHA1), `[host]:porta` per porte diverse dalla 22, modelli `*`/`?`, negazioni `!`,
  `@revoked`; le righe `@cert-authority` sono saltate. Chiave sconosciuta → finestra con tipo e
  impronta, salvata alla conferma; una chiave diversa dello stesso tipo (o revocata) → bloccato,
  non viene inviato nulla (nemmeno il nome utente). L'impronta salvata si toglie solo con
  "Dimentica chiave" (chiede conferma).
- Accesso: password, file di chiave privata (OpenSSH o PEM, anche cifrati; i `.ppk` di PuTTY sono
  rifiutati con le istruzioni per convertirli) o agente: la pipe di OpenSSH
  `\\.\pipe\openssh-ssh-agent` e poi Pageant su Windows, `SSH_AUTH_SOCK` su macOS/Linux; vengono
  provate tutte le chiavi dell'agente.
- Segreti: la password / passphrase SSH è `#[serde(skip)]` (mai in `connections.json` né nei file
  `.dbnova`, nemmeno in quelli protetti da password) e sta nell'archivio delle password come
  `connessione-<id>-ssh` (`<id>-ssh` nel file di Linux). Del file di chiave si tiene solo il
  percorso.
- Export/import `.dbnova`: le impostazioni del tunnel e la chiave del server accettata viaggiano,
  il segreto mai. Import da DBeaver: `configuration.handlers.ssh_tunnel` (nei file più vecchi
  `handlers` accanto) quando è `enabled`: `properties.host`, `port`, `authType`
  (PASSWORD/PUBLIC_KEY/AGENT), `keyPath`, `user` se scritto in chiaro (DBeaver di solito lo tiene
  nelle sue credenziali cifrate: allora viene segnalato come mancante). Server intermedi
  (`jumpServer.count`, `jumpServerN.host/port/name/authType/enabled`): le catene non sono
  supportate, viene importato il primo server della catena e il riepilogo dell'import dice di
  controllare la connessione. Due connessioni allo stesso host dietro server SSH diversi non sono
  duplicati.
- Errori per passaggio: "Server SSH non raggiungibile", "accesso rifiutato", "non permette di
  inoltrare" (AllowTcpForwarding), "Server SSH raggiungibile, ma il database non risponde da lì",
  poi gli errori del database. Provato con un server russh dentro i test (inoltro, accesso con
  password e con chiave cifrata, chiave cambiata/sconosciuta, server fermato, TLS nel tunnel), con
  un server MySQL finto (accesso native, caching_sha2 veloce e completo, cambio di metodo,
  compressione, saluto MariaDB, nome sbagliato, server senza TLS) e con server veri dietro un
  server SSH in Docker (MySQL 5.7.44 e 8.4.13, MariaDB 10.11.19 con `require_secure_transport`).
