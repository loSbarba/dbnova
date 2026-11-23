# Dati di test

`sample-cert.pem` e `sample-key.pem` sono un certificato autofirmato (CN `db.example.test`,
O `Dbnova test`) e la sua chiave privata, **generati solo per i test** di `src/db/tls.rs` e per la
demo `--demo cert-dialog`. Non proteggono nulla e non vanno usati altrove.

Non aggiungere commenti dentro i file `.pem`: i test li leggono prendendo come base64 tutte le
righe tranne quelle `-----BEGIN/END-----`.
