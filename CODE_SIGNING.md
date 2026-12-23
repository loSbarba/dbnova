# Code signing policy

**Italiano** · [English](CODE_SIGNING.en.md)

**Politica di firma del codice di Dbnova.**

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

> Stato: la domanda a SignPath non è ancora stata presentata e le release non sono firmate. Questa pagina descrive come verranno firmate dopo l'approvazione.

## Cosa viene firmato

- L'installer per Windows `Dbnova-Setup-<versione>.exe` e il programma `dbnova.exe` che contiene.
- Solo file compilati da questo repository ([loSbarba/dbnova](https://github.com/loSbarba/dbnova)), con il workflow [`.github/workflows/release.yml`](.github/workflows/release.yml) su GitHub Actions, a partire da un tag di versione `vX.Y.Z`.
- Ogni richiesta di firma viene approvata a mano prima che il file venga firmato e pubblicato nelle [release di loSbarba/dbnova](https://github.com/loSbarba/dbnova/releases).

Le librerie di terze parti incluse nel programma non vengono firmate come codice di questo progetto. Le loro licenze sono in [THIRD-PARTY.md](THIRD-PARTY.md) e in Aiuto → Informazioni → Licenze di terze parti.

## Ruoli

| Ruolo | Chi |
|---|---|
| Autori (committers) | [Samuele Sbarbaro (@loSbarba)](https://github.com/loSbarba) |
| Revisori (reviewers) | [Samuele Sbarbaro (@loSbarba)](https://github.com/loSbarba) |
| Approvatori (approvers) | [Samuele Sbarbaro (@loSbarba)](https://github.com/loSbarba) |

L'account GitHub usa l'autenticazione a due fattori. Su SignPath verrà attivata insieme all'account.

## Privacy

Dbnova non trasferisce informazioni ad altri sistemi in rete, salvo nei casi seguenti, tutti voluti dall'utente o descritti qui:

- **Connessioni ai database:** Dbnova si collega solo ai server (ed eventualmente ai server SSH) che configuri tu.
- **Controllo degli aggiornamenti:** all'avvio, e quando scegli Aiuto → Cerca aggiornamenti, Dbnova scarica il file pubblico [`latest.json`](https://github.com/loSbarba/dbnova/releases/latest/download/latest.json) dalle release di [loSbarba/dbnova](https://github.com/loSbarba/dbnova/releases) su `github.com` per sapere se c'è una versione nuova. È una normale richiesta di download: non contiene dati sulle tue connessioni né sul tuo utilizzo, e GitHub riceve solo ciò che riceve da qualsiasi download (per esempio l'indirizzo IP). Il controllo all'avvio si disattiva in Preferenze → Generale → "Controlla gli aggiornamenti all'avvio": spento, all'avvio Dbnova non fa nessuna richiesta; Aiuto → Cerca aggiornamenti resta sempre disponibile.
- **Download dell'aggiornamento:** avviene solo quando lo chiedi dal messaggio di aggiornamento. Su Windows ("Aggiorna ora") Dbnova scarica l'installer dalla release, ne verifica lo SHA-256 con quello di `latest.json` e lo avvia; su macOS e Linux ("Scarica") apre il download nel browser.

Impostazioni, connessioni, script, cronologia e log restano sul tuo computer, nella cartella dei dati (vedi [Disinstallazione](#disinstallazione)). Le password sono salvate nell'archivio del sistema (Gestione credenziali di Windows, Portachiavi di macOS) o, su Linux, in un file cifrato nella cartella dei dati, che si può proteggere con una password principale. La funzione Aiuto → Copia diagnostica prepara un testo senza password né chiavi, con utenti, server e nomi di connessioni e database sostituiti da segnaposto: te lo mostra prima, lo copi o lo salvi tu e lo invii solo se vuoi.

Servizi di terze parti usati:
- GitHub, per scaricare gli aggiornamenti: [GitHub Privacy Statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement).

## Disinstallazione

La disinstallazione toglie il programma e lascia i dati, così reinstallando non si perde niente. Per togliere anche quelli cancella la cartella dei dati e le password salvate.

- **Windows:** Impostazioni → App → App installate → Dbnova → Disinstalla (oppure Pannello di controllo → Programmi e funzionalità). I dati sono in `%APPDATA%\dbnova`; le password in Gestione credenziali → Credenziali di Windows, alle voci di Dbnova.
- **macOS:** trascina Dbnova da Applicazioni al Cestino. I dati sono in `~/Library/Application Support/dbnova`; le password nel Portachiavi, alle voci "Dbnova".
- **Linux:** per il pacchetto `.deb`, `sudo apt remove dbnova`. Per il `.tar.gz`, che `install.sh` installa solo per il tuo utente, cancella i file che ha copiato:
  `rm ~/.local/bin/dbnova ~/.local/share/applications/dbnova.desktop ~/.local/share/icons/hicolor/1024x1024/apps/dbnova.png`.
  I dati, password cifrate comprese, sono in `~/.config/dbnova` (o in `$XDG_CONFIG_HOME/dbnova`).

## Verificare la firma

Su Windows, tasto destro sul file → Proprietà → Firme digitali: il firmatario deve essere **SignPath Foundation**.
