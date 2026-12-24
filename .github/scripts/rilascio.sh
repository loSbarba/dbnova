#!/usr/bin/env bash
# Passaggi del rilascio automatico (.github/workflows/release.yml) sulla release di
# questo repository (loSbarba/dbnova). Usa solo curl e jq, così gira uguale su Linux, macOS e Windows (Git Bash).
#
#   prepara                          controlla tag, note e CHANGELOG.md, trova o crea la release draft
#                                    (descrizione: note del tag, sezione di CHANGELOG.md, installazione,
#                                    codice sorgente; scrive version, tag, prova, release_id, notes e
#                                    notes_en in GITHUB_OUTPUT)
#   carica FILE...                   carica i file nella draft RELEASE_ID (sostituisce quelli con lo stesso nome)
#   pubblica                         scarica i file dalla draft, crea e verifica latest.json, lo carica
#                                    e, se non è una prova, pubblica la release come "latest"
#   latest-json DIR VERSIONE         stampa latest.json per i file in DIR (note dalle variabili
#                                    NOTES e NOTES_EN; senza la seconda non c'è "notes_en")
#   verifica-latest FILE DIR VERSIONE [ELENCO]
#                                    controlla latest.json: chiavi, url, file della release (ELENCO, un nome
#                                    per riga; se manca, i file in DIR) e sha256 dei file in DIR
#
# Variabili: GH_TOKEN (il GITHUB_TOKEN del workflow), RELEASES_REPO (il repository delle release,
# predefinito GITHUB_REPOSITORY, poi loSbarba/dbnova) e quelle di GitHub Actions. Il token non viene mai stampato.
set -euo pipefail

REPO="${RELEASES_REPO:-${GITHUB_REPOSITORY:-loSbarba/dbnova}}"
API="https://api.github.com/repos/$REPO"
UPLOADS="https://uploads.github.com/repos/$REPO"
# gli url di latest.json puntano sempre all'ultima release pubblicata
BASE_URL="https://github.com/$REPO/releases/latest/download"

die() { echo "::error::$*" >&2; exit 1; }

sha() {   # sha256 in minuscolo (sha256sum su Linux e Git Bash, shasum su macOS)
    if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

need_tools() {
    command -v jq >/dev/null || die "Serve jq per parlare con l'API di GitHub"
    command -v curl >/dev/null || die "Serve curl per parlare con l'API di GitHub"
    [ -n "${GH_TOKEN:-}" ] || die "Manca il token per GitHub (GH_TOKEN)"
}

# api METODO PERCORSO|URL [argomenti curl...]: stampa la risposta; se non è 2xx stampa l'errore
# di GitHub (non contiene il token) e restituisce 1.
api() {
    local method=$1 url=$2
    shift 2
    case "$url" in http*) ;; *) url="$API$url" ;; esac
    local out code
    out=$(mktemp)
    if ! code=$(curl -sS -X "$method" -o "$out" -w '%{http_code}' \
        -H "Authorization: Bearer $GH_TOKEN" \
        -H "Accept: application/vnd.github+json" \
        -H "X-GitHub-Api-Version: 2022-11-28" \
        "$@" "$url"); then
        echo "Richiesta $method $url non riuscita (rete)" >&2
        rm -f "$out"
        return 1
    fi
    if [ "${code:0:1}" != 2 ]; then
        echo "GitHub ha risposto $code a $method $url:" >&2
        cat "$out" >&2
        echo >&2
        rm -f "$out"
        return 1
    fi
    cat "$out"
    rm -f "$out"
}

# api_json METODO PERCORSO JSON
api_json() { api "$1" "$2" -H "Content-Type: application/json" --data "$3"; }

# tutte le release (anche le draft) come un unico array JSON, solo i campi che servono
list_releases() {
    local page=1 all='[]' chunk n
    while :; do
        chunk=$(api GET "/releases?per_page=100&page=$page") || return 1
        all=$(printf '%s\n%s' "$all" "$chunk" | jq -s '.[0] + (.[1] | map({id, tag_name, name, draft}))')
        n=$(jq length <<<"$chunk")
        [ "$n" -lt 100 ] && break
        page=$((page + 1))
    done
    printf '%s' "$all"
}

