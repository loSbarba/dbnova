#!/bin/sh
# Avvia tools/controllo-pubblico.ps1 con PowerShell 7 (pwsh, anche su macOS e Linux) o, su
# Windows, con Windows PowerShell. Senza PowerShell il commit si blocca: meglio che saltare il controllo.
script="$(git rev-parse --show-toplevel)/tools/controllo-pubblico.ps1" || exit 1
for ps in pwsh powershell.exe; do
    if command -v "$ps" >/dev/null 2>&1; then
        exec "$ps" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$script" "$@"
    fi
done
echo "controllo-pubblico: PowerShell non trovato (installa pwsh), commit bloccato." >&2
exit 1
