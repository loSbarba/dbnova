Compila l'app con `cargo build --release` e, se la compilazione riesce, avvia l'anteprima da PowerShell:
`$env:DBNOVA_UPDATE_URL='http://127.0.0.1:9/nessun-aggiornamento'; Start-Process .\target\release\dbnova.exe`
Se la compilazione fallisce, dimmi l'errore in breve senza correggere nulla.