# i file di una versione, nell'ordine di latest.json
exe_name() { echo "Dbnova-Setup-$1.exe"; }
dmg_name() { echo "Dbnova-$1-macos.dmg"; }
tgz_name() { echo "Dbnova-$1-linux-x86_64.tar.gz"; }
deb_name() { echo "dbnova_$1_amd64.deb"; }
expected_files() { exe_name "$1"; dmg_name "$1"; tgz_name "$1"; deb_name "$1"; }

content_type() {
    case "$1" in
        *.exe) echo "application/vnd.microsoft.portable-executable" ;;
        *.dmg) echo "application/x-apple-diskimage" ;;
        *.tar.gz) echo "application/gzip" ;;
        *.deb) echo "application/vnd.debian.binary-package" ;;
        *.json) echo "application/json" ;;
        *) echo "application/octet-stream" ;;
    esac
}

cargo_version() {
    grep -m1 -E '^version\s*=' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/'
}

# titolo della release: release_name VERSIONE PROVA(true/false)
release_name() {
    if [ "$2" = true ]; then
        echo "PROVA Dbnova $1 (run ${GITHUB_RUN_NUMBER:-?})"
    else
        echo "Dbnova $1"
    fi
}

# changelog_section VERSIONE: stampa la sezione "## [VERSIONE] - data" di CHANGELOG.md (o del file
# in CHANGELOG), senza l'intestazione e senza righe vuote all'inizio e alla fine; niente se il file
# o la sezione mancano. Il confronto è sul testo esatto tra parentesi: [0.8.1] non prende [0.8.10].
changelog_section() {
    local file=${CHANGELOG:-CHANGELOG.md}
    [ -f "$file" ] || return 0
    # le righe vuote si stampano solo se dopo c'è altro testo della sezione
    tr -d '\r' < "$file" | awk -v want="## [$1]" '
        index($0, "## ") == 1 {
            if (on) exit
            on = (index($0, want) == 1 && (length($0) == length(want) || substr($0, length(want) + 1, 1) == " "))
            next
        }
        on && /^[[:space:]]*$/ { if (started) blank++; next }
        on { while (blank > 0) { print ""; blank-- } print; started = 1 }'
}

# Il messaggio del tag (o la nota della prova) è la frase in italiano e, in fondo, quella in inglese
# su una riga che inizia con "EN: ". Le due funzioni leggono il messaggio da stdin e ne stampano una
# parte (l'inglese senza "EN: "), senza spazi a fine riga né righe vuote all'inizio.
trim_message() { tr -d '\r' | sed -e 's/[[:space:]]*$//' | sed -e '/./,$!d'; }
message_it() { sed -e '/^EN:/,$d' | trim_message; }
message_en() { sed -n -e '/^EN:/,$p' | sed -e '1s/^EN:[[:space:]]*//' | trim_message; }

