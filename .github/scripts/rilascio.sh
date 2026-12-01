#!/usr/bin/env bash
# Passaggi del rilascio automatico (.github/workflows/release.yml) sulla release di
# questo repository (loSbarba/dbnova). Usa solo curl e jq, così gira uguale su Linux, macOS e Windows (Git Bash).
#
#   prepara                          controlla tag, note e CHANGELOG.md, trova o crea la release draft
#                                    (descrizione: note del tag, sezione di CHANGELOG.md, installazione,
#                                    codice sorgente; scrive version, tag, prova, release_id, notes in GITHUB_OUTPUT)
#   carica FILE...                   carica i file nella draft RELEASE_ID (sostituisce quelli con lo stesso nome)
#   pubblica                         scarica i file dalla draft, crea e verifica latest.json, lo carica
#                                    e, se non è una prova, pubblica la release come "latest"
#   latest-json DIR VERSIONE         stampa latest.json per i file in DIR (note dalla variabile NOTES)
#   verifica-latest FILE DIR VERSIONE [ELENCO]
#                                    controlla latest.json: chiavi, url, file della release (ELENCO, un nome
#                                    per riga; se manca, i file in DIR) e sha256 dei file in DIR
#   scarica DIR DESCRIZIONE          (ponte temporaneo) file e descrizione della release RELEASE_ID in DIR
#   specchio DIR DESCRIZIONE         (ponte temporaneo) pubblica gli stessi file su RELEASES_REPO, il secondo
#                                    repository, con un latest.json che punta ai suoi file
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

