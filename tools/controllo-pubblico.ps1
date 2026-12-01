# Controllo dei dati privati prima di pubblicare (hook in .githooks, vedi CLAUDE.md > Repository pubblico).
#
#   tools/controllo-pubblico.ps1                   righe aggiunte dei file in stage (hook pre-commit)
#   tools/controllo-pubblico.ps1 -Messaggio <file> messaggio di commit (hook commit-msg)
#   tools/controllo-pubblico.ps1 -Tutti            tutti i file versionati, per intero
#
# Blocca (esce con 1) se trova:
#   - un termine di .claude/termini-privati.txt (file locale, non versionato; un termine per riga,
#     # per i commenti), senza distinzione tra maiuscole e minuscole, anche nei nomi dei file;
#   - token GitHub (ghp_..., gho_..., github_pat_...);
#   - chiavi private PEM/OpenSSH fuori da tests/data;
#   - password=... (anche passwd= e pwd=) con un valore che non sembra un segnaposto;
#   - percorsi C:\Users\<nome> (o /c/Users/<nome>) con un nome diverso da "utente";
#   - file che non si pubblicano: dist/, shots/, target/, log, file della cartella dati, export .dbnova.
# Stampa solo file e riga, mai il testo trovato.
#
# Una riga che contiene "controllo-pubblico:ok" salta i controlli di segreti e percorsi (per dati
# di test inventati); il controllo dei termini privati vale sempre.
#
# Solo caratteri ASCII: Windows PowerShell 5.1 legge gli script senza BOM come ANSI.

