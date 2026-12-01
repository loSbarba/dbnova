#!/usr/bin/env bash
# Test di rilascio.sh con un GitHub finto: curl è sostituito da una funzione che risponde
# leggendo e scrivendo uno stato JSON (release, file caricati, ultima pubblicata), git e sleep
# da funzioni finte. Nessuna richiesta esce davvero. Serve jq.
#     bash .github/scripts/rilascio-test.sh
# Il GitHub finto riproduce il comportamento vero che ha causato il bug delle draft "untagged-...":
# su un repository dove il tag non esiste ancora, un PATCH di una draft senza tag_name fa perdere
# il nome del tag.
set -euo pipefail

SELF="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")"
RILASCIO="$(dirname "$SELF")/rilascio.sh"

# ------------------------------------------------------------------ GitHub finto
fake_hex() { printf '%04x%04x%04x%04x%04x' $RANDOM $RANDOM $RANDOM $RANDOM $RANDOM; }

# due repository finti: quello delle release (state.json) e quello della copia (mirror.json)
MIRROR_FAKE=prova/copia-finta
fake_state_file() { if [ "$REPO" = "$MIRROR_FAKE" ]; then echo "$FAKE/mirror.json"; else echo "$FAKE/state.json"; fi; }

fake_state_update() {   # fake_state_update ARGOMENTI-JQ...
    local t f
    t=$(mktemp)
    f=$(fake_state_file)
    jq "$@" "$f" > "$t"
    mv "$t" "$f"
}

