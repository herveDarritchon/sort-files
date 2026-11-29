#!/usr/bin/env bash
# Bash 3.2+ (macOS / Linux)
set -o pipefail

usage() {
    cat <<'HELP'
Usage : tri_fichiers.sh --source SOURCE [options] --rule CHAINE DOSSIER ...

Parcourt SOURCE récursivement et déplace les fichiers ordinaires vers le
répertoire de la première règle satisfaite. Les liens source ne sont pas suivis.

Options :
  -h, --help                    Afficher cette aide
  -s, --source SOURCE           Répertoire à analyser (obligatoire)
  -d, --destination RACINE      Racine facultative des destinations relatives
  -n, --dry-run                 Simuler sans modifier source ni destination
  -r, --rule CHAINE DOSSIER     CHAINE présente dans le nom OU le texte
      --rule-not CHAINE DOSSIER CHAINE absente du nom ET du texte (si texte)
      --otherwise DOSSIER       Destination des fichiers sans règle satisfaite
  -i, --ignore-case             Ignorer la casse
  -q, --hide-unmatched          Masquer les logs des fichiers non classés
  -p, --dashboard               Progression et bilan par destination, sans logs individuels
      --name-only               Chercher uniquement dans le nom
      --content-only            Chercher uniquement dans le contenu textuel
      --flat                    Ne pas conserver les sous-dossiers de SOURCE

Les chaînes sont littérales (pas des expressions régulières).
DOSSIER peut être absolu ou relatif au dossier courant (ou à --destination).
Les destinations absolues sont indépendantes de --destination.
Les dossiers manquants sont créés seulement lors du déplacement réel.
Par défaut, les sous-dossiers d'origine sont conservés sous DOSSIER.
Sans --otherwise, les fichiers non classés restent en place.
--dashboard compte les fichiers avant le traitement (liste en mémoire).
En mode dashboard, les fichiers non classés ne sont pas listés ;
les erreurs et conflits sont détaillés en fin de bilan (cause, source et cible).
Hors terminal, progression par paliers.
Les fichiers existants ne sont jamais volontairement écrasés.
SOURCE et les dossiers cibles ne doivent pas être imbriqués.
Les contenus binaires (PDF, Office, images, etc.) ne sont pas extraits.
Recherche textuelle par grep, dans l'encodage des octets du fichier.
L'ancienne syntaxe [options] SOURCE DESTINATION reste acceptée.

Exemples :
  tri_fichiers.sh -n -i -q -p --source ~/Downloads \
      --rule 'cof2' ~/Documents/JdR/COF2 \
      --rule 'tor2' ~/Documents/JdR/'The One Ring'/Documents

  tri_fichiers.sh -s ~/Downloads -d ~/Archives --flat \
      -r 'facture' 'Admin/Factures' --otherwise 'A_trier'
HELP
}

fail() { printf 'Erreur : %s\n' "$*" >&2; exit 2; }

need_value() { [[ -n "$1" ]] || fail 'La chaîne ne doit pas être vide.'; }

patterns=(); folders=(); kinds=(); positional=()
dry=0; ignore_case=0; flat=0; search_mode=both; otherwise=''
source_arg=''; root_arg=''; hide_unmatched=0; dashboard=0

