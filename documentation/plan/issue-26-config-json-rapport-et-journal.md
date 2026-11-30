# Implementation plan — `--config` : rapport et journal

**Issue**: https://github.com/herveDarritchon/sort-files/issues/26 (bloquée par #22, fusionné ; #23, #24, #25 fusionnés : `config_file.rs` à jour sur `main`)
**ADR**: aucun
**Modules impactés**: `src/config_file.rs`, `tests/config.rs`, `README.md` §4.1

## 1. Objectif
Le JSON `--config` accepte `report` et `journal` (chemins texte), avec les mêmes effets et validations que `--report` et `--journal`. Chemins relatifs = relatifs au dossier courant.

## 2. Périmètre
### Inclus
- 2 nouvelles clés racine (chaînes) dans le chargeur.
- Tests d'intégration ; doc README §4.1.

### Hors périmètre
- Autres clés (`format`, verbosité, `hide_unmatched`, `dashboard`…) : restent « clé inconnue ».
- Validation des chemins (existence, hors `SOURCE`, fichier inexistant) : déjà faite dans `main.rs`, partagée avec la CLI — pas dupliquée.
- Moteur, `Config`, format du rapport ou du journal.

## 3. État existant
- `RawOptions.report` / `.journal` (`Option<String>`) existent déjà (`cli.rs:405,411`) et sont transmis tels quels par `build_config`.
- `main.rs:88-107` (rapport) et `main.rs:110-140` (journal) résolvent les chemins relatifs avec `cwd`, exigent un dossier parent existant, un fichier inexistant, hors `SOURCE`, et appellent `fail` (code 2) sinon. Ils lisent `cfg.report` / `cfg.journal` : **indépendants de la source des options** (CLI ou JSON) → « relatif au dossier courant » et « mêmes erreurs » gratuits.
- En CLI, les deux options passent par `value_parser = text` (non vide, mono-ligne) ; `config_file::opt_text` / `str_field` applique déjà `text` aux clés chaîne (`source`, `destination`, `otherwise`).
- `journal` n'est écrit qu'en exécution réelle (jamais avec `dry_run`), comme en CLI.
- Tests de référence : `tests/journal.rs` (`jpath`, `lines`), `tests/output.rs`, `tests/config.rs` (`json_for`, `run_config`, `config_relative_paths_use_current_dir`).
- Le test unitaire `config_file.rs::errors` et `config_errors_are_clear` (`tests/config.rs`) utilisent `journal` comme clé « inconnue » (introduit en #25) → à remplacer par une clé encore non prise en charge (ex. `format`).

## 4. Décisions d'architecture
- **Parsing par `opt_text`** dans `config_file.rs`, sans nouvelle abstraction : `raw.report = opt_text(&obj,"report")?` ; idem `journal`. Erreurs : `« report » doit être une chaîne de caractères.` / `« report » : La chaîne ne doit pas être vide.` (messages existants).
- **Aucune modification de `main.rs` ni `cli.rs`** : la validation de chemin reste unique.
- Pas de nouvelle dépendance.

## 5. Plan de travail
1. `config_file.rs` : ajouter `"report"`, `"journal"` à `KEYS` (15 clés), parser via `opt_text`.
2. Remplacer la clé « inconnue » `journal` par `format` dans `errors` (unitaire) et `config_errors_are_clear` (intégration).
3. Tests unitaires `config_file`.
4. Tests d'intégration `tests/config.rs`.
5. README §4.1 : documenter `report` et `journal` (chemins relatifs au dossier courant) ; mettre à jour la liste des clés et des options équivalentes.
6. `./scripts/check.sh` jusqu'au vert.

## 6. Fichiers probablement modifiés
- `src/config_file.rs`
- `tests/config.rs`
- `README.md` (§4.1)

## 7. Tests attendus
Unitaires (`config_file`) : absents → `None` ; valeurs transmises ; `3` → « doit être une chaîne » ; `""` → « La chaîne ne doit pas être vide » ; multiligne refusé.

Intégration (`tests/config.rs`, binaire réel) :
- `report` : fichier créé, JSON valide, mêmes `totaux` que `--report` sur un bac à sable identique (comparaison à la CLI équivalente) ; chemin relatif créé dans le dossier courant (`sb.tmp`).
- `journal` : fichier créé **exactement** au chemin donné (relatif au dossier courant), lignes d'en-tête/opérations/fin comme `tests/journal.rs` ; `sort-files undo <journal>` restaure (preuve que le journal est exploitable).
- `journal` avec `dry_run: true` → aucun journal créé.
- Refus : `report` ou `journal` pointant un fichier existant, ou un dossier parent inexistant, ou dans `SOURCE` → code 2, rien déplacé, message identique à la CLI.
- Non-régression : suites existantes vertes.

## 8. Risques et mitigations
- **Journal par défaut vs explicite** : sans clé `journal`, le journal par défaut reste inchangé (isolé par `XDG_STATE_HOME` en test) ; vérifier qu'aucun test n'écrit dans le vrai `$HOME`.
- **Chemin relatif au JSON vs au cwd** : le plan suit l'issue (cwd) ; `run_config` lance le binaire avec `current_dir(sb.tmp)` — s'appuyer dessus, ne pas utiliser de chemin absolu pour le test de relativité.
- **Rapport comparé à la CLI** : champs variables (durée, dates) → comparer uniquement `totaux`, `source`, `destination`.

## 9. Stop criteria
- Besoin de modifier `main.rs`, `Config` ou le moteur → s'arrêter et rapporter.
- Un message CLI existant change ou un test existant casse → corriger avant de poursuivre.
- `./scripts/check.sh` doit passer avant tout commit.
