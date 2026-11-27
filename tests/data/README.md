# Dati di test

`sample-cert.pem` e `sample-key.pem` sono un certificato autofirmato (CN `db.example.test`,
O `Dbnova test`) e la sua chiave privata, **generati solo per i test** di `src/db/tls.rs` e per la
demo `--demo cert-dialog`. Non proteggono nulla e non vanno usati altrove.

`test-ca.pem` è un'autorità di certificazione di prova (CN `Dbnova test CA`), e
`test-server-cert.pem` / `test-server-key.pem` sono un certificato da lei firmato per
`db.example.test` e `127.0.0.1` con la sua chiave privata (PKCS#8): **generati solo per i test**
di `src/db/mysql_tls.rs` (server MySQL finto) e per quelli con server veri in `src/db/it.rs`
(MySQL/MariaDB dietro il tunnel SSH). La chiave dell'autorità non è stata conservata. Non
proteggono nulla e non vanno usati altrove.

Non aggiungere commenti dentro i file `.pem`: i test li leggono prendendo come base64 tutte le
righe tranne quelle `-----BEGIN/END-----`.