while (( $# )); do
    case "$1" in
        -h|--help) usage; exit 0 ;;
        -n|--dry-run) dry=1; shift ;;
        -i|--ignore-case) ignore_case=1; shift ;;
        --flat) flat=1; shift ;;
        -q|--hide-unmatched) hide_unmatched=1; shift ;;
        -p|--dashboard) dashboard=1; shift ;;
        -s|--source)
            (( $# >= 2 )) && [[ -n "$2" ]] || fail "$1 attend un répertoire."
            [[ -z "$source_arg" ]] || fail 'SOURCE indiquée plusieurs fois.'
            source_arg=$2; shift 2 ;;
        -d|--destination)
            (( $# >= 2 )) && [[ -n "$2" ]] || fail "$1 attend un répertoire."
            [[ -z "$root_arg" ]] || fail 'DESTINATION indiquée plusieurs fois.'
            root_arg=$2; shift 2 ;;
        --name-only|--content-only)
            if [[ "$1" == --name-only ]]; then mode=name; else mode=content; fi
            [[ "$search_mode" == both || "$search_mode" == "$mode" ]] || fail 'Modes de recherche incompatibles.'
            search_mode=$mode; shift ;;
        -r|--rule|--rule-not)
            (( $# >= 3 )) || fail "$1 attend une chaîne et un dossier."
            need_value "$2"
            [[ "$2" != *$'\n'* ]] || fail 'Les chaînes multilignes ne sont pas prises en charge.'
            [[ -n "$3" ]] || fail "Dossier de règle vide."
            patterns+=("$2"); folders+=("$3")
            if [[ "$1" == --rule-not ]]; then kinds+=(not); else kinds+=(yes); fi
            shift 3 ;;
        --otherwise)
            (( $# >= 2 )) || fail '--otherwise attend un dossier.'
            [[ -n "$2" ]] || fail "Dossier de repli vide."
            otherwise=$2; shift 2 ;;
        --) shift; while (( $# )); do positional+=("$1"); shift; done ;;
        -*) fail "Option inconnue : $1 (voir --help)" ;;
        *) positional+=("$1"); shift ;;
    esac
done

# Compatibilité avec l'ancienne syntaxe positionnelle.
if (( ${#positional[@]} )); then
    (( ${#positional[@]} == 2 )) && [[ -z "$source_arg" && -z "$root_arg" ]] ||
        fail 'Utiliser --source (et éventuellement --destination), ou SOURCE DESTINATION.'
    source_arg=${positional[0]}; root_arg=${positional[1]}
fi
[[ -n "$source_arg" ]] || fail 'Indiquer --source SOURCE (voir --help).'
(( ${#patterns[@]} > 0 )) || [[ -n "$otherwise" ]] || fail 'Indiquer au moins une règle ou --otherwise.'

src=$(cd -P -- "$source_arg" 2>/dev/null && pwd -P) || fail 'SOURCE inaccessible.'
[[ "$src" != / ]] || fail 'SOURCE ne peut pas être la racine /.'
cwd=$(pwd -P) || fail 'Répertoire courant inaccessible.'

# Résout les composants existants physiquement, accepte plusieurs niveaux
# manquants et les slashs finaux, sans créer de répertoire.
resolve_directory() {
    local rest=$1 current=/ part next
    [[ "$rest" == /* ]] || rest=$cwd/$rest
    rest=${rest#/}
    while [[ -n "$rest" ]]; do
        part=${rest%%/*}
        if [[ "$rest" == */* ]]; then rest=${rest#*/}; else rest=''; fi
        case "$part" in
            ''|.) continue ;;
            ..)
                # Un parent après un dossier inexistant est ambigu : refuser.
                [[ -d "$current" ]] || return 1
                current=$(cd -P -- "$current/.." 2>/dev/null && pwd -P) || return 1
                continue ;;
        esac
        next=${current%/}/$part
        if [[ -d "$next" ]]; then
            current=$(cd -P -- "$next" 2>/dev/null && pwd -P) || return 1
        elif [[ -e "$next" || -L "$next" ]]; then
            return 1
        else
            current=$next
        fi
    done
    printf '%s\n' "$current"
}

# Vérifie aussi les identités de dossiers pour les volumes insensibles à la casse.
validate_destination() {
    local dest=$1 parent
    [[ "$dest" != / ]] || return 1
    case "$dest/" in "$src/"*) return 1 ;; esac
    case "$src/" in "$dest/"*) return 1 ;; esac
    parent=$dest
    while [[ "$parent" != / ]]; do
        [[ ! "$parent" -ef "$src" ]] || return 1
        parent=${parent%/*}; parent=${parent:-/}
    done
    parent=$src
    while [[ "$parent" != / ]]; do
        [[ ! "$parent" -ef "$dest" ]] || return 1
        parent=${parent%/*}; parent=${parent:-/}
    done
    return 0
}

root=$cwd
if [[ -n "$root_arg" ]]; then
    root=$(resolve_directory "$root_arg") || fail "Racine de destination invalide : $root_arg"
fi
resolve_target() {
    local raw=$1 dest
    [[ "$raw" == /* ]] || raw=${root%/}/$raw
    dest=$(resolve_directory "$raw") || return 1
    validate_destination "$dest" || return 1
    printf '%s\n' "$dest"
}

# Valider toutes les cibles avant de déplacer le moindre fichier.
for (( j=0; j<${#folders[@]}; j++ )); do
    resolved=$(resolve_target "${folders[j]}") || fail "Destination invalide ou imbriquée avec SOURCE : ${folders[j]}"
    folders[j]=$resolved
done
if [[ -n "$otherwise" ]]; then
    resolved=$(resolve_target "$otherwise") || fail "Destination de repli invalide ou imbriquée avec SOURCE : $otherwise"
    otherwise=$resolved
fi

command -v grep >/dev/null || fail 'grep est requis.'
if [[ "$search_mode" != name ]]; then command -v file >/dev/null || fail 'file est requis.'; fi

grep_flags=(-F -q)
(( ignore_case )) && grep_flags+=(-i)

# Refuse les liens et les fichiers ordinaires sur le chemin des dossiers cibles.
# Aucun mkdir dans cette fonction : elle sert aussi en simulation.
check_directory_path() {
    local relative=${1#/} current="" part
    blocked_component=''
    while [[ -n "$relative" ]]; do
        part=${relative%%/*}
        if [[ "$relative" == */* ]]; then relative=${relative#*/}; else relative=''; fi
        current=$current/$part
        if [[ -L "$current" || ( -e "$current" && ! -d "$current" ) ]]; then
            blocked_component=$current
            return 1
        fi
    done
}

# Retour 0 = présent, 1 = absent, 2 = erreur (ne jamais déplacer sur erreur).
# Une fois un nom concordant trouvé, il est inutile de lire le contenu.
contains() {
    local needle=$1 rc output
    read_detail=''
    if [[ "$search_mode" != content ]]; then
        output=$(grep "${grep_flags[@]}" -e "$needle" 2>&1 <<< "$name")
        rc=$?
        (( rc == 0 )) && return 0
        if (( rc != 1 )); then
            read_detail="grep (nom), code $rc : ${output:-aucun message}"
            return 2
        fi
    fi
    [[ "$search_mode" != name ]] || return 1
    if [[ "$text_kind" == unknown ]]; then
        output=$(file -b --mime-encoding "$path" 2>&1)
        rc=$?
        if (( rc != 0 )); then
            read_detail="file --mime-encoding, code $rc : ${output:-aucun message}"
            return 2
        fi
        text_kind=$output
        # file peut signaler un problème dans sa sortie malgré un code 0.
        case "$text_kind" in
            binary|us-ascii|utf-*|iso-*|unknown-8bit|ebcdic|non-iso-extended-ascii) ;;
            *) read_detail="file --mime-encoding : réponse inattendue : ${output:-sortie vide}"; return 2 ;;
        esac
    fi
    [[ "$text_kind" != binary ]] || return 1
    output=$(grep -a "${grep_flags[@]}" -e "$needle" "$path" 2>&1)
    rc=$?
    (( rc <= 1 )) && return "$rc"
    read_detail="grep (contenu), code $rc : ${output:-aucun message}"
    return 2
}

# Les compteurs de destination regroupent les règles qui visent le même dossier.
report_dirs=(); report_moved=(); report_skipped=(); report_errors=()
register_destination() {
    local dir=$1 k
    for (( k=0; k<${#report_dirs[@]}; k++ )); do
        [[ "${report_dirs[k]}" == "$dir" ]] && return 0
    done
    report_dirs+=("$dir"); report_moved+=(0); report_skipped+=(0); report_errors+=(0)
}
if (( dashboard )); then
    for dir in "${folders[@]}"; do register_destination "$dir"; done
    [[ -z "$otherwise" ]] || register_destination "$otherwise"
fi

# Une entrée vide marque la fin d'un inventaire réussi. Aucun nom de fichier
# ne peut être vide. Le mode dashboard refuse de déplacer si find a échoué.
{ find "$src" -type f -print0 && printf '\0'; } | (
    moved=0; skipped=0; errors=0; unmatched=0; processed=0; total=0
    read_errors=0; planned=(); inventory_ok=0; live=0; line_active=0
    last_percent=-1; last_tick=-1; last_bucket=-1
    error_details=(); conflict_details=(); planned_sources=()
    if (( dashboard )) && [[ -t 1 && "${TERM:-dumb}" != dumb ]]; then live=1; fi

    clear_progress() {
        if (( line_active )); then printf '\r\033[K'; line_active=0; fi
        return 0
    }
    diagnostic() {
        local kind=$1 source=$2 target=$3 reason=$4 message
        printf -v message '  Source : %q\n' "$source"
        if [[ -n "$target" ]]; then
            printf -v message '%s  Cible  : %q\n' "$message" "$target"
        fi
        # %q pour les caractères de contrôle ; conserver le texte normal lisible.
        if [[ "$reason" == *[[:cntrl:]]* ]]; then printf -v reason '%q' "$reason"; fi
        printf -v message '%s  Cause  : %s\n' "$message" "$reason"
        if (( dashboard )); then
            if [[ "$kind" == CONFLIT ]]; then conflict_details+=("$message"); else error_details+=("$message"); fi
        else
            printf '[%s]\n%s' "$kind" "$message" >&2
        fi
    }
    print_details() {
        local k
        printf '\n=== DETAILS DES CONFLITS (%d) ===\n' "$skipped"
        if (( ${#conflict_details[@]} == 0 )); then printf 'Aucun conflit.\n'; fi
        for (( k=0; k<${#conflict_details[@]}; k++ )); do
            printf '\n[CONFLIT %d]\n%s' "$((k+1))" "${conflict_details[k]}"
        done
        printf '\n=== DETAILS DES ERREURS (%d) ===\n' "$errors"
        if (( ${#error_details[@]} == 0 )); then printf 'Aucune erreur.\n'; fi
        for (( k=0; k<${#error_details[@]}; k++ )); do
            printf '\n[ERREUR %d]\n%s' "$((k+1))" "${error_details[k]}"
        done
    }
    progress() {
        local percent filled bar rest bucket
        (( dashboard )) || return 0
        if (( total == 0 )); then percent=100; else percent=$((processed*100/total)); fi
        bucket=$((percent/10))
        if (( live )); then
            # Limite le rafraîchissement à un changement de pourcentage ou de seconde.
            if (( percent == last_percent && SECONDS == last_tick && line_active && processed < total )); then return 0; fi
        else
            if (( bucket == last_bucket && processed != total )); then return 0; fi
        fi
        last_percent=$percent; last_tick=$SECONDS; last_bucket=$bucket
        filled=$((percent/5))
        printf -v bar '%*s' "$filled" ''; bar=${bar// /#}
        printf -v rest '%*s' "$((20-filled))" ''; rest=${rest// /-}
        if (( live )); then printf '\r\033[K'; fi
        printf '[%s%s] %3d%% | %d/%d | %s:%d | NC:%d | C:%d | E:%d' \
            "$bar" "$rest" "$percent" "$processed" "$total" "$action_label" "$moved" "$unmatched" "$skipped" "$errors"
        if (( live )); then line_active=1; else printf '\n'; fi
        return 0
    }
    destination_index() {
        local k
        report_index=-1
        (( dashboard )) || return 0
        for (( k=0; k<${#report_dirs[@]}; k++ )); do
            if [[ "${report_dirs[k]}" == "$1" ]]; then report_index=$k; return 0; fi
        done
    }
    record_move() {
        (( moved++ ))
        if (( report_index >= 0 )); then (( report_moved[report_index]++ )); fi
        return 0
    }
    record_conflict() {
        (( skipped++ ))
        if (( report_index >= 0 )); then (( report_skipped[report_index]++ )); fi
        return 0
    }
    record_error() {
        (( errors++ ))
        if (( report_index >= 0 )); then (( report_errors[report_index]++ )); fi
        return 0
    }
    process_file() {
        local path=$1 name relative text_kind target_folder bad j rc target_dir target conflict previous report_index=-1
        local read_detail blocked_component output reason k other_source
        name=${path##*/}; relative=${path#"$src/"}; text_kind=unknown
        target_folder=''; bad=0
        for (( j=0; j<${#patterns[@]}; j++ )); do
            contains "${patterns[j]}"; rc=$?
            if (( rc > 1 )); then
                diagnostic ERREUR "$path" "" "Lecture impossible avant classement — règle ${patterns[j]} ; $read_detail"
                record_error; (( read_errors++ )); return 0
            fi
            if [[ ( ${kinds[j]} == yes && $rc == 0 ) || ( ${kinds[j]} == not && $rc == 1 ) ]]; then
                target_folder=${folders[j]}; break
            fi
        done
        [[ -n "$target_folder" ]] || target_folder=$otherwise
        if [[ -z "$target_folder" ]]; then
            if (( !hide_unmatched && !dashboard )); then printf '[NON CLASSE] %q\n' "$path"; fi
            (( unmatched++ )); return 0
        fi
        destination_index "$target_folder"
        if (( !flat )) && [[ "$relative" == */* ]]; then
            target_folder=$target_folder/${relative%/*}
        fi
        target_dir=$target_folder
        target=$target_dir/$name
        if ! check_directory_path "$target_folder"; then
            diagnostic ERREUR "$path" "$target" "Dossier cible bloqué (fichier ou lien symbolique) : $blocked_component"
            record_error; return 0
        fi
        if [[ -e "$target" || -L "$target" ]]; then
            diagnostic CONFLIT "$path" "$target" "La cible existe déjà (fichier, dossier ou lien) ; source conservée."
            record_conflict; return 0
        fi
        if (( dry )); then
            conflict=0
            for (( k=0; k<${#planned[@]}; k++ )); do
                previous=${planned[k]}
                case "$target/" in "$previous/"*) conflict=1; break ;; esac
                case "$previous/" in "$target/"*) conflict=1; break ;; esac
            done
            if (( conflict )); then
                diagnostic CONFLIT "$path" "$target" "Conflit simulé avec la cible $previous, déjà prévue pour ${planned_sources[k]} ; source conservée."
                record_conflict; return 0
            fi
            planned+=("$target"); planned_sources+=("$path")
            if (( !dashboard )); then printf '[DRY-RUN] %q -> %q\n' "$path" "$target"; fi
            record_move; return 0
        fi
        output=$(mkdir -p -- "$target_dir" 2>&1); rc=$?
        if (( rc != 0 )); then
            diagnostic ERREUR "$path" "$target" "mkdir, code $rc : ${output:-aucun message}"
            record_error; return 0
        fi
        if ! check_directory_path "$target_folder"; then
            diagnostic ERREUR "$path" "$target" "Dossier cible bloqué après création : $blocked_component"
            record_error; return 0
        fi
        if [[ -e "$target" || -L "$target" ]]; then
            diagnostic CONFLIT "$path" "$target" "La cible est apparue pendant le traitement ; source conservée."
            record_conflict; return 0
        fi
        output=$(mv -n -- "$path" "$target" 2>&1); rc=$?
        if (( rc == 0 )) && [[ ! -e "$path" && ! -L "$path" ]]; then
            if (( !dashboard )); then printf '[DEPLACE] %q -> %q\n' "$path" "$target"; fi
            record_move
        elif (( rc == 0 )) && [[ -e "$target" || -L "$target" ]]; then
            diagnostic CONFLIT "$path" "$target" "mv -n : cible présente, source non déplacée. ${output}"
            record_conflict
        else
            diagnostic ERREUR "$path" "$target" "mv, code $rc : ${output:-source toujours présente ou état inattendu}"
            record_error
        fi
        return 0
    }

    if (( dry )); then label='déplacements prévus'; action_label='Prevu'; else label='fichiers déplacés'; action_label='Deplace'; fi
    if (( dashboard )); then
        printf 'Inventaire des fichiers...\n'
        files=()
        while IFS= read -r -d '' path; do
            if [[ -z "$path" ]]; then inventory_ok=1; break; fi
            files+=("$path")
        done
        if (( !inventory_ok )); then
            printf '[ERREUR] Inventaire incomplet ; aucun déplacement effectué.\n' >&2
            exit 1
        fi
        total=${#files[@]}
        if (( dry )); then printf '\nMODE SIMULATION — aucun déplacement réel\n'; else printf '\nMODE DEPLACEMENT\n'; fi
        printf 'NC = non classés ; C = conflits ; E = erreurs\n'
        progress
        for path in "${files[@]}"; do
            process_file "$path"
            (( processed++ ))
            progress
        done
        if (( line_active )); then printf '\n'; line_active=0; fi
        printf '\n%-10s %9s %9s %s\n' "$action_label" 'Conflits' 'Erreurs' 'Destination'
        printf '%s\n' '--------------------------------------------------------------------------'
        for (( k=0; k<${#report_dirs[@]}; k++ )); do
            # %s conserve la lisibilité des chemins avec espaces ; %q protège
            # les noms contenant un retour à la ligne ou des caractères de contrôle.
            dir=${report_dirs[k]}
            if [[ "$dir" == *[[:cntrl:]]* ]]; then printf -v dir '%q' "$dir"; fi
            printf '%-10d %9d %9d %s\n' "${report_moved[k]}" "${report_skipped[k]}" "${report_errors[k]}" "$dir"
        done
        if (( read_errors )); then printf 'Erreurs de lecture avant classement : %d\n' "$read_errors"; fi
        printf '\nFichiers analysés : %d\n' "$processed"
    else
        while IFS= read -r -d '' path; do
            if [[ -z "$path" ]]; then inventory_ok=1; break; fi
            process_file "$path"
        done
        if (( !inventory_ok )); then printf '[ERREUR] Parcours de la source incomplet.\n' >&2; (( errors++ )); fi
    fi
    printf '\nBilan : %d %s, %d non classés, %d conflits, %d erreurs.\n' \
        "$moved" "$label" "$unmatched" "$skipped" "$errors"
    if (( dashboard )); then print_details; fi
    (( errors == 0 && skipped == 0 ))
)