# release_body NOTE NOTE-IN-INGLESE SEZIONE VERSIONE: descrizione della release (Markdown). La
# sezione del changelog è in italiano, l'installazione nelle due lingue.
release_body() {
    local notes=$1 notes_en=$2 section=$3 v=$4
    [ -z "$notes_en" ] || notes+=$'\n\n'"**English:** $notes_en"
    cat <<EOF
$notes

## Cosa cambia

$section

## Installazione

- **Windows**: scarica \`$(exe_name "$v")\` e avvialo; si installa per l'utente corrente, senza diritti di amministratore. L'installer non è firmato: se compare "Windows ha protetto il PC", scegli **Ulteriori informazioni** → **Esegui comunque**.
- **macOS** (Intel e Apple Silicon): apri \`$(dmg_name "$v")\` e trascina Dbnova in Applicazioni. L'app non è firmata da Apple: la prima volta va autorizzata.
  - macOS 15 e successivi: apri Dbnova una volta e chiudi l'avviso; poi in Impostazioni di Sistema > Privacy e sicurezza, in fondo, scegli **Apri comunque**. Il pulsante compare solo dopo aver provato ad aprire l'app e resta per circa un'ora;
  - macOS 14 e precedenti: tasto destro su Dbnova > **Apri**;
  - in alternativa, con qualsiasi versione, dal Terminale: \`xattr -dr com.apple.quarantine /Applications/Dbnova.app\`.
- **Linux** (x86_64, glibc 2.31 o successiva):
  - Debian, Ubuntu, Mint: \`sudo apt install ./$(deb_name "$v")\`;
  - altre distribuzioni: scompatta \`$(tgz_name "$v")\` ed esegui \`./install.sh\`.

Chi ha già Dbnova riceve l'aggiornamento dall'app: su Windows si installa da solo, su macOS e Linux si apre il download del file giusto.

## Installation

- **Windows**: download \`$(exe_name "$v")\` and run it; it installs for the current user, without administrator rights. The installer is not signed: if "Windows protected your PC" appears, choose **More info** → **Run anyway**.
- **macOS** (Intel and Apple Silicon): open \`$(dmg_name "$v")\` and drag Dbnova to Applications. The app is not signed by Apple: the first time you have to allow it.
  - macOS 15 and later: open Dbnova once and close the warning; then go to System Settings > Privacy & Security, scroll to the bottom and choose **Open Anyway**. The button appears only after you have tried to open the app, and stays for about an hour;
  - macOS 14 and earlier: right-click Dbnova > **Open**;
  - alternatively, on any version, from the Terminal: \`xattr -dr com.apple.quarantine /Applications/Dbnova.app\`.
- **Linux** (x86_64, glibc 2.31 or later):
  - Debian, Ubuntu, Mint: \`sudo apt install ./$(deb_name "$v")\`;
  - other distributions: unpack \`$(tgz_name "$v")\` and run \`./install.sh\`.

If you already have Dbnova, the app offers you the update: on Windows it installs itself, on macOS and Linux the download of the right file opens.

## Codice sorgente / Source code

https://github.com/loSbarba/dbnova (licenza Apache-2.0 / Apache-2.0 license) · [Code signing policy](https://github.com/loSbarba/dbnova/blob/main/CODE_SIGNING.md) ([in English](https://github.com/loSbarba/dbnova/blob/main/CODE_SIGNING.en.md))
EOF
}

# ramo principale del repository: lì GitHub crea il tag alla pubblicazione, se non esiste già
default_branch() {
    local b
    b=$(api GET "" | jq -r '.default_branch // empty') || return 1
    [ -n "$b" ] || return 1
    printf '%s' "$b"
}

# Se il tag non esiste ancora nel repository (le prove), nasce solo
# alla pubblicazione: finché la release è draft, un POST o PATCH senza tag_name fa perdere a
# GitHub il nome del tag (diventa "untagged-..."). Per questo ogni POST e PATCH sulla release
# manda sempre tag_name e target_commitish.
release_fields() {   # release_fields TAG RAMO [JSON-ALTRI-CAMPI]
    local extra=${3:-}
    [ -n "$extra" ] || extra='{}'
    jq -n --arg t "$1" --arg c "$2" --argjson extra "$extra" '{tag_name: $t, target_commitish: $c} + $extra'
}

output() {   # output NOME VALORE (anche su più righe) verso GITHUB_OUTPUT
    local delim
    delim="FINE_$(date +%s%N)_$RANDOM"
    { echo "$1<<$delim"; printf '%s\n' "$2"; echo "$delim"; } >> "${GITHUB_OUTPUT:-/dev/null}"
}

summary() { printf '%s\n' "$*" >> "${GITHUB_STEP_SUMMARY:-/dev/null}"; }

# ---------------------------------------------------------------------------------------------
cmd_prepara() {
    need_tools
    local version tag name message notes notes_en prova
    version=$(cargo_version)
    [ -n "$version" ] || die "Versione non trovata in Cargo.toml"

    if [ "${GITHUB_EVENT_NAME:-}" = push ]; then
        prova=false
        [ "${GITHUB_REF_TYPE:-}" = tag ] || die "Il rilascio parte solo dal push di un tag vX.Y.Z"
        tag=$GITHUB_REF_NAME
        [ "$tag" = "v$version" ] || die "Il tag $tag non corrisponde alla versione in Cargo.toml ($version): il tag deve essere v$version"
        # actions/checkout scarica il tag senza la sua annotazione: lo riprendo intero
        git fetch --no-tags --force --depth=1 origin "refs/tags/$tag:refs/tags/$tag" >/dev/null 2>&1 \
            || die "Non riesco a scaricare il tag $tag"
        local fix="ricrealo con le note: git tag -d $tag; git push origin :refs/tags/$tag; git tag -a $tag -m \"cosa cambia\"; git push origin $tag"
        [ "$(git cat-file -t "refs/tags/$tag")" = tag ] || die "Il tag $tag non ha note (è un tag semplice, non annotato): $fix"
        # messaggio del tag: dopo le intestazioni e la riga vuota, senza un'eventuale firma
        message=$(git cat-file tag "refs/tags/$tag" | tr -d '\r' | sed '1,/^$/d' \
            | sed -E '/^-----BEGIN (PGP|SSH) SIGNATURE-----$/,$d' | trim_message)
        [ -n "$message" ] || die "Il tag $tag ha un messaggio vuoto: $fix"
        [ -n "$(message_it <<<"$message")" ] \
            || die "Il messaggio del tag $tag non ha la frase in italiano, che va prima della riga \"EN: ...\": $fix"
    else
        prova=true
        tag="v$version-prova-${GITHUB_RUN_ID:?}"
        message=${NOTE_PROVA:-}
        [ -n "$(message_it <<<"$message")" ] \
            || message="Prova del workflow di rilascio (run ${GITHUB_RUN_NUMBER:-?})"$'\n\n'"EN: Test of the release workflow (run ${GITHUB_RUN_NUMBER:-?})"
    fi
    notes=$(message_it <<<"$message")
    notes_en=$(message_en <<<"$message")
    [ -n "$notes_en" ] || echo "::warning::Il messaggio del tag non ha la frase in inglese (in fondo, su una riga che inizia con \"EN: \"): chi usa Dbnova in inglese vedrà le note in italiano"
    name=$(release_name "$version" "$prova")

    # descrizione della release: note del tag + sezione di CHANGELOG.md + installazione + sorgente.
    # Le note del tag (non la descrizione) restano il testo del popup di aggiornamento (latest.json).
    local section body
    section=$(changelog_section "$version")
    if [ -z "$section" ]; then
        if [ "$prova" = true ]; then
            section="_Prova del workflow: CHANGELOG.md non ha ancora la sezione della versione $version._"
        else
            die "CHANGELOG.md non ha la sezione \"## [$version] - AAAA-MM-GG\" (o è vuota): aggiungila con le modifiche di questa versione (/rilascio lo fa), fai il commit e ricrea il tag su quel commit: git tag -d $tag; git push origin :refs/tags/$tag; git tag -a $tag -m \"cosa cambia\"; git push origin main $tag"
        fi
    fi
    body=$(release_body "$notes" "$notes_en" "$section" "$version")

    echo "Versione $version, tag $tag, prova: $prova"
    echo "Note:"
    printf '%s\n' "$notes"
    [ -z "$notes_en" ] || printf 'Note in inglese:\n%s\n' "$notes_en"
    echo "Descrizione della release:"
    printf '%s\n' "$body"

    draft_release "$tag" "$name" "$body"

    output version "$version"
    output tag "$tag"
    output prova "$prova"
    output release_id "$DRAFT_ID"
    output notes "$notes"
    output notes_en "$notes_en"
    summary "### Release draft $tag su $REPO" "" "- titolo: $name" "- prova: $prova" "" \
        "#### Note (popup di aggiornamento)" "" '```' "$notes" '```' "" \
        "#### Note in inglese" "" '```' "${notes_en:-(mancano: si usano quelle in italiano)}" '```' "" "#### Descrizione della release" "" "$body"
}

# draft_release TAG TITOLO DESCRIZIONE: trova o crea su $REPO la release draft TAG con quel titolo
# e quella descrizione e mette il suo id in DRAFT_ID; si ferma se TAG è già pubblicata.
draft_release() {
    local tag=$1 name=$2 body=$3
    local rels published id branch old_tag saved
    branch=$(default_branch) || die "Non riesco a leggere il ramo principale di $REPO (controlla il token e i permessi del job)"
    rels=$(list_releases) || die "Non riesco a leggere le release di $REPO (controlla il token e i permessi del job)"
    published=$(jq --arg t "$tag" '[.[] | select(.tag_name == $t and (.draft | not))] | length' <<<"$rels")
    [ "$published" = 0 ] || die "Su $REPO la release $tag è già pubblicata: per un nuovo rilascio alza la versione in Cargo.toml e crea un nuovo tag"
    # draft da riusare: quella con il tag giusto, altrimenti una che ha perso il tag ("untagged-...")
    # ma ha lo stesso titolo di questo rilascio
    id=$(jq -r --arg t "$tag" --arg n "$name" '
        ([.[] | select(.draft and .tag_name == $t)] | sort_by(.id) | .[0].id)
        // ([.[] | select(.draft and (.tag_name | startswith("untagged-")) and .name == $n)] | sort_by(.id) | .[0].id)
        // empty' <<<"$rels")

    # descrizione = $body; niente note generate dai commit
    if [ -n "$id" ]; then
        old_tag=$(jq -r --arg i "$id" '.[] | select((.id | tostring) == $i) | .tag_name' <<<"$rels")
        if [ "$old_tag" = "$tag" ]; then
            echo "Riuso la release draft $tag già presente (id $id)"
        else
            echo "::warning::Riuso la release draft \"$name\" (id $id) che aveva perso il tag ($old_tag): la riporto a $tag"
        fi
        saved=$(api_json PATCH "/releases/$id" "$(release_fields "$tag" "$branch" \
            "$(jq -n --arg n "$name" --arg b "$body" '{name: $n, body: $b, draft: true}')")") \
            || die "Non riesco ad aggiornare la release draft $tag"
    else
        saved=$(api_json POST "/releases" "$(release_fields "$tag" "$branch" \
            "$(jq -n --arg n "$name" --arg b "$body" '{name: $n, body: $b, draft: true, prerelease: false, generate_release_notes: false}')")") \
            || die "Non riesco a creare la release draft $tag"
        id=$(jq -r '.id // empty' <<<"$saved")
        [ -n "$id" ] || die "GitHub non ha restituito l'id della nuova release"
        echo "Creata la release draft $tag (id $id)"
    fi
    [ "$(jq -r .tag_name <<<"$saved")" = "$tag" ] \
        || die "La release draft $id ha tag $(jq -r .tag_name <<<"$saved") invece di $tag dopo il salvataggio"
    DRAFT_ID=$id
}

# ---------------------------------------------------------------------------------------------
cmd_carica() {
    need_tools
    : "${RELEASE_ID:?manca RELEASE_ID}"
    [ $# -gt 0 ] || die "Nessun file da caricare"
    local f name size rel attempt id done_ok resp
    for f in "$@"; do
        [ -f "$f" ] || die "File $f non trovato: la compilazione non l'ha prodotto"
        name=$(basename "$f")
        size=$(wc -c < "$f" | tr -d ' ')
        done_ok=false
        for attempt in 1 2 3; do
            rel=$(api GET "/releases/$RELEASE_ID") || die "Release $RELEASE_ID non trovata su $REPO"
            [ "$(jq -r .draft <<<"$rel")" = true ] || die "La release $(jq -r .tag_name <<<"$rel") non è più una draft: non carico nulla"
            # un file con lo stesso nome (da una run precedente o da un tentativo interrotto) va tolto
            for id in $(jq -r --arg n "$name" '.assets[] | select(.name == $n) | .id' <<<"$rel"); do
                api DELETE "/releases/assets/$id" >/dev/null || die "Non riesco a togliere il vecchio $name dalla release"
            done
            echo "Carico $name ($size byte), tentativo $attempt..."
            if resp=$(api POST "$UPLOADS/releases/$RELEASE_ID/assets?name=$name" \
                -H "Content-Type: $(content_type "$name")" --data-binary "@$f"); then
                if [ "$(jq -r .size <<<"$resp")" = "$size" ]; then
                    done_ok=true
                    break
                fi
                echo "Dimensione caricata diversa da quella del file" >&2
            fi
            sleep $((attempt * 15))
        done
        $done_ok || die "Caricamento di $name non riuscito dopo 3 tentativi"
        echo "Caricato $name (sha256 $(sha "$f"))"
        summary "- caricato \`$name\` ($size byte)"
    done
}

# ---------------------------------------------------------------------------------------------
cmd_latest_json() {
    local dir=$1 v=$2 f
    for f in $(expected_files "$v"); do
        [ -f "$dir/$f" ] || die "Manca $f in $dir"
    done
    local exe dmg tgz deb
    exe=$(exe_name "$v"); dmg=$(dmg_name "$v"); tgz=$(tgz_name "$v"); deb=$(deb_name "$v")
    # Il primo livello (version/url/sha256/notes) è Windows e deve restare: le copie installate
    # fino alla 0.3 leggono solo quello. "platforms" ha un file per sistema (il dmg è universale).
    # "notes_en" c'è solo se c'è la frase inglese: le copie fino alla 0.8.5 non lo leggono, le altre
    # in inglese mostrano "notes" quando manca.
    jq -n --arg v "$v" --arg notes "${NOTES:-}" --arg notes_en "${NOTES_EN:-}" --arg base "$BASE_URL" \
        --arg exe "$exe" --arg exe_sha "$(sha "$dir/$exe")" \
        --arg dmg "$dmg" --arg dmg_sha "$(sha "$dir/$dmg")" \
        --arg tgz "$tgz" --arg tgz_sha "$(sha "$dir/$tgz")" \
        --arg deb "$deb" --arg deb_sha "$(sha "$dir/$deb")" '
        def p($f; $s): {url: "\($base)/\($f)", sha256: $s};
        {
          version: $v,
          url: "\($base)/\($exe)",
          sha256: $exe_sha,
          notes: $notes
        }
        + (if $notes_en == "" then {} else {notes_en: $notes_en} end)
        + {
          platforms: {
            "windows-x64": p($exe; $exe_sha),
            "macos-arm64": p($dmg; $dmg_sha),
            "macos-x64": p($dmg; $dmg_sha),
            "linux-x64": p($tgz; $tgz_sha),
            "linux-x64-deb": p($deb; $deb_sha)
          }
        }'
}

cmd_verifica_latest() {
    local file=$1 dir=$2 v=$3 names=${4:-}
    local errors=0 key url sha fname expected
    err() { echo "::error::latest.json: $*" >&2; errors=$((errors + 1)); }

    jq -e . "$file" >/dev/null 2>&1 || die "latest.json non è JSON valido"
    if [ -z "$names" ]; then
        names=$(mktemp)
        (cd "$dir" && ls -1) > "$names"
    fi

    [ "$(jq -r '.version // empty' "$file")" = "$v" ] || err "version non è $v"
    [ -n "$(jq -r '.notes // empty' "$file")" ] || err "notes manca o è vuoto"
    jq -e 'has("notes_en") | not' "$file" >/dev/null || jq -e '.notes_en | type == "string" and . != ""' "$file" >/dev/null \
        || err "notes_en è vuoto o non è un testo"

    # controlla_voce CHIAVE URL SHA FILE-ATTESO
    check() {
        local what=$1 url=$2 sha=$3 expected=$4 fname
        [ -n "$url" ] || { err "$what: manca url"; return; }
        [ -n "$sha" ] || { err "$what: manca sha256"; return; }
        case "$url" in
            "$BASE_URL/"*) fname=${url#"$BASE_URL/"} ;;
            *) err "$what: url $url non è in $BASE_URL"; return ;;
        esac
        [ "$fname" = "$expected" ] || err "$what: punta a $fname invece di $expected"
        grep -qxF -- "$fname" "$names" || err "$what: il file $fname non è nella release"
        if [ -f "$dir/$fname" ]; then
            [ "$sha" = "$(sha "$dir/$fname")" ] || err "$what: sha256 non corrisponde a $fname"
        else
            err "$what: $fname non scaricato, impossibile verificare lo sha256"
        fi
    }

    check "primo livello (Windows)" "$(jq -r '.url // empty' "$file")" "$(jq -r '.sha256 // empty' "$file")" "$(exe_name "$v")"
    for key in windows-x64 macos-arm64 macos-x64 linux-x64 linux-x64-deb; do
        case "$key" in
            windows-x64) expected=$(exe_name "$v") ;;
            macos-*) expected=$(dmg_name "$v") ;;
            linux-x64) expected=$(tgz_name "$v") ;;
            linux-x64-deb) expected=$(deb_name "$v") ;;
        esac
        if ! jq -e --arg k "$key" '.platforms[$k] | type == "object"' "$file" >/dev/null 2>&1; then
            err "manca platforms.$key"
            continue
        fi
        url=$(jq -r --arg k "$key" '.platforms[$k].url // empty' "$file")
        sha=$(jq -r --arg k "$key" '.platforms[$k].sha256 // empty' "$file")
        check "platforms.$key" "$url" "$sha" "$expected"
    done
    [ "$errors" = 0 ] || die "latest.json non è corretto ($errors problemi): non pubblico"
    echo "latest.json verificato: chiavi, url, file della release e sha256 corrispondono"
}

# download_assets RELEASE-JSON DIR VERSIONE: scarica in DIR i quattro file della versione dalla
# release (JSON dell'API), controllando stato, dimensione e sha256 calcolato da GitHub; il numero
# di problemi va in ASSET_ERRORS (i messaggi su stderr)
download_assets() {
    local rel=$1 dir=$2 v=$3 f id state size digest
    ASSET_ERRORS=0
    for f in $(expected_files "$v"); do
        id=$(jq -r --arg n "$f" '.assets[] | select(.name == $n) | .id' <<<"$rel")
        [ -n "$id" ] || { echo "::error::Nella release manca $f" >&2; ASSET_ERRORS=$((ASSET_ERRORS + 1)); continue; }
        state=$(jq -r --arg n "$f" '.assets[] | select(.name == $n) | .state' <<<"$rel")
        size=$(jq -r --arg n "$f" '.assets[] | select(.name == $n) | .size' <<<"$rel")
        digest=$(jq -r --arg n "$f" '.assets[] | select(.name == $n) | .digest // empty' <<<"$rel")
        [ "$state" = uploaded ] || { echo "::error::$f non è caricato del tutto (stato $state)" >&2; ASSET_ERRORS=$((ASSET_ERRORS + 1)); continue; }
        echo "Scarico $f..."
        curl -fsSL --retry 3 -H "Authorization: Bearer $GH_TOKEN" -H "Accept: application/octet-stream" \
            -o "$dir/$f" "$API/releases/assets/$id" || die "Non riesco a scaricare $f dalla release"
        [ "$(wc -c < "$dir/$f" | tr -d ' ')" = "$size" ] || { echo "::error::$f scaricato con dimensione diversa" >&2; ASSET_ERRORS=$((ASSET_ERRORS + 1)); }
        # GitHub calcola lo sha256 di ogni file caricato: deve essere uguale a quello del file scaricato
        if [ -n "$digest" ]; then
            [ "$digest" = "sha256:$(sha "$dir/$f")" ] || { echo "::error::$f: lo sha256 di GitHub ($digest) non corrisponde al file scaricato" >&2; ASSET_ERRORS=$((ASSET_ERRORS + 1)); }
        else
            echo "::warning::GitHub non indica lo sha256 di $f: uso quello del file scaricato"
        fi
    done
}

# ---------------------------------------------------------------------------------------------
cmd_pubblica() {
    need_tools
    : "${VERSION:?}" "${TAG:?}" "${PROVA:?}" "${RELEASE_ID:?}" "${NOTES:?}"
    local work out rel rels id name errors=0
    work=$(mktemp -d)
    out=$(mktemp -d)

    local branch rel_tag expected_name
    branch=$(default_branch) || die "Non riesco a leggere il ramo principale di $REPO"
    rel=$(api GET "/releases/$RELEASE_ID") || die "Release $RELEASE_ID non trovata su $REPO"
    rel_tag=$(jq -r .tag_name <<<"$rel")
    # la draft creata da prepara per questo rilascio (stesso id) che ha perso il tag: lo riallineo,
    # ma solo se è ancora draft e ha il titolo di questo rilascio
    if [ "$rel_tag" != "$TAG" ] && [[ "$rel_tag" == untagged-* ]] && [ "$(jq -r .draft <<<"$rel")" = true ]; then
        expected_name=$(release_name "$VERSION" "$PROVA")
        [ "$(jq -r .name <<<"$rel")" = "$expected_name" ] \
            || die "La release $RELEASE_ID ha perso il tag ($rel_tag) e il titolo non è \"$expected_name\": non la tocco"
        echo "::warning::La release draft $RELEASE_ID aveva perso il tag ($rel_tag): la riporto a $TAG"
        rel=$(api_json PATCH "/releases/$RELEASE_ID" "$(release_fields "$TAG" "$branch")") \
            || die "Non riesco a riportare la release $RELEASE_ID al tag $TAG"
        rel_tag=$(jq -r .tag_name <<<"$rel")
    fi
    [ "$rel_tag" = "$TAG" ] || die "La release $RELEASE_ID non è quella del tag $TAG (ha tag $rel_tag)"
    [ "$(jq -r .draft <<<"$rel")" = true ] || die "La release $TAG è già pubblicata: non la tocco"
    rels=$(list_releases) || die "Non riesco a leggere le release di $REPO"
    [ "$(jq --arg t "$TAG" '[.[] | select(.tag_name == $t and (.draft | not))] | length' <<<"$rels")" = 0 ] \
        || die "Su $REPO esiste già una release pubblicata $TAG"

    # nella release devono esserci esattamente i quattro file (più latest.json di un tentativo precedente)
    # (tr: jq per Windows scrive a capo CRLF nei file)
    jq -r '.assets[].name' <<<"$rel" | tr -d '\r' > "$out/nomi.txt"
    while IFS= read -r name; do
        [ "$name" = latest.json ] && continue
        expected_files "$VERSION" | grep -qxF -- "$name" || { echo "::error::File inatteso nella release: $name" >&2; errors=$((errors + 1)); }
    done < "$out/nomi.txt"

    download_assets "$rel" "$work" "$VERSION"
    errors=$((errors + ASSET_ERRORS))
    [ "$errors" = 0 ] || die "La release $TAG non è completa o ha file sbagliati ($errors problemi): non pubblico"

    cmd_latest_json "$work" "$VERSION" > "$out/latest.json"
    echo "latest.json:"
    cat "$out/latest.json"
    cmd_verifica_latest "$out/latest.json" "$work" "$VERSION" "$out/nomi.txt"

    cmd_carica "$out/latest.json"
    # ricontrollo: il latest.json nella release è proprio quello verificato
    rel=$(api GET "/releases/$RELEASE_ID") || die "Release $RELEASE_ID non trovata"
    id=$(jq -r '.assets[] | select(.name == "latest.json") | .id' <<<"$rel")
    [ -n "$id" ] || die "latest.json non risulta nella release"
    curl -fsSL --retry 3 -H "Authorization: Bearer $GH_TOKEN" -H "Accept: application/octet-stream" \
        -o "$work/latest.json" "$API/releases/assets/$id" || die "Non riesco a riscaricare latest.json"
    [ "$(sha "$work/latest.json")" = "$(sha "$out/latest.json")" ] || die "latest.json nella release è diverso da quello verificato"

    summary "" "#### latest.json" '```json' "$(cat "$out/latest.json")" '```'

    if [ "$PROVA" = true ] || [[ "$TAG" == *-prova-* ]]; then
        echo "Prova completata: la release $TAG resta draft (non visibile agli utenti). Puoi cancellarla da GitHub o con:"
        echo "  gh release delete $TAG --repo $REPO"
        summary "" "**Prova completata**: la release $TAG resta draft. Per cancellarla: \`gh release delete $TAG --repo $REPO\`"
        return 0
    fi

    rel=$(api GET "/releases/$RELEASE_ID") || die "Release $RELEASE_ID non trovata"
    [ "$(jq -r .draft <<<"$rel")" = true ] || die "La release $TAG è stata pubblicata da qualcun altro nel frattempo"
    api_json PATCH "/releases/$RELEASE_ID" "$(release_fields "$TAG" "$branch" '{"draft": false, "make_latest": "true"}')" >/dev/null \
        || die "Pubblicazione della release $TAG non riuscita: è ancora draft, rilancia questo job"
    echo "Release $TAG pubblicata"

    # controllo finale dall'indirizzo che usano le app installate
    local latest attempt
    for attempt in 1 2 3 4 5; do
        latest=$(api GET "/releases/latest" | jq -r .tag_name) || latest=""
        if [ "$latest" = "$TAG" ] && curl -fsSL -o "$work/pubblico.json" "$BASE_URL/latest.json" \
            && [ "$(sha "$work/pubblico.json")" = "$(sha "$out/latest.json")" ]; then
            echo "Le app vedono la versione $VERSION da $BASE_URL/latest.json"
            summary "" "**Release $TAG pubblicata** come latest."
            return 0
        fi
        sleep $((attempt * 10))
    done
    die "La release $TAG è pubblicata ma $BASE_URL/latest.json non è ancora quello nuovo (ultima: ${latest:-?}): controlla su GitHub"
}

# ---------------------------------------------------------------------------------------------
# caricato con "source" (da rilascio-test.sh): solo le funzioni
if [[ "${BASH_SOURCE[0]}" != "$0" ]]; then
    return 0
fi

cmd=${1:-}
[ $# -gt 0 ] && shift
case "$cmd" in
    prepara) cmd_prepara "$@" ;;
    carica) cmd_carica "$@" ;;
    pubblica) cmd_pubblica "$@" ;;
    latest-json) cmd_latest_json "$@" ;;
    verifica-latest) cmd_verifica_latest "$@" ;;
    *) die "Uso: $0 prepara | carica FILE... | pubblica | latest-json DIR VERSIONE | verifica-latest FILE DIR VERSIONE [ELENCO]" ;;
esac