# fake_github METODO URL DATI FILE-DATI FILE-RISPOSTA: scrive la risposta e stampa il codice HTTP
fake_github() {
    local method=$1 url=$2 data=$3 datafile=$4 body=$5 S id name aid
    S=$(fake_state_file)
    case "$method $url" in
        "GET $API")
            jq '{default_branch}' "$S" > "$body"; echo 200 ;;
        "GET $API/releases?"*)
            if [ "${url##*page=}" = 1 ]; then jq '.releases | sort_by(-.id)' "$S" > "$body"; else echo '[]' > "$body"; fi
            echo 200 ;;
        "GET $API/releases/latest")
            if jq -e '.latest != null' "$S" >/dev/null; then
                jq '.latest as $l | .releases[] | select(.id == $l)' "$S" > "$body"; echo 200
            else
                echo '{"message":"Not Found"}' > "$body"; echo 404
            fi ;;
        "GET $API/releases/assets/"*)
            aid=${url##*/}
            if [ -f "$FAKE/files/$aid" ]; then cp "$FAKE/files/$aid" "$body"; echo 200; else echo '{"message":"Not Found"}' > "$body"; echo 404; fi ;;
        "GET $API/releases/"*)
            id=${url##*/}
            jq --argjson i "$id" '.releases[] | select(.id == $i)' "$S" > "$body"
            if [ -s "$body" ]; then echo 200; else echo '{"message":"Not Found"}' > "$body"; echo 404; fi ;;
        "POST $API/releases")
            id=$(jq .next_id "$S")
            fake_state_update --argjson d "$data" --arg u "untagged-$(fake_hex)" '
                .releases += [{id: .next_id, tag_name: ($d.tag_name // $u), target_commitish: ($d.target_commitish // "main"),
                               name: $d.name, body: $d.body, draft: ($d.draft // false), assets: []}]
                | .next_id += 1'
            jq --argjson i "$id" '.releases[] | select(.id == $i)' "$S" > "$body"; echo 201 ;;
        "PATCH $API/releases/"*)
            id=${url##*/}
            fake_state_update --argjson i "$id" --argjson d "$data" --arg u "untagged-$(fake_hex)" '
                .releases |= map(if .id == $i then
                    (if ($d | has("tag_name")) then .tag_name = $d.tag_name
                     elif .draft then .tag_name = $u else . end)
                    | . + ($d | with_entries(select(.key | IN("name", "body", "draft", "target_commitish"))))
                  else . end)
                | if ($d.draft == false and $d.make_latest == "true") then .latest = $i else . end'
            jq --argjson i "$id" '.releases[] | select(.id == $i)' "$S" > "$body"
            if [ -s "$body" ]; then echo 200; else echo '{"message":"Not Found"}' > "$body"; echo 404; fi ;;
        "DELETE $API/releases/assets/"*)
            aid=${url##*/}
            fake_state_update --argjson a "$aid" '.releases |= map(.assets |= map(select(.id != $a)))'
            rm -f "$FAKE/files/$aid"
            : > "$body"; echo 204 ;;
        "POST $UPLOADS/releases/"*"/assets?name="*)
            name=${url##*name=}
            id=${url#"$UPLOADS/releases/"}; id=${id%%/*}
            aid=$(jq .next_asset "$S")
            cp "$datafile" "$FAKE/files/$aid"
            fake_state_update --argjson i "$id" --argjson a "$aid" --arg n "$name" \
                --argjson s "$(wc -c < "$datafile" | tr -d ' ')" --arg d "sha256:$(sha "$datafile")" '
                .releases |= map(if .id == $i then .assets += [{id: $a, name: $n, size: $s, state: "uploaded", digest: $d}] else . end)
                | .next_asset += 1'
            jq --argjson a "$aid" '.releases[].assets[] | select(.id == $a)' "$S" > "$body"; echo 201 ;;
        "GET https://github.com/$REPO/releases/latest/download/"*)
            name=${url##*/}
            aid=$(jq -r --arg n "$name" '.latest as $l | .releases[] | select(.id == $l) | .assets[] | select(.name == $n) | .id' "$S")
            if [ -n "$aid" ]; then cp "$FAKE/files/$aid" "$body"; echo 200; else echo 'Not Found' > "$body"; echo 404; fi ;;
        *)
            echo "GitHub finto: richiesta non prevista $method $url" >&2
            echo '{"message":"non previsto"}' > "$body"; echo 404 ;;
    esac
}

curl() {
    local method="" out="" wfmt="" data="" datafile="" url="" fail=false a body code
    while [ $# -gt 0 ]; do
        a=$1
        case "$a" in
            -X) method=$2; shift 2 ;;
            -o) out=$2; shift 2 ;;
            -w) wfmt=$2; shift 2 ;;
            -H | --retry) shift 2 ;;
            --data) data=$2; shift 2 ;;
            --data-binary) datafile=${2#@}; shift 2 ;;
            --*) shift ;;
            -*) [[ "$a" == *f* ]] && fail=true; shift ;;
            *) url=$a; shift ;;
        esac
    done
    [ -n "$method" ] || { if [ -n "$data$datafile" ]; then method=POST; else method=GET; fi; }
    # una riga per richiesta (il JSON senza a capo resta valido)
    printf '%s %s %s\n' "$method" "$url" "$(printf '%s' "$data" | tr -d '\n')" >> "$FAKE/requests.log"
    body=$(mktemp)
    code=$(fake_github "$method" "$url" "$data" "$datafile" "$body")
    if [ -n "$out" ]; then cp "$body" "$out"; else cat "$body"; fi
    rm -f "$body"
    [ -z "$wfmt" ] || printf '%s' "$code"
    if $fail && [ "$code" -ge 400 ]; then return 22; fi
    return 0
}

git() {   # solo quello che usa prepara per leggere il tag
    case "$1 ${2:-}" in
        "fetch "*) return 0 ;;
        "cat-file -t") echo tag ;;
        "cat-file tag") printf 'object 0123456789abcdef\ntype commit\ntag %s\ntagger T <t@t> 0 +0000\n\n%s\n' "$GITHUB_REF_NAME" "$FAKE_TAG_MSG" ;;
        *) echo "git finto: $*" >&2; return 1 ;;
    esac
}

sleep() { :; }

# eseguito da run_cmd in un processo separato: le funzioni vere di rilascio.sh con il GitHub finto
if [ "${1:-}" = __run ]; then
    shift
    # shellcheck source=rilascio.sh
    source "$RILASCIO"
    "$@"
    exit $?
fi

# ------------------------------------------------------------------ strumenti dei test
command -v jq >/dev/null || { echo "Serve jq per i test di rilascio.sh" >&2; exit 1; }
FAILED=0
PASSED=0
ok() { PASSED=$((PASSED + 1)); echo "  ok   $*"; }
ko() { FAILED=$((FAILED + 1)); echo "  ERRORE $*"; }
expect() {   # expect DESCRIZIONE COMANDO...
    local d=$1
    shift
    if "$@"; then ok "$d"; else ko "$d"; fi
}
state() { jq "$@" "$FAKE/state.json"; }
mirror_is() { [ "$(jq -r "$1" "$FAKE/mirror.json")" = "$2" ] || { echo "       $1 = $(jq -c "$1" "$FAKE/mirror.json"), atteso $2" >&2; return 1; }; }
state_is() { [ "$(jq -r "$1" "$FAKE/state.json")" = "$2" ] || { echo "       $1 = $(jq -c "$1" "$FAKE/state.json"), atteso $2" >&2; return 1; }; }
output_of() { sed -n "/^$1<</,/^FINE_/p" "$FAKE/output" | sed '1d;$d'; }

