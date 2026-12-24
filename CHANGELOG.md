# Registro delle modifiche

Qui ci sono tutte le modifiche di Dbnova che si notano usando l'app, dalla più recente.
Il formato segue [Keep a Changelog](https://keepachangelog.com/it/1.1.0/) e le versioni seguono il
[versionamento semantico](https://semver.org/lang/it/). Le scorciatoie sono indicate con Ctrl: su
macOS si usa Cmd.

Le versioni pubblicate si scaricano da
[loSbarba/dbnova](https://github.com/loSbarba/dbnova/releases).

## [Non rilasciato]

## [0.9.0] - 2026-12-24

### Novità
- Dbnova è disponibile anche in inglese. La lingua si sceglie in Preferenze > Generale, "Lingua /
  Language" (Automatica, Italiano, English), e cambia subito, senza riavviare. Chi usa già Dbnova
  resta in italiano; nelle nuove installazioni Dbnova è in italiano se il sistema è in italiano, in
  inglese negli altri casi.

### Miglioramenti
- Snippet: il punto in cui finisce il cursore si può scrivere sia `${cursore}` sia `${cursor}`.
- macOS: il file `.dmg` contiene solo Dbnova e la cartella "Applications" su cui trascinarlo. Le
  istruzioni per la prima apertura valgono anche per macOS 15 e successivi, dove
  "tasto destro > Apri" non basta più.

### Correzioni
- Quando c'è una cosa sola i testi sono al singolare: "1 riga", "1 modifica in sospeso", "Fatto: 1
  istruzione eseguita", "Importa 1 riga", "1 connessione" e così via. I riepiloghi con più numeri
  sono scritti come elenco ("Righe modificate: 1, aggiunte: 0, eliminate: 0").
- Nuova connessione: anche i gruppi dei database nella colonna a sinistra sono in italiano (Tutti,
  Popolari, Analitici, File, Incorporati, Serie temporali, Ricerca full-text).
- Il tasto Canc con una connessione selezionata nell'albero chiede "Eliminare la connessione?",
  come indicato nel menu Modifica: prima non faceva niente.
- macOS: le finestre di sistema, come quelle per aprire e salvare un file, seguono la lingua del Mac
  (italiano, oppure inglese per tutte le altre lingue) invece di essere sempre in italiano.

### Sicurezza
- Aiuto > Copia diagnostica: nelle ultime righe del log anche il server e l'utente del tunnel SSH e i
  percorsi della chiave SSH, del certificato CA e della chiave pubblica del server sono sostituiti
  (`<host-1>`, `<utente>`, `<file-1>`), come già succedeva per host, utenti e database. Se hai
  inviato una diagnostica con una connessione in tunnel SSH, quei nomi si potevano leggere: le
  password no.

## [0.8.5] - 2026-12-09

### Miglioramenti
- Aprendo una tabella e cliccando su una cella, il pannello Valore non si apre più da solo
  coprendo parte della griglia: è chiuso finché non premi "Pannello valore". Se lo apri resta
  aperto in tutte le tabelle, anche dopo il riavvio, finché non lo richiudi. Il pulsante ha
  un'icona come gli altri della barra e resta evidenziato mentre il pannello è aperto.

### Correzioni
- L'albero delle connessioni è tutto in italiano: le cartelle si chiamano "Viste", "Trigger" e,
  su PostgreSQL, "Sequenze" al posto di "Views", "Table Triggers", "Triggers" e "Sequences".
  Anche l'albero dei server MySQL, PostgreSQL e SQL Server ha le cartelle "Database", "Utenti",
  "Amministrazione" e "Informazioni di sistema", le voci al loro interno "Sessioni", "Stato
  globale", "Variabili globali", "Privilegi degli utenti" e così via, e i comandi "Crea nuovo
  utente…" ed "Elimina utente…".
- Con la finestra non molto larga, la scheda di una tabella non esce più dal pannello: la riga con
  la connessione e il Filtro si restringe (o il Filtro passa sotto), la barra in basso va a capo
  con tutti i pulsanti visibili, compresi "Pannello valore" e "Ripristina", e il diagramma si
  apre già tutto dentro il pannello, rimpicciolito se serve (fino al 70%: oltre si scorre).
- Con la scheda di una tabella stretta, l'avviso delle modifiche non salvate non copre più i
  pulsanti Proprietà / Dati / Diagramma: si accorcia ("● 2 non salvate", il testo intero passando
  sopra con il mouse) o, se non c'è posto, resta solo il conteggio in fondo alla scheda.

## [0.8.4] - 2026-12-01

### Novità
- Preferenze > Generale, "Controlla gli aggiornamenti all'avvio": attivo come prima; se lo spegni,
  all'avvio Dbnova non fa nessuna richiesta a GitHub. Aiuto > Cerca aggiornamenti funziona sempre.
  Anche l'ultima pagina dell'installer per Windows lo ricorda.
- Aiuto > Informazioni ha il link "Code signing policy": come vengono firmati i file di Dbnova, chi
  approva le firme e quali dati escono dal computer (oltre alle connessioni ai database che
  configuri tu, solo il controllo degli aggiornamenti e il download quando lo accetti).

### Miglioramenti
- Le versioni nuove ora si pubblicano e si scaricano da
  [github.com/loSbarba/dbnova/releases](https://github.com/loSbarba/dbnova/releases), lo stesso
  posto del codice: lì Dbnova controlla gli aggiornamenti e lì porta il pulsante della pagina delle
  versioni. Le copie già installate ricevono questa versione dal vecchio indirizzo e da lì in poi
  usano il nuovo, senza fare niente.

## [0.8.3] - 2026-11-27

### Miglioramenti
- Finestra della connessione, "Connetti tramite: Host / URL": passando a URL, il campo mostra
  l'indirizzo fatto dai campi già compilati (server, porta, database, utente e, per MongoDB, anche
  database di autenticazione, replica set, TLS…), senza la password, che resta nel suo campo.
  Passando a Host, i campi si compilano leggendo l'indirizzo; le opzioni di cifratura, certificati
  e timeout scritte nell'indirizzo passano nella scheda Avanzate. Se l'indirizzo contiene parti
  che i campi non sanno rappresentare (per esempio più server o `mongodb+srv://`), la finestra
  resta su URL ed elenca quelle parti, così non si perde niente. Vale per MySQL, MariaDB,
  PostgreSQL, SQL Server e MongoDB; l'anteprima dell'indirizzo in modalità Host è la stessa.
- Pannello sinistro più semplice: sparisce la scheda "Progetti", che mostrava solo dati fissi;
  resta l'elenco delle connessioni con i pulsanti nuova connessione e nuova cartella. Il pannello
  "File" diventa "Script": elenca subito gli script salvati (doppio clic per aprirli), ha in alto
  i pulsanti per un nuovo script, per aprire la cartella degli script e per aggiornare l'elenco,
  e in fondo la riga "Dashboard" che apre la dashboard della connessione selezionata. Spariscono
  "Bookmarks", "Diagrams" e la colonna "DataSource", che non facevano niente. Il pannello parte
  più basso, così con la finestra piccola l'elenco delle connessioni ha più spazio. In Finestra la
  voce "File" si chiama ora "Script".

### Correzioni
- Pannello Snippet: l'abbreviazione (del, ins, sel…) e il titolo accanto stanno sulla stessa riga
  di scrittura, invece dell'abbreviazione un po' più in alto.
- Le etichette degli ambienti (PROD, TEST, STAGING e quelle personalizzate) hanno il testo
  centrato in altezza, nell'elenco delle connessioni, nella barra di stato, nella finestra della
  connessione e nelle altre finestre. Lo stesso per le sigle nei riquadri dei database senza logo
  (per esempio RS, AP).
- Elenco delle connessioni: per una connessione dentro una cartella, la striscia colorata
  dell'ambiente sta ora subito prima della sua freccia, al rientro della riga, invece che sul bordo
  del pannello: si vede che la connessione è dentro la cartella.
- SQL Server con "Connetti tramite: URL": una password che contiene `}`, che inizia con `=`,
  con virgolette o con spazi all'inizio o alla fine non impedisce più di collegarsi; una password
  scritta tra virgolette nel testo di connessione (`Password="…"`) viene letta per intero e
  spostata nell'archivio delle password come le altre.

## [0.8.2] - 2026-11-27

### Novità
- MySQL e MariaDB: nelle impostazioni Avanzate si può indicare il file della chiave pubblica del
  server, usato al posto di quella mandata dal server quando la connessione non è cifrata.

### Miglioramenti
- MongoDB riconosce anche le autorità di certificazione installate nel sistema (per esempio
  quelle aziendali), come gli altri database.

### Correzioni
- Dbnova non si apre più due volte: se lo avvii mentre è già aperto, torna in primo piano la
  finestra che c'è (anche se era ridotta a icona) invece di aprirne una seconda. Prima le due
  finestre salvavano le stesse connessioni, schede, snippet e cronologia e potevano cancellare
  l'una le modifiche dell'altra. Uno script `.sql` o un file di connessioni `.dbnova` dati a Dbnova
  all'avvio (su Windows con "Apri con" o trascinandoli sull'icona; su tutti i sistemi dalla riga
  di comando) si aprono nella finestra già aperta: lo script in un nuovo editor, le connessioni
  nella finestra di importazione.
- MongoDB: un server che risponde con un documento annidato in modo esagerato non fa più
  chiudere Dbnova (la risposta viene rifiutata con un errore).
- MongoDB, vista a tabella: modificare o eliminare un documento il cui `_id` è un testo che
  somiglia a un altro valore (per esempio `ObjectId("…")` o `{…}`) non può più colpire un altro
  documento: il documento viene cercato con il suo `_id` originale.
- "Modifica vista" non fa più chiudere Dbnova quando la definizione della vista inizia con
  lettere accentate o con un commento; i commenti prima di CREATE restano al loro posto.
- Le date di un certificato TLS scritte in modo anomalo non fanno più chiudere Dbnova quando si
  apre la finestra del certificato.

### Sicurezza
- Le password delle connessioni non finiscono più in chiaro nel file delle impostazioni. Su
  Linux, se è impostata una password principale non ancora inserita, Dbnova la chiede subito e
  intanto tiene la nuova password solo in memoria; se l'archivio delle password non risponde
  (su qualsiasi sistema), la password vale solo finché Dbnova resta aperto e compare un avviso.
  Le password rimaste in chiaro da versioni precedenti vengono spostate nell'archivio appena si
  può e tolte dal file.
- Il file delle impostazioni, quello delle schede aperte e quello degli snippet su macOS e Linux
  sono leggibili solo dal tuo utente e vengono sostituiti in un solo passaggio (un'interruzione
  a metà salvataggio non li lascia rovinati).
- Le nuove connessioni MySQL, MariaDB e PostgreSQL verso un altro computer hanno la cifratura
  "Obbligatoria", con il controllo del certificato. Le connessioni esistenti restano come sono.
- MySQL e MariaDB: con la cifratura "Se disponibile", verso un altro computer Dbnova non continua
  più da solo senza cifratura (qualcuno sulla rete poteva bloccarla per leggere la password):
  si ferma prima di inviare nome utente e password e chiede se continuare in chiaro, solo per
  questa volta (fino alla chiusura di Dbnova) o sempre per quella connessione. Verso il tuo
  computer e attraverso il tunnel SSH non cambia niente.
- PostgreSQL: lo stesso con la cifratura "Se disponibile" verso un altro computer. Prima, se la
  cifratura non riusciva, Dbnova riprovava da solo senza cifratura e il server (o chi si
  fingeva il server) poteva farsi mandare la password leggibile; ora chiede prima.
- MySQL e MariaDB attraverso il tunnel SSH: il certificato del server ora viene controllato, nome
  compreso, sulla stessa connessione con cui Dbnova accede; prima il nome veniva controllato su
  una connessione di prova separata, e la connessione usata per fermare una query (Annulla) non
  controllava niente. Con la cifratura "Obbligatoria" un server senza cifratura viene rifiutato
  prima di inviare nome utente e password; con "Se disponibile" un errore di cifratura ora ferma
  la connessione invece di proseguire in chiaro.
- Tunnel SSH: la porta locale del tunnel accetta solo le connessioni di Dbnova; altri programmi
  o altri utenti dello stesso computer non possono più usarla per raggiungere il database con il
  tuo accesso SSH.
- PostgreSQL, "Crea nuovo user": la password del nuovo utente parte già cifrata (SCRAM-SHA-256,
  md5 per PostgreSQL 9), quindi non finisce più in chiaro nei log del server.
- Esporta connessioni senza password: per PostgreSQL non escono più nemmeno le password scritte
  nell'indirizzo come `?password=…` o come `password=…` (forma chiave=valore), né la passphrase
  della chiave (`sslpassword`). Queste password ora vengono anche spostate nell'archivio cifrato
  come le altre, invece di restare nel file delle impostazioni.
- Cronologia delle query: vengono nascoste anche le password scritte come `SET PASSWORD FOR … =
  '…'`, `OLD_PASSWORD`, `SOURCE_PASSWORD`/`MASTER_PASSWORD`, `IDENTIFIED BY '…' REPLACE '…'` e
  `password=…` dentro le stringhe di connessione. Su macOS e Linux il file della cronologia è
  leggibile solo dal tuo utente.
- SQL Server: quando duplichi una tabella o ne modifichi la struttura, i tipi di dato creati
  dagli utenti del database vengono scritti tra parentesi quadre, così un nome di tipo scelto
  apposta non può aggiungere altre istruzioni. In tutti i database l'editor della struttura
  rifiuta un tipo con `;`, commenti o parentesi non bilanciate.
- MongoDB: eliminare o svuotare un database o una raccolta con un nome strano (per esempio che
  finisce con `;`) non può più agire su un altro database con un nome simile; per i nomi che i
  comandi non rileggono uguali l'operazione viene rifiutata.
- "Esporta tutto": un database, uno schema o una tabella con un nome come `..` non può più far
  scrivere i file fuori dalla cartella scelta (questi nomi diventano `_`).

## [0.8.1] - 2026-11-23

### Miglioramenti
- Le Preferenze sono divise in sezioni (Generale, Formattazione, Schede, Cronologia, Protezioni,
  Password), scelte dall'elenco a sinistra.
- Finestra per una nuova connessione più ordinata: tra i database "in arrivo" restano solo quelli
  previsti (Oracle, Cassandra, Elasticsearch e Redis) e MongoDB mostra solo le versioni
  supportate (2.6+).

### Correzioni
- Le Preferenze non escono più dallo schermo: prima, con la finestra di Dbnova bassa, la parte
  sulle password delle connessioni restava nascosta e non si poteva scorrere.
- Con la finestra di Dbnova piccola, la finestra per una nuova connessione (con le sue schede) e
  quelle di importazione ed esportazione restano intere: il contenuto scorre e i pulsanti si
  vedono sempre. Anche l'editor della struttura di una tabella non esce più dalla sua scheda.

## [0.8.0] - 2026-11-22

### Novità
- Formattazione dell'SQL (Ctrl+Maiusc+F).
- Snippet: frammenti di codice da riusare negli editor.
- Cronologia delle query (Ctrl+Maiusc+H).
- Palette comandi (Ctrl+P) per trovare ed eseguire qualsiasi azione dei menu.
- Connessioni tramite tunnel SSH.
- Aiuto > Copia diagnostica, per segnalare un problema senza dati personali.

### Miglioramenti
- Su Debian e Ubuntu gli aggiornamenti usano il pacchetto .deb.
- "Apri editor SQL" (F3) riapre l'editor della connessione, distinto da "Nuovo script SQL" (Ctrl+]).
- Esegui e Formatta sono attivi solo quando si è in un editor.

## [0.7.1] - 2026-11

### Miglioramenti
- Nomi lunghi leggibili anche nel diagramma e nell'autocompletamento.
- Le tabelle SQL si aprono nella vista a griglia.
- L'ambiente di ogni connessione è indicato da un'etichetta invece che da un pallino.

## [0.7.0] - 2026-11

### Novità
- Creazione e modifica di tabelle, indici, chiavi esterne, viste, schemi, database e collezioni
  MongoDB, con l'anteprima dell'SQL prima di applicare.
- Nuova finestra Informazioni.

## [0.6.1] - 2026-11

### Novità
- Le licenze delle librerie di terze parti si leggono nell'app.

### Correzioni
- Connessioni a localhost funzionanti anche con i database in Docker.
- Messaggi di errore in italiano.
- Riconnessione automatica se il database si spegne e torna disponibile.

### Sicurezza
- Verifica dei certificati TLS attiva in modo predefinito.
- Escape corretto delle stringhe in PostgreSQL.
- Nessun crash con server MongoDB malevoli.

## [0.6.0] - 2026-11

### Novità
- Ambiente per ogni connessione (produzione, test…).
- Connessioni in sola lettura e conferma prima delle istruzioni rischiose.
- Ripristino delle schede aperte all'avvio.
- Annullamento delle query e limite di tempo.
- Import delle connessioni da DBeaver.
- Tema automatico, chiaro o scuro come il sistema.

## [0.5.x] - 2026-11

### Novità
- Password cifrate, cartelle per le connessioni, export/import in file .dbnova, nomi lunghi
  leggibili ed esito chiaro del test di connessione.

## [0.4.x] - 2026-11

### Novità
- Versioni per macOS e Linux e loghi dei database.

## [0.3.x] - 2026-11

### Novità
- Aggiornamento automatico e log; corretto il crash all'avvio con alcuni driver grafici Intel.
