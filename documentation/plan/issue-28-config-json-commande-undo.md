# Implementation plan — `--config` : commande `undo`

**Issue**: https://github.com/herveDarritchon/sort-files/issues/28 (bloquée par #22, fusionné ; #23 à #27 fusionnés : `config_file.rs` à jour sur `main`)
**ADR**: aucun
**Modules impactés**: `src/config_file.rs`, `src/cli.rs` (`parse_from`, `Parsed`, aide `--config`), `src/main.rs`, `tests/config.rs`, `README.md` §4.1 (et §8.6)

## 1. Objectif
Le JSON `--config` accepte `command` (`sort` par défaut, ou `undo`). Avec `undo`, le fichier pilote `sort-files undo` : clés `journal` (optionnel), `dry_run`, `format`, `quiet`. Toute clé propre au tri est refusée avec `undo`. Une valeur de `command` inconnue est refusée.

## 2. Périmètre
### Inclus
- Clé racine `command` (`sort` | `undo`).
- Branche `undo` du chargeur produisant un `UndoConfig`, exécuté comme `sort-files undo`.
- Refus explicite des clés de tri avec `undo`, et des valeurs inconnues de `command`.
- Tests unitaires + intégration (tri puis annulation) ; doc README et aide `--help`.

### Hors périmètre
- `command: "clean"` : non demandé (valeur « inconnue » pour l'instant).
- Logique d'annulation (`undo.rs`), format du journal.
- Nouvelles clés propres à `undo`.
- Combinaison de `--config` avec d'autres options CLI (reste exclusif).

## 3. État existant
- `config_file::load` renvoie `Result<RawOptions, String>` ; `parse_from` (`cli.rs:324`) l'enchaîne avec `build_config` et renvoie `Parsed::Run(Box<Config>)`. `Parsed` n'a que `Run` et `Completions` ; `main.rs` ne gère que ces deux cas après les sous-commandes `clean`/`undo` déjà détournées par `args[1]`.
- `UndoConfig` (`cli.rs`) : `journal: Option<String>`, `dry_run`, `format: Format`, `quiet` — exactement les clés de l'issue. `undo::run(&UndoConfig) -> i32` résout le journal (absent = le plus récent du dossier d'état, via `resolve_journal`) et renvoie 0/1/2.
- Aucune validation croisée côté `undo` (pas de conflit `format`/`quiet`).
- En CLI, un chemin de journal relatif est relatif au dossier courant du processus ; `undo` le lit tel quel → cohérent avec « relatifs au dossier courant » des autres clés.
- Parsing de `format` actuellement **inline** dans `parse` (match `text`/`json`) : à extraire pour être partagé avec la branche `undo`.
- `check_keys(obj, &KEYS, "")` valide les clés racine ; `bool_field`, `opt_text` réutilisables.
- Tests de référence : `tests/undo.rs` (aller-retour `roundtrip_restores_files_and_recreates_folders`, `defaults_to_most_recent_journal`), `tests/config.rs` (`json_for`, `run_config`) ; journal par défaut isolé par `XDG_STATE_HOME` dans `common::run_in`.
- Les tests « clé inconnue » utilisent `couleur` (#27) : toujours valides.

## 4. Décisions d'architecture
- **Type de retour de `load`** : un enum `ConfigFile { Sort(RawOptions), Undo(UndoConfig) }` (dans `config_file.rs`). Alternative écartée : champ `command` dans `RawOptions` — ferait porter à tout le chemin de tri une notion qui ne le concerne pas.
- **`Parsed::Undo(UndoConfig)`** : `parse_from` mappe `ConfigFile::Sort` → `build_config` → `Parsed::Run`, et `ConfigFile::Undo` → `Parsed::Undo`. `main.rs` : `Parsed::Undo(c) => exit(undo::run(&c))`. Réutilise `undo::run` sans duplication.
- **Lecture de `command` en premier** (avant `check_keys`) pour choisir la liste de clés admises : `sort`/absent → `KEYS` actuelles + `command` ; `undo` → `["command","journal","dry_run","format","quiet"]`.
- **Clés de tri avec `undo`** : message dédié, plus clair que « clé inconnue » : `« source » n'est pas utilisable avec command « undo » (clés admises : journal, dry_run, format, quiet).` Implémentation : une clé présente dans `KEYS` mais hors liste `undo` → ce message ; clé totalement inconnue → message « clé inconnue » existant.
- **`command` inconnue** : `« command » invalide « x » (attendu : sort ou undo).` ; type non-chaîne : `« command » doit être une chaîne de caractères.` Casse respectée (cohérent avec `on_conflict`, `format`).
- **Factorisation minimale** : extraire `format_field(obj)` (existant, déplacé) et le réutiliser ; pas d'autre refactor.
- Pas de nouvelle dépendance ; `undo.rs` inchangé.

## 5. Plan de travail
1. `config_file.rs` : introduire `ConfigFile`, lecture de `command`, branche `undo` (clés admises, `journal`/`dry_run`/`format`/`quiet`), extraction de `format_field`, ajout de `"command"` aux clés de tri. `load` renvoie `ConfigFile`.
2. `cli.rs` : `Parsed::Undo(UndoConfig)` ; adapter `parse_from` ; mettre à jour le texte d'aide `--config` (clé `command`, voir `cli.rs` ~29).
3. `main.rs` : traiter `Parsed::Undo`.
4. Adapter les tests unitaires existants de `config_file` (qui appellent `parse(...)` et lisent des `RawOptions`) via un petit helper de test renvoyant la variante `Sort` ; ajouter les nouveaux (§7).
5. Tests d'intégration `tests/config.rs`.
6. README §4.1 (clé `command`, exemple `undo`, règles de refus) ; renvoi depuis §8.6 ; cohérence avec l'aide.
7. `./scripts/check.sh` jusqu'au vert.

## 6. Fichiers probablement modifiés
- `src/config_file.rs`
- `src/cli.rs` (`Parsed`, `parse_from`, texte d'aide)
- `src/main.rs`
- `tests/config.rs`
- `README.md` (§4.1, éventuellement §8.6)

## 7. Tests attendus
Unitaires (`config_file`) :
- `command` absent ou `"sort"` → variante `Sort` identique à avant.
- `command:"undo"` seul → `Undo` avec défauts (`journal` None, `dry_run`/`quiet` false, `format` Text) ; les 4 clés transmises.
- Clé de tri (`source`, `rules`, `compress`, `on_conflict`, `verbose`…) avec `undo` → message « n'est pas utilisable avec command « undo » » ; clé inconnue (`couleur`) → message existant.
- `command` : `"clean"`, `"Undo"` → « invalide … (attendu : sort ou undo) » ; `3` → « doit être une chaîne ».
- `format` invalide / booléen mal typé / `journal` vide ou multiligne en mode `undo` → mêmes messages que pour le tri.

Intégration (`tests/config.rs`, binaire réel) :
- **Aller-retour** : tri via config (`journal` relatif, ex. `run.jsonl`), puis config `undo` avec le même `journal` → fichiers restaurés (arbres source identiques à l'état initial), code 0.
- **Journal absent = dernier journal** : tri sans clé `journal` (journal par défaut isolé), puis config `undo` sans `journal` → restauration.
- `dry_run: true` avec `undo` → rien restauré, bilan « restaurations prévues ».
- `format: "json"` avec `undo` → stdout = lignes JSON valides ; `quiet: true` → bilan seul.
- Clé de tri avec `undo` → code 2, message clair, rien touché.
- `command` inconnue → code 2, valeurs permises listées.
- Journal introuvable → code 2 comme `sort-files undo` (message identique).
- Non-régression : toutes les suites existantes vertes.

## 8. Risques et mitigations
- **Changement de signature de `load`** : impacte les tests unitaires existants → helper de test unique, pas de réécriture massive.
- **`journal` : même nom, deux sens** (journal à écrire en tri, à lire en undo) → documenté dans le README ; tests dédiés des deux sens.
- **Divergence avec la CLI sur `undo`** (defaults, messages) → ne pas ré-implémenter : passer par `UndoConfig` et `undo::run`.
- **Chemin relatif** : résolu par le processus (dossier courant), comme `sort-files undo` ; test avec chemin relatif via `run_config` (cwd = `sb.tmp`).
- **Écriture hors sandbox** : journal par défaut isolé par `XDG_STATE_HOME` ; vérifier qu'aucun test n'écrit dans le vrai `$HOME`.

## 9. Stop criteria
- Besoin de modifier `undo.rs`, le moteur de tri, `Config`, ou d'ajouter une dépendance → s'arrêter et rapporter.
- Un message CLI existant change ou un test existant (hors adaptation de signature) casse → corriger avant de poursuivre.
- `./scripts/check.sh` doit passer avant tout commit.