# CHANGELOG.md finto (a capo CRLF, come su Windows): la 0.8.0 tra "Non rilasciato" e una 0.8.0x
# con un nome che inizia allo stesso modo, che non deve essere presa
changelog_with_080() {
    printf '%s\r\n' "# Registro delle modifiche" "" "## [Non rilasciato]" "" "### Novità" "- Cosa futura." "" \
        "## [0.8.0x] - 2026-11" "" "### Novità" "- Da non prendere." "" \
        "## [0.8.0] - 2026-11-22" "" "" "### Novità" "- Funzione nuova." "" "### Correzioni" "- Errore corretto." "" "" \
        "## [0.7.1] - 2026-11" "" "### Miglioramenti" "- Vecchia modifica." > "$FAKE/repo/CHANGELOG.md"
}

reset() {   # stato iniziale: ramo principale "main", nessuna release
    FAKE=$(mktemp -d)
    export FAKE
    mkdir -p "$FAKE/files" "$FAKE/repo" "$FAKE/dist"
    echo '{"default_branch": "main", "next_id": 100, "next_asset": 1000, "latest": null, "releases": []}' > "$FAKE/state.json"
    echo '{"default_branch": "main", "next_id": 900, "next_asset": 5000, "latest": null, "releases": []}' > "$FAKE/mirror.json"
    printf '[package]\nname = "dbnova"\nversion = "0.8.0"\n' > "$FAKE/repo/Cargo.toml"
    changelog_with_080
    : > "$FAKE/requests.log"
    : > "$FAKE/output"
}

add_release() {   # add_release ID TAG TITOLO DRAFT
    local t
    t=$(mktemp)
    jq --argjson i "$1" --arg t "$2" --arg n "$3" --argjson d "$4" \
        '.releases += [{id: $i, tag_name: $t, name: $n, body: "vecchie note", draft: $d, target_commitish: "main", assets: []}]' \
        "$FAKE/state.json" > "$t"
    mv "$t" "$FAKE/state.json"
}

# run_cmd COMANDO [ARGOMENTI]: esegue un comando di rilascio.sh nella cartella finta, come in CI;
# l'uscita va in $FAKE/log, il codice di uscita in RC
run_cmd() {
    : > "$FAKE/output"
    set +e
    (cd "$FAKE/repo" && env RELEASES_REPO="${RUN_REPO:-prova/dbnova-finto}" GH_TOKEN=token-finto \
        GITHUB_OUTPUT="$FAKE/output" GITHUB_STEP_SUMMARY="$FAKE/summary" \
        GITHUB_RUN_ID=555 GITHUB_RUN_NUMBER=7 \
        bash "$SELF" __run "$@") > "$FAKE/log" 2>&1
    RC=$?
    set -e
}
as_tag_push() { export GITHUB_EVENT_NAME=push GITHUB_REF_TYPE=tag GITHUB_REF_NAME=v0.8.0 FAKE_TAG_MSG="Note della 0.8.0"; }
as_trial() { export GITHUB_EVENT_NAME=workflow_dispatch GITHUB_REF_TYPE=branch GITHUB_REF_NAME=main; unset FAKE_TAG_MSG || true; }
show_log() { sed 's/^/       | /' "$FAKE/log"; }
succeeds() { [ "$RC" = 0 ] || { show_log; return 1; }; }
fails_with() { [ "$RC" != 0 ] && grep -qF -- "$1" "$FAKE/log" || { show_log; return 1; }; }

# ogni POST e PATCH su una release (non i caricamenti dei file) ha tag_name e target_commitish
writes_keep_tag() {   # writes_keep_tag TAG [REPOSITORY]
    local api="https://api.github.com/repos/${2:-prova/dbnova-finto}/releases" line data n=0
    while IFS= read -r line; do
        case "$line" in
            "POST $api "* | "PATCH $api/"*)
                n=$((n + 1))
                data=${line#* * }
                jq -e --arg t "$1" '.tag_name == $t and .target_commitish == "main"' <<<"$data" >/dev/null \
                    || { echo "       senza tag_name/target_commitish giusti: $line" >&2; return 1; } ;;
        esac
    done < "$FAKE/requests.log"
    [ "$n" -gt 0 ]
}