# release_body NOTE SEZIONE VERSIONE: descrizione della release (Markdown)
release_body() {
    local notes=$1 section=$2 v=$3
    cat <<EOF
$notes

## Cosa cambia

$section

## Installazione

- **Windows**: scarica \`$(exe_name "$v")\` e avvialo; si installa per l'utente corrente, senza diritti di amministratore. L'installer non è firmato: se compare "Windows ha protetto il PC", scegli **Ulteriori informazioni** → **Esegui comunque**.
- **macOS** (Intel e Apple Silicon): apri \`$(dmg_name "$v")\` e trascina Dbnova in Applicazioni. L'app non è firmata da Apple: la prima volta aprila con tasto destro > **Apri**, oppure dal Terminale con \`xattr -dr com.apple.quarantine /Applications/Dbnova.app\`.
- **Linux** (x86_64, glibc 2.31 o successiva):
  - Debian, Ubuntu, Mint: \`sudo apt install ./$(deb_name "$v")\`;
  - altre distribuzioni: scompatta \`$(tgz_name "$v")\` ed esegui \`./install.sh\`.

Chi ha già Dbnova riceve l'aggiornamento dall'app: su Windows si installa da solo, su macOS e Linux si apre il download del file giusto.

## Codice sorgente

https://github.com/loSbarba/dbnova (licenza Apache-2.0) · [Code signing policy](https://github.com/loSbarba/dbnova/blob/main/CODE_SIGNING.md)
EOF
}

# ramo principale del repository: lì GitHub crea il tag alla pubblicazione, se non esiste già
default_branch() {
    local b
    b=$(api GET "" | jq -r '.default_branch // empty') || return 1
    [ -n "$b" ] || return 1
    printf '%s' "$b"
}

# Se il tag non esiste ancora nel repository (le prove, il repository di "specchio"), nasce solo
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
    local version tag name notes prova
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
        notes=$(git cat-file tag "refs/tags/$tag" | tr -d '\r' | sed '1,/^$/d' \
            | sed -E '/^-----BEGIN (PGP|SSH) SIGNATURE-----$/,$d' \
            | sed -e 's/[[:space:]]*$//' | sed -e '/./,$!d')
        [ -n "$notes" ] || die "Il tag $tag ha un messaggio vuoto: $fix"
    else
        prova=true
        tag="v$version-prova-${GITHUB_RUN_ID:?}"
        notes=${NOTE_PROVA:-}
        [ -n "$notes" ] || notes="Prova del workflow di rilascio (run ${GITHUB_RUN_NUMBER:-?})"
    fi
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
    body=$(release_body "$notes" "$section" "$version")

    echo "Versione $version, tag $tag, prova: $prova"
    echo "Note:"
    printf '%s\n' "$notes"
    echo "Descrizione della release:"
    printf '%s\n' "$body"

    draft_release "$tag" "$name" "$body"

    output version "$version"
    output tag "$tag"
    output prova "$prova"
    output release_id "$DRAFT_ID"
    output notes "$notes"
    summary "### Release draft $tag su $REPO" "" "- titolo: $name" "- prova: $prova" "" \
        "#### Note (popup di aggiornamento)" "" '```' "$notes" '```' "" "#### Descrizione della release" "" "$body"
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
    jq -n --arg v "$v" --arg notes "${NOTES:-}" --arg base "$BASE_URL" \
        --arg exe "$exe" --arg exe_sha "$(sha "$dir/$exe")" \
        --arg dmg "$dmg" --arg dmg_sha "$(sha "$dir/$dmg")" \
        --arg tgz "$tgz" --arg tgz_sha "$(sha "$dir/$tgz")" \
        --arg deb "$deb" --arg deb_sha "$(sha "$dir/$deb")" '
        def p($f; $s): {url: "\($base)/\($f)", sha256: $s};
        {
          version: $v,
          url: "\($base)/\($exe)",
          sha256: $exe_sha,
          notes: $notes,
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
# Ponte temporaneo verso un secondo repository (variabile MIRROR_REPO del workflow): "scarica"
# prende i file e la descrizione della release di questo repository, "specchio" li pubblica
# nell'altro con un latest.json che punta ai file di quel repository. Per toglierlo basta
# cancellare la variabile; per eliminarlo, il job "specchio" del workflow e queste due funzioni.

# scarica DIR DESCRIZIONE: i quattro file della release RELEASE_ID (pubblicata; draft nelle prove)
# in DIR, la sua descrizione nel file DESCRIZIONE
cmd_scarica() {
    need_tools
    local dir=${1:?manca la cartella} desc=${2:?manca il file della descrizione}
    : "${VERSION:?}" "${TAG:?}" "${PROVA:?}" "${RELEASE_ID:?}"
    local rel
    rel=$(api GET "/releases/$RELEASE_ID") || die "Release $RELEASE_ID non trovata su $REPO"
    [ "$(jq -r .tag_name <<<"$rel")" = "$TAG" ] || die "La release $RELEASE_ID su $REPO non è quella del tag $TAG"
    if [ "$PROVA" != true ]; then
        [ "$(jq -r .draft <<<"$rel")" = false ] || die "La release $TAG su $REPO non è ancora pubblicata: la copia parte solo dopo"
    fi
    mkdir -p "$dir"
    download_assets "$rel" "$dir" "$VERSION"
    [ "$ASSET_ERRORS" = 0 ] || die "La release $TAG su $REPO non ha i file giusti ($ASSET_ERRORS problemi): niente copia"
    jq -r '.body // ""' <<<"$rel" | tr -d '\r' > "$desc"
    [ -s "$desc" ] || die "La release $TAG su $REPO non ha descrizione"
    echo "Scaricati da $REPO i file e la descrizione della release $TAG"
}

# specchio DIR DESCRIZIONE: su $REPO (il secondo repository) crea o riusa la draft TAG con quella
# descrizione (più il rimando a MAIN_REPO, se c'è), carica i file di DIR e la pubblica come fa
# "pubblica": latest.json verificato con gli url di $REPO; nelle prove resta draft
cmd_specchio() {
    need_tools
    local dir=${1:?manca la cartella} desc=${2:?manca il file della descrizione}
    : "${VERSION:?}" "${TAG:?}" "${PROVA:?}" "${NOTES:?}"
    local f body files=()
    for f in $(expected_files "$VERSION"); do
        [ -f "$dir/$f" ] || die "Manca $f in $dir"
        files+=("$dir/$f")
    done
    [ -s "$desc" ] || die "Manca la descrizione della release ($desc)"
    body=$(tr -d '\r' < "$desc")
    if [ -n "${MAIN_REPO:-}" ]; then
        body=$(printf '%s\n\n## Versioni successive\n\nLe prossime versioni di Dbnova si scaricano da https://github.com/%s/releases: questa versione cerca già lì gli aggiornamenti.' "$body" "$MAIN_REPO")
    fi
    summary "### Copia della release $TAG su $REPO"
    draft_release "$TAG" "$(release_name "$VERSION" "$PROVA")" "$body"
    RELEASE_ID=$DRAFT_ID
    cmd_carica "${files[@]}"
    cmd_pubblica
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
    scarica) cmd_scarica "$@" ;;
    specchio) cmd_specchio "$@" ;;
    *) die "Uso: $0 prepara | carica FILE... | pubblica | latest-json DIR VERSIONE | verifica-latest FILE DIR VERSIONE [ELENCO] | scarica DIR DESCRIZIONE | specchio DIR DESCRIZIONE" ;;
esac
