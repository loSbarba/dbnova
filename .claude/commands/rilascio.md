Prepara e avvia il rilascio di Dbnova. Argomenti: $ARGUMENTS (versione, es. 0.8.1; se manca proponi la prossima patch).

1. Controlli: sei sul ramo main, nessuna modifica non committata, main allineato con origin, il tag vX.Y.Z non esiste né in locale né su origin. Se qualcosa non va, fermati e dimmelo.
2. Esegui cargo test. Se fallisce, fermati.
3. Leggi i commit dall'ultimo tag (o dall'inizio se non ce ne sono) e la sezione "Non rilasciato" di CHANGELOG.md. Proponimi:
   - la sezione di CHANGELOG.md per la nuova versione (Novità, Miglioramenti, Correzioni, Sicurezza), in italiano, comprensibile anche a chi non è tecnico;
   - la frase del tag: una o due frasi brevi per il popup di aggiornamento, in italiano e in inglese (americano, stesso contenuto e stesso tono: la vede chi usa Dbnova in inglese).
   Aspetta che le approvi o le modifichi.
4. Sposta le voci approvate da "Non rilasciato" alla nuova sezione con la data di oggi, porta la versione in Cargo.toml a X.Y.Z, aggiorna Cargo.lock con una build, fai il commit "Versione X.Y.Z" senza righe di attribuzione.
5. Mostrami il riepilogo (versione, frase del tag nelle due lingue, sezione del changelog, commit che usciranno) e chiedimi conferma esplicita prima di fare push e tag.
6. Solo dopo il mio sì: git push origin main, git tag -a vX.Y.Z -m "<frase approvata>" -m "EN: <frase inglese approvata>", git push origin vX.Y.Z. La frase inglese va in fondo, su una riga che inizia con "EN: ": rilascio.sh la separa e la mette in notes_en di latest.json. Prima del push controlla il messaggio con git tag -l --format='%(contents)' vX.Y.Z.
7. Se gh è installato e autenticato, segui con gh run watch l'esecuzione "Rilascio" partita dal tag. Se il job macOS fallisce per "not acquired by Runner" o problemi di capacità, chiedimi se rilanciare i job falliti (gh run rerun --failed). Per qualsiasi altro errore, mostrami le righe rilevanti del log e fermati.
8. A rilascio pubblicato, con gh release view vX.Y.Z --repo loSbarba/dbnova verifica che sia la release "latest", che abbia exe, dmg, tar.gz, deb e latest.json, che latest.json (https://github.com/loSbarba/dbnova/releases/latest/download/latest.json) riporti la versione giusta, notes in italiano, notes_en in inglese e gli url di loSbarba/dbnova e che la descrizione contenga la sezione del changelog e il link "Code signing policy". Dimmi l'esito.
Non cancellare né spostare tag e non modificare release senza chiedermelo.