dist_files() {   # i quattro file finti della versione 0.8.0
    printf 'exe finto\n' > "$FAKE/dist/Dbnova-Setup-0.8.0.exe"
    printf 'dmg finto\n' > "$FAKE/dist/Dbnova-0.8.0-macos.dmg"
    printf 'tgz finto\n' > "$FAKE/dist/Dbnova-0.8.0-linux-x86_64.tar.gz"
    printf 'deb finto\n' > "$FAKE/dist/dbnova_0.8.0_amd64.deb"
}

# ------------------------------------------------------------------ test
echo "GitHub finto: un PATCH di una draft senza tag_name fa perdere il tag (il comportamento vero)"
reset
add_release 10 v0.8.0 "Dbnova 0.8.0" true
(REPO=x; API=https://api.github.com/repos/x; UPLOADS=https://uploads.github.com/repos/x
 curl -sS -X PATCH -o /dev/null --data '{"name":"Dbnova 0.8.0","body":"b","draft":true}' "$API/releases/10" >/dev/null)
expect "la draft diventa untagged-..." state_is '.releases[0].tag_name | startswith("untagged-")' true

echo "repository delle release: RELEASES_REPO, altrimenti quello del workflow, altrimenti loSbarba/dbnova"
repo_of() { env -u RELEASES_REPO -u GITHUB_REPOSITORY "$@" bash -c 'source "$1"; printf %s "$REPO"' _ "$RILASCIO"; }
expect "RELEASES_REPO vince" test "$(repo_of RELEASES_REPO=a/uno GITHUB_REPOSITORY=b/due)" = a/uno
expect "senza RELEASES_REPO: GITHUB_REPOSITORY" test "$(repo_of GITHUB_REPOSITORY=b/due)" = b/due
expect "senza nessuno dei due: loSbarba/dbnova" test "$(repo_of)" = loSbarba/dbnova

echo "prepara, rilascio vero, nessuna draft: la crea con tag e ramo"
reset; as_tag_push
run_cmd cmd_prepara
expect "prepara riesce" succeeds
expect "una sola release, draft, tag v0.8.0" state_is '[.releases[] | select(.draft and .tag_name == "v0.8.0")] | length' 1
expect "titolo" state_is '.releases[0].name' "Dbnova 0.8.0"
expect "la descrizione inizia con le note del tag" state_is '.releases[0].body | startswith("Note della 0.8.0\n\n## Cosa cambia\n\n")' true
expect "la descrizione ha la sezione 0.8.0 di CHANGELOG.md" state_is \
    '.releases[0].body | contains("## Cosa cambia\n\n### Novità\n- Funzione nuova.\n\n### Correzioni\n- Errore corretto.\n\n## Installazione")' true
expect "nessun'altra sezione del changelog" state_is \
    '.releases[0].body | (contains("Cosa futura") or contains("Da non prendere") or contains("Vecchia modifica") or contains("\r"))' false
expect "installazione per Windows" state_is \
    '.releases[0].body | contains("Dbnova-Setup-0.8.0.exe") and contains("Windows ha protetto il PC") and contains("Ulteriori informazioni") and contains("Esegui comunque")' true
expect "installazione per macOS" state_is \
    '.releases[0].body | contains("Dbnova-0.8.0-macos.dmg") and contains("tasto destro > **Apri**") and contains("xattr -dr com.apple.quarantine /Applications/Dbnova.app")' true
expect "installazione per Linux" state_is \
    '.releases[0].body | contains("sudo apt install ./dbnova_0.8.0_amd64.deb") and contains("Dbnova-0.8.0-linux-x86_64.tar.gz") and contains("./install.sh")' true
expect "link al codice sorgente" state_is '.releases[0].body | contains("https://github.com/loSbarba/dbnova ")' true
expect "link alla Code signing policy" state_is \
    '.releases[0].body | contains("[Code signing policy](https://github.com/loSbarba/dbnova/blob/main/CODE_SIGNING.md)")' true
