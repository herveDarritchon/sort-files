# Implementation plan — `--config` : commande `clean`

**Issue**: https://github.com/herveDarritchon/sort-files/issues/29 (bloquée par #28, fusionné via PR #38 : `ConfigFile`, `Parsed::Undo`, `parse_undo` existent sur `main`)
**ADR**: aucun
**Modules impactés**: `src/config_file.rs`, `src/cli.rs` (`Parsed`, `parse_from`, aide `--config`), `src/main.rs`, `tests/config.rs`, `README.md` §4.1 (et §8.7 clean)

## 1. Objectif
Le champ `command` du JSON `--config` accepte aussi `clean`, avec les mêmes clés que `undo` (`journal`, `dry_run`, `format`, `quiet`). `command: clean` agit comme `sort-files clean` ; les clés de tri sont refusées.

## 2. Périmètre
### Inclus
- Valeur `clean` pour `command`, branche de chargement réutilisant celle d'`undo`.
- Refus des clés de tri avec `clean` (même message que pour `undo`, nom de commande adapté).
- Mise à jour du message « command invalide » (valeurs permises : `sort`, `undo`, `clean`).
- Tests unitaires + intégration ; doc README et aide `--help`.

### Hors périmètre
- Logique de `clean.rs`, format du journal, nouvelles clés propres à `clean`.
- Combinaison de `--config` avec d'autres options (reste exclusif).
- Toute autre valeur de `command`.

## 3. État existant (après #28)
- `config_file.rs` : `enum ConfigFile { Sort(RawOptions), Undo(UndoConfig) }` ; `parse` lit `command` via `opt_text` puis `match` (`None | "sort"`, `"undo"`, sinon « invalide … (attendu : sort ou undo) ») ; `parse_undo(obj)` vérifie `UNDO_KEYS` (message « n'est pas utilisable avec command « undo » ») puis construit un `UndoConfig` (`journal`, `dry_run`, `format_field`, `quiet`).
- `cli.rs` : `pub type CleanConfig = UndoConfig` (mêmes champs, déjà prévu) ; `parse_from` mappe `ConfigFile::Undo` → `Parsed::Undo` ; `main.rs` : `Parsed::Undo(c) => exit(undo::run(&c))`. `clean::run(&CleanConfig) -> i32` existe (codes 0/1/2, journal absent = le plus récent).
- Tests existants à adapter : `config_file.rs::command_errors` et `tests/config.rs::config_undo_refuses_sort_keys_and_unknown_command` utilisent `"clean"` comme valeur **invalide** → à remplacer par une valeur réellement inconnue (ex. `"purge"`).
- Tests de référence `clean` : `tests/clean.rs` (`tools()`, `png`, `convert`, `plain_moves_and_old_conversions_are_ignored`, `missing_or_invalid_journal_exits_2`, `json_format_one_line_per_original`). Les scénarios de conversion exigent `cwebp`/`ffmpeg` (ignorés sinon) ; les autres n'en ont pas besoin.

## 4. Décisions d'architecture
- **Variante dédiée `ConfigFile::Clean(CleanConfig)`** et **`Parsed::Clean(CleanConfig)`**, plutôt qu'un champ « commande » dans `UndoConfig` : garde le typage fort (le dispatcher `main.rs` choisit `clean::run` ou `undo::run` sans condition runtime) et reste symétrique avec la CLI (`parse_undo`/`parse_clean`).
- **Un seul parseur partagé** : renommer/généraliser `parse_undo(obj)` en `parse_journal_command(obj, name: &str)` (clés admises = `UNDO_KEYS`, renommé `JOURNAL_COMMAND_KEYS`), le nom de commande n'intervenant que dans le message d'erreur. `parse` mappe `"undo"` → `Undo`, `"clean"` → `Clean`. Aucune duplication de logique.
- **Message** : `« source » n'est pas utilisable avec command « clean » (clés admises : journal, dry_run, format, quiet).` ; `« command » invalide « x » (attendu : sort, undo ou clean).`
- Pas de nouvelle dépendance ; `clean.rs`/`undo.rs` inchangés.

## 5. Plan de travail
1. `config_file.rs` : généraliser le parseur (`name`), ajouter `ConfigFile::Clean`, la branche `"clean"`, mettre à jour le message d'erreur de `command`.
2. `cli.rs` : `Parsed::Clean(CleanConfig)` ; `parse_from` mappe `ConfigFile::Clean` ; texte d'aide `--config` (mentionner `clean`).
3. `main.rs` : `Parsed::Clean(c) => exit(clean::run(&c))`.
4. Adapter les 2 tests utilisant `"clean"` comme invalide (→ `"purge"`).
5. Tests unitaires et d'intégration (§7).
6. README §4.1 : `command` accepte `clean` (mêmes clés que `undo`), exemple ; renvoi vers §8 clean.
7. `./scripts/check.sh` jusqu'au vert.

## 6. Fichiers probablement modifiés
- `src/config_file.rs`
- `src/cli.rs`
- `src/main.rs`
- `tests/config.rs`
- `README.md` (§4.1)

## 7. Tests attendus
Unitaires (`config_file`) :
- `command:"clean"` seul → `Clean` avec défauts (`journal` None, `dry_run`/`quiet` false, `format` Text) ; les 4 clés transmises.
- Clé de tri (`source`, `rules`, `compress`, `on_conflict`, `verbose`, `report`) avec `clean` → « n'est pas utilisable avec command « clean » » ; clé inconnue (`couleur`) → message existant.
- `command` : `"purge"`, `"Clean"` → « invalide … (attendu : sort, undo ou clean) » ; `3` → « doit être une chaîne ».
- `format`/`quiet`/`journal` invalides avec `clean` → mêmes messages que pour `undo`.

Intégration (`tests/config.rs`, binaire réel) :
- **Tri avec conservation puis nettoyage** (`compress` + `keep_originals`, journal explicite) → original supprimé, converti conservé, dossier d'origine vidé supprimé, code 0 ; **ignoré si `cwebp`/`ffmpeg` absents** (même garde que `tests/clean.rs::tools`).
- Toujours exécuté (sans outils) : tri simple via config puis `clean` via config → code 0, rien supprimé (les déplacements simples sont ignorés), fichiers déplacés intacts.
- Journal absent = dernier journal ; `dry_run: true` → rien supprimé ; `format: "json"` → lignes JSON valides ; `quiet: true`.
- Clé de tri avec `clean` → code 2, message clair, rien touché ; `command` inconnue → code 2, valeurs permises listées.
- Journal introuvable → code 2, même code et même message que `sort-files clean`.
- Non-régression : suites existantes vertes (dont `undo` via config).

## 8. Risques et mitigations
- **Tests existants qui utilisaient `clean` comme valeur invalide** → adaptés explicitement (étape 4), sinon échec trompeur.
- **Outils absents** → scénario de conversion ignoré proprement ; le chemin de dispatch est couvert sans outils par le test « déplacements simples ignorés ».
- **Régression d'`undo` via config** → l'extraction du parseur partagé est couverte par les tests `undo` existants (#28), qui doivent rester verts sans modification.
- **Écriture hors sandbox** → journal par défaut isolé par `XDG_STATE_HOME` dans les helpers.

## 9. Stop criteria
- Besoin de modifier `clean.rs`, `undo.rs`, le moteur ou ajouter une dépendance → s'arrêter et rapporter.
- Un message CLI existant change ou un test existant (hors les 2 adaptations prévues) casse → corriger avant de poursuivre.
- `./scripts/check.sh` doit passer avant tout commit.