[CmdletBinding()]
param(
    [string]$Messaggio,
    [switch]$Tutti
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3

$utf8 = [Text.UTF8Encoding]::new($false)
try { [Console]::OutputEncoding = $utf8 } catch { }
$OutputEncoding = $utf8

if ($Messaggio) { $Messaggio = (Resolve-Path -LiteralPath $Messaggio).Path }
$root = git rev-parse --show-toplevel
if ($LASTEXITCODE -ne 0) { exit 1 }
Set-Location -LiteralPath $root

# --- termini privati -------------------------------------------------------------------------

$fileTermini = Join-Path $root '.claude/termini-privati.txt'
$termini = @()
if (Test-Path -LiteralPath $fileTermini) {
    $termini = @(Get-Content -LiteralPath $fileTermini -Encoding UTF8 |
        ForEach-Object { $_.Trim() } |
        Where-Object { $_ -and -not $_.StartsWith('#') })
} else {
    Write-Host 'controllo-pubblico: .claude/termini-privati.txt non trovato, controllo dei termini saltato'
}

# --- regole ----------------------------------------------------------------------------------

$reToken = [regex]'\b(?:gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{40,})'
$reChiave = [regex]'-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----'
$rePassword = [regex]'(?i)(?:password|passwd|pwd)=[\\''"`]*(?<v>[^\s;&,)\\''"`]+)'
$rePercorso = [regex]'(?i)(?:\b[a-z]:|(?<![\w.])/[a-z])(?:\\{1,2}|/)users(?:\\{1,2}|/)(?<n>[^\\/\s"''`<>|:*?]+)'
$okMarcatore = 'controllo-pubblico:ok'
$puntini = [string][char]0x2026

# file che non vanno mai nel repository: [regex, motivo]
$fileVietati = @(
    @('^(?:dist|shots|target|\.cargo)/', 'cartella locale (dist, shots, target, .cargo)'),
    @('\.log$', 'file di log'),
    @('(?:^|/)(?:connections\.json|session\.json|history\.db|snippets\.json|passwords\.key|data-sources\.json)$', 'file della cartella dati'),
    @('\.dbnova$', 'export di connessioni'),
    @('^\.claude/(?:termini-privati\.txt|settings\.local\.json)$', 'file locale di Claude Code')
)

# valori di password=... che sono chiaramente finti
$paroleFinte = @('segreta', 'segreto', 'secret', 'password', 'passwd', 'pwd', 'changeme', 'example',
    'esempio', 'test', 'prova', 'finta', 'finto', 'fake', 'dummy', 'placeholder', 'redacted', 'xxx', 'xxxx')

function Test-Segnaposto([string]$v) {
    if ($v.Length -le 2) { return $true }
    if ($v -match '^(?:\*|\.\.\.|<|\$|\{|%|\[)' -or $v.StartsWith($puntini)) { return $true }
    $parola = ($v -replace '[\d_-]+$', '').ToLowerInvariant()
    return $paroleFinte -contains $parola
}

$trovati = [System.Collections.Generic.List[string]]::new()
function Add-Trovato([string]$dove, [string]$motivo) { $trovati.Add("  ${dove}: $motivo") }

function Test-Termini([string]$testo) {
    foreach ($t in $termini) {
        if ($testo.IndexOf($t, [StringComparison]::OrdinalIgnoreCase) -ge 0) { return $true }
    }
    return $false
}

# $file: percorso nel repository ('' per il messaggio di commit); $dove: "file:riga"
function Test-Riga([string]$file, [string]$dove, [string]$riga) {
    if (Test-Termini $riga) { Add-Trovato $dove 'termine privato' }
    if ($riga.Contains($okMarcatore)) { return }
    if ($reToken.IsMatch($riga)) { Add-Trovato $dove 'token GitHub' }
    if ($reChiave.IsMatch($riga) -and -not $file.StartsWith('tests/data/')) {
        Add-Trovato $dove 'chiave privata fuori da tests/data'
    }
    foreach ($m in $rePassword.Matches($riga)) {
        if (-not (Test-Segnaposto $m.Groups['v'].Value)) { Add-Trovato $dove 'password= con un valore che non e un segnaposto'; break }
    }
    foreach ($m in $rePercorso.Matches($riga)) {
        $nome = $m.Groups['n'].Value.TrimEnd('.', ',', ';', ')', ']')    # punteggiatura dopo il nome
        if ($nome -notmatch '^(?:utente|public|default)$' -and $nome -notmatch '^[<%${*.]' -and -not $nome.StartsWith($puntini)) {
            Add-Trovato $dove 'percorso C:\Users\<nome> diverso da C:\Users\utente'; break
        }
    }
}

function Test-NomeFile([string]$file) {
    if (Test-Termini $file) { Add-Trovato $file 'termine privato nel nome del file' }
    foreach ($v in $fileVietati) {
        if ($file -match $v[0]) { Add-Trovato $file "non va pubblicato ($($v[1]))"; break }
    }
}

# --- controllo -------------------------------------------------------------------------------

if ($Messaggio) {
    $n = 0
    foreach ($riga in [IO.File]::ReadAllLines($Messaggio, $utf8)) {
        $n++
        if ($riga -match '^# -+ >8 -+$') { break }    # git commit -v: da qui in giu il diff
        if ($riga.StartsWith('#')) { continue }       # commenti di git
        Test-Riga '' "messaggio di commit:$n" $riga
    }
} elseif ($Tutti) {
    foreach ($file in @(git -c core.quotepath=off ls-files)) {
        Test-NomeFile $file
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { continue }
        $byte = [IO.File]::ReadAllBytes((Join-Path $root $file))
        if ([Array]::IndexOf($byte, [byte]0, 0, [Math]::Min($byte.Length, 8000)) -ge 0) { continue }  # binario
        $n = 0
        foreach ($riga in $utf8.GetString($byte) -split "`r?`n") {
            $n++
            Test-Riga $file "${file}:$n" $riga
        }
    }
} else {
    foreach ($file in @(git -c core.quotepath=off diff --cached --name-only --diff-filter=ACMR)) {
        Test-NomeFile $file.Trim('"')
    }
    # solo le righe aggiunte; -U0: niente contesto, i numeri di riga vengono dagli @@
    $diff = @(git -c core.quotepath=off diff --cached --no-color --no-ext-diff -U0 --diff-filter=ACMR)
    if ($LASTEXITCODE -ne 0) { exit 1 }
    $file = $null; $n = 0; $intestazione = $false
    foreach ($l in $diff) {
        if ($l.StartsWith('diff --git ')) { $intestazione = $true; $file = $null; continue }
        if ($l.StartsWith('@@')) {
            $intestazione = $false
            if ($l -match '^@@ -\S+ \+(\d+)') { $n = [int]$Matches[1] }
            continue
        }
        if ($intestazione) {
            if ($l.StartsWith('+++ ')) {
                $p = $l.Substring(4).TrimEnd("`t").Trim('"')    # git aggiunge un tab ai nomi con spazi
                $file = if ($p.StartsWith('b/')) { $p.Substring(2) } else { $null }
            }
            continue
        }
        if ($null -ne $file -and $l.StartsWith('+')) {
            Test-Riga $file "${file}:$n" $l.Substring(1)
            $n++
        }
    }
}

if ($trovati.Count -gt 0) {
    $err = [Console]::Error
    $err.WriteLine('controllo-pubblico: possibili dati privati o segreti, commit bloccato.')
    foreach ($t in $trovati) { $err.WriteLine($t) }
    $err.WriteLine('Toglili e riprova (regole in CLAUDE.md > Repository pubblico). Dati di test inventati:')
    $err.WriteLine("usa valori segnaposto o aggiungi '$okMarcatore' alla riga (non vale per i termini privati).")
    exit 1
}
exit 0