expect "le note in uscita (latest.json) sono solo la frase del tag" test "$(output_of notes)" = "Note della 0.8.0"
expect "release_id in uscita" test "$(output_of release_id)" = 100
expect "POST con tag_name e target_commitish" writes_keep_tag v0.8.0

echo "prepara rilanciata sulla stessa draft (il caso del bug): riusa la draft e il tag resta"
run_cmd cmd_prepara
expect "prepara riesce" succeeds
expect "stessa release (id 100)" test "$(output_of release_id)" = 100
expect "ancora una sola release" state_is '.releases | length' 1
expect "il tag è ancora v0.8.0" state_is '.releases[0].tag_name' v0.8.0
expect "PATCH con tag_name e target_commitish" writes_keep_tag v0.8.0

echo "prepara con una draft già diventata untagged-... con lo stesso titolo: la riusa e riallinea il tag"
reset; as_tag_push
add_release 20 untagged-7fe0ba0f9dd3196d5e44 "Dbnova 0.8.0" true
add_release 21 untagged-aaaaaaaaaaaaaaaaaaaa "Dbnova 0.7.9" true
run_cmd cmd_prepara
expect "prepara riesce" succeeds
expect "riusa la draft 20" test "$(output_of release_id)" = 20
expect "la draft 20 ha di nuovo il tag v0.8.0" state_is '.releases[] | select(.id == 20) | .tag_name' v0.8.0
expect "nessuna release nuova" state_is '.releases | length' 2
expect "la draft con un altro titolo non è toccata" state_is '.releases[] | select(.id == 21) | .tag_name' untagged-aaaaaaaaaaaaaaaaaaaa
expect "avviso nel log" grep -qF "aveva perso il tag" "$FAKE/log"

echo "prepara preferisce la draft con il tag giusto a una untagged con lo stesso titolo"
reset; as_tag_push
add_release 30 untagged-bbbbbbbbbbbbbbbbbbbb "Dbnova 0.8.0" true
add_release 31 v0.8.0 "Dbnova 0.8.0" true
run_cmd cmd_prepara
expect "riusa la draft 31" test "$(output_of release_id)" = 31

echo "prepara in prova con una draft PROVA untagged della stessa run: la riusa"
reset; as_trial
add_release 40 untagged-cccccccccccccccccccc "PROVA Dbnova 0.8.0 (run 7)" true
run_cmd cmd_prepara
expect "prepara riesce" succeeds
expect "riusa la draft 40" test "$(output_of release_id)" = 40
expect "tag di prova" state_is '.releases[] | select(.id == 40) | .tag_name' v0.8.0-prova-555
expect "in uscita prova=true" test "$(output_of prova)" = true

echo "changelog_section: sezioni, versioni con lo stesso inizio, file mancante"
reset
run_cmd changelog_section 0.8.0
expect "la 0.8.0 senza intestazione né righe vuote ai bordi" test "$(cat "$FAKE/log")" = "$(printf '### Novità\n- Funzione nuova.\n\n### Correzioni\n- Errore corretto.')"
run_cmd changelog_section 0.7.1
expect "l'ultima sezione del file" test "$(cat "$FAKE/log")" = "$(printf '### Miglioramenti\n- Vecchia modifica.')"
run_cmd changelog_section 0.8
expect "0.8 non prende 0.8.0" test ! -s "$FAKE/log"
run_cmd changelog_section 0.9.0
expect "versione assente: niente" test ! -s "$FAKE/log"
rm "$FAKE/repo/CHANGELOG.md"
run_cmd changelog_section 0.8.0
expect "senza CHANGELOG.md: niente, nessun errore" test "$RC-$(wc -c < "$FAKE/log" | tr -d ' ')" = 0-0

echo "prepara, rilascio vero, CHANGELOG.md senza la sezione della versione: si ferma prima di GitHub"
reset; as_tag_push
printf '%s\n' "# Registro delle modifiche" "" "## [Non rilasciato]" "" "## [0.7.1] - 2026-11" "- x" > "$FAKE/repo/CHANGELOG.md"
run_cmd cmd_prepara
expect "si ferma con l'errore" fails_with 'CHANGELOG.md non ha la sezione "## [0.8.0] - AAAA-MM-GG"'
expect "nessuna release creata" state_is '.releases | length' 0
expect "nessuna richiesta a GitHub" test ! -s "$FAKE/requests.log"

echo "prepara, rilascio vero, sezione della versione vuota: si ferma"
reset; as_tag_push
printf '%s\n' "## [Non rilasciato]" "- in arrivo" "" "## [0.8.0] - 2026-11-22" "" "" "## [0.7.1] - 2026-11" "- x" > "$FAKE/repo/CHANGELOG.md"
run_cmd cmd_prepara
expect "si ferma con l'errore" fails_with "o è vuota"
expect "nessuna release creata" state_is '.releases | length' 0

echo "prepara, rilascio vero, senza CHANGELOG.md: si ferma"
reset; as_tag_push
rm "$FAKE/repo/CHANGELOG.md"
run_cmd cmd_prepara
expect "si ferma con l'errore" fails_with "CHANGELOG.md non ha la sezione"

echo "prepara in prova senza la sezione della versione: testo segnaposto"
reset; as_trial
rm "$FAKE/repo/CHANGELOG.md"
run_cmd cmd_prepara
expect "prepara riesce" succeeds
expect "segnaposto nella descrizione" state_is \
    '.releases[0].body | contains("## Cosa cambia\n\n_Prova del workflow: CHANGELOG.md non ha ancora la sezione della versione 0.8.0._")' true
expect "installazione e sorgente comunque presenti" state_is \
    '.releases[0].body | contains("## Installazione") and contains("https://github.com/loSbarba/dbnova ") and contains("[Code signing policy](")' true

echo "prepara in prova con la sezione della versione: la usa"
reset; as_trial
run_cmd cmd_prepara
expect "prepara riesce" succeeds
expect "sezione 0.8.0 nella descrizione" state_is '.releases[0].body | contains("- Funzione nuova.") and (contains("Prova del workflow: CHANGELOG") | not)' true

echo "prepara con una release già pubblicata v0.8.0: si ferma"
reset; as_tag_push
add_release 50 v0.8.0 "Dbnova 0.8.0" false
run_cmd cmd_prepara
expect "si ferma con l'errore" fails_with "è già pubblicata"
expect "nessuna release nuova" state_is '.releases | length' 1

echo "carica + pubblica su una draft che ha perso il tag (stesso id di prepara): riallinea e pubblica"
reset; as_tag_push
run_cmd cmd_prepara
dist_files
export RELEASE_ID=100
run_cmd cmd_carica "$FAKE/dist/Dbnova-Setup-0.8.0.exe" "$FAKE/dist/Dbnova-0.8.0-macos.dmg" \
    "$FAKE/dist/Dbnova-0.8.0-linux-x86_64.tar.gz" "$FAKE/dist/dbnova_0.8.0_amd64.deb"
expect "carica riesce" succeeds
expect "quattro file nella draft" state_is '.releases[0].assets | length' 4
t=$(mktemp); jq '.releases[0].tag_name = "untagged-7fe0ba0f9dd3196d5e44"' "$FAKE/state.json" > "$t"; mv "$t" "$FAKE/state.json"
: > "$FAKE/requests.log"
export VERSION=0.8.0 TAG=v0.8.0 PROVA=false NOTES="Note della 0.8.0" RELEASE_ID=100
run_cmd cmd_pubblica
expect "pubblica riesce" succeeds
expect "pubblicata, con tag v0.8.0, come latest" state_is '.releases[0] | "\(.draft) \(.tag_name) \(.target_commitish)"' "false v0.8.0 main"
expect "è la latest" state_is '.latest' 100
expect "latest.json nella release" state_is '[.releases[0].assets[] | select(.name == "latest.json")] | length' 1
expect "ogni PATCH ha tag_name e target_commitish" writes_keep_tag v0.8.0
aid=$(state -r '.releases[0].assets[] | select(.name == "latest.json") | .id')
expect "latest.json: versione, note e sha256 di Windows" jq -e --arg s "$(sha256sum "$FAKE/dist/Dbnova-Setup-0.8.0.exe" | cut -d' ' -f1)" \
    '.version == "0.8.0" and .notes == "Note della 0.8.0" and .sha256 == $s and .platforms["windows-x64"].sha256 == $s
     and (.platforms | keys | sort) == ["linux-x64", "linux-x64-deb", "macos-arm64", "macos-x64", "windows-x64"]' "$FAKE/files/$aid" >/dev/null

echo "pubblica su una release con un altro tag: si ferma"
reset; as_tag_push
add_release 60 v0.7.9 "Dbnova 0.7.9" true
export VERSION=0.8.0 TAG=v0.8.0 PROVA=false NOTES="n" RELEASE_ID=60
run_cmd cmd_pubblica
expect "si ferma con l'errore" fails_with "non è quella del tag v0.8.0"
expect "il tag non è cambiato" state_is '.releases[0].tag_name' v0.7.9
expect "nessun PATCH" bash -c '! grep -q "^PATCH" "$FAKE/requests.log"'

echo "pubblica su una draft untagged con un titolo diverso: si ferma"
reset; as_tag_push
add_release 70 untagged-dddddddddddddddddddd "Dbnova 0.7.9" true
export RELEASE_ID=70
run_cmd cmd_pubblica
expect "si ferma con l'errore" fails_with "non la tocco"
expect "il tag non è cambiato" state_is '.releases[0].tag_name' untagged-dddddddddddddddddddd

echo "pubblica in prova: non pubblica"
reset; as_trial
run_cmd cmd_prepara
dist_files
export RELEASE_ID=100
run_cmd cmd_carica "$FAKE/dist/Dbnova-Setup-0.8.0.exe" "$FAKE/dist/Dbnova-0.8.0-macos.dmg" \
    "$FAKE/dist/Dbnova-0.8.0-linux-x86_64.tar.gz" "$FAKE/dist/dbnova_0.8.0_amd64.deb"
export VERSION=0.8.0 TAG=v0.8.0-prova-555 PROVA=true NOTES="Prova" RELEASE_ID=100
run_cmd cmd_pubblica
expect "pubblica riesce" succeeds
expect "resta draft con il tag di prova" state_is '.releases[0] | "\(.draft) \(.tag_name)"' "true v0.8.0-prova-555"
expect "nessuna latest" state_is '.latest' null

echo "pubblica con un file mancante: si ferma senza pubblicare"
reset; as_tag_push
run_cmd cmd_prepara
dist_files
export RELEASE_ID=100
run_cmd cmd_carica "$FAKE/dist/Dbnova-Setup-0.8.0.exe" "$FAKE/dist/Dbnova-0.8.0-macos.dmg" "$FAKE/dist/Dbnova-0.8.0-linux-x86_64.tar.gz"
export VERSION=0.8.0 TAG=v0.8.0 PROVA=false NOTES="n" RELEASE_ID=100
run_cmd cmd_pubblica
expect "si ferma con l'errore" fails_with "manca dbnova_0.8.0_amd64.deb"
expect "resta draft" state_is '.releases[0].draft' true

echo "ponte: scarica prima che la release sia pubblicata (rilascio vero): si ferma"
reset; as_tag_push
run_cmd cmd_prepara
dist_files
export RELEASE_ID=100
run_cmd cmd_carica "$FAKE/dist/Dbnova-Setup-0.8.0.exe" "$FAKE/dist/Dbnova-0.8.0-macos.dmg" \
    "$FAKE/dist/Dbnova-0.8.0-linux-x86_64.tar.gz" "$FAKE/dist/dbnova_0.8.0_amd64.deb"
export VERSION=0.8.0 TAG=v0.8.0 PROVA=false NOTES="Note della 0.8.0" RELEASE_ID=100
run_cmd cmd_scarica "$FAKE/copia" "$FAKE/descrizione.md"
expect "si ferma con l'errore" fails_with "non è ancora pubblicata"

echo "ponte, rilascio vero: dopo la pubblicazione copia la release nel secondo repository"
run_cmd cmd_pubblica
expect "pubblica riesce" succeeds
run_cmd cmd_scarica "$FAKE/copia" "$FAKE/descrizione.md"
expect "scarica riesce" succeeds
expect "i quattro file scaricati sono quelli compilati" bash -c 'for f in "$FAKE"/dist/*; do cmp -s "$f" "$FAKE/copia/$(basename "$f")" || exit 1; done'
expect "descrizione scaricata" grep -qF "## Cosa cambia" "$FAKE/descrizione.md"
: > "$FAKE/requests.log"
RUN_REPO=$MIRROR_FAKE MAIN_REPO=prova/dbnova-finto run_cmd cmd_specchio "$FAKE/copia" "$FAKE/descrizione.md"
expect "specchio riesce" succeeds
expect "copia pubblicata come latest, tag v0.8.0" mirror_is '.releases[0] as $r | "\($r.draft) \($r.tag_name) \(.latest == $r.id)"' "false v0.8.0 true"
expect "titolo della copia" mirror_is '.releases[0].name' "Dbnova 0.8.0"
expect "quattro file più latest.json" mirror_is '.releases[0].assets | map(.name) | sort | join(" ")' \
    "Dbnova-0.8.0-linux-x86_64.tar.gz Dbnova-0.8.0-macos.dmg Dbnova-Setup-0.8.0.exe dbnova_0.8.0_amd64.deb latest.json"
expect "stessa descrizione più il rimando al repository nuovo" mirror_is \
    '.releases[0].body | contains("## Cosa cambia") and contains("## Versioni successive") and contains("https://github.com/prova/dbnova-finto/releases")' true
expect "ogni POST e PATCH sulla copia ha tag_name e target_commitish" writes_keep_tag v0.8.0 "$MIRROR_FAKE"
expect "nessuna scrittura sul repository delle release" bash -c '! grep -E "^(POST|PATCH|DELETE) https://(api|uploads).github.com/repos/prova/dbnova-finto/" "$FAKE/requests.log"'
aid=$(jq -r '.releases[0].assets[] | select(.name == "latest.json") | .id' "$FAKE/mirror.json")
expect "latest.json della copia punta ai file della copia" jq -e \
    '[.url, (.platforms[] | .url)] | all(startswith("https://github.com/prova/copia-finta/releases/latest/download/"))' "$FAKE/files/$aid" >/dev/null
main_aid=$(state -r '.releases[0].assets[] | select(.name == "latest.json") | .id')
expect "stessi sha256 e note del latest.json originale" test \
    "$(jq -c '[.version, .notes, .sha256, (.platforms | map_values(.sha256))]' "$FAKE/files/$aid")" = \
    "$(jq -c '[.version, .notes, .sha256, (.platforms | map_values(.sha256))]' "$FAKE/files/$main_aid")"
expect "il repository delle release non cambia" state_is '"\(.releases | length) \(.latest)"' "1 100"

echo "ponte, rilascio vero, copia già pubblicata: si ferma senza toccarla"
RUN_REPO=$MIRROR_FAKE run_cmd cmd_specchio "$FAKE/copia" "$FAKE/descrizione.md"
expect "si ferma con l'errore" fails_with "è già pubblicata"
expect "ancora una sola release nella copia" mirror_is '.releases | length' 1

echo "ponte in prova: la copia resta draft PROVA"
reset; as_trial
run_cmd cmd_prepara
dist_files
export RELEASE_ID=100
run_cmd cmd_carica "$FAKE/dist/Dbnova-Setup-0.8.0.exe" "$FAKE/dist/Dbnova-0.8.0-macos.dmg" \
    "$FAKE/dist/Dbnova-0.8.0-linux-x86_64.tar.gz" "$FAKE/dist/dbnova_0.8.0_amd64.deb"
export VERSION=0.8.0 TAG=v0.8.0-prova-555 PROVA=true NOTES="Prova" RELEASE_ID=100
run_cmd cmd_pubblica
run_cmd cmd_scarica "$FAKE/copia" "$FAKE/descrizione.md"
expect "scarica dalla draft riesce" succeeds
RUN_REPO=$MIRROR_FAKE run_cmd cmd_specchio "$FAKE/copia" "$FAKE/descrizione.md"
expect "specchio riesce" succeeds
expect "draft PROVA con il tag di prova" mirror_is '.releases[0] | "\(.draft) \(.tag_name) \(.name)"' "true v0.8.0-prova-555 PROVA Dbnova 0.8.0 (run 7)"
expect "nessuna latest nella copia" mirror_is '.latest' null
expect "latest.json nella draft della copia" mirror_is '[.releases[0].assets[] | select(.name == "latest.json")] | length' 1

echo "ponte: specchio con un file mancante si ferma prima di GitHub"
rm "$FAKE/copia/dbnova_0.8.0_amd64.deb"
: > "$FAKE/requests.log"
RUN_REPO=$MIRROR_FAKE run_cmd cmd_specchio "$FAKE/copia" "$FAKE/descrizione.md"
expect "si ferma con l'errore" fails_with "Manca dbnova_0.8.0_amd64.deb"
expect "nessuna richiesta a GitHub" test ! -s "$FAKE/requests.log"

echo
echo "$PASSED controlli riusciti, $FAILED falliti"
[ "$FAILED" = 0 ]
