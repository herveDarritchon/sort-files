# Implementation plan — `--config` : gestion des conflits

**Issue**: https://github.com/herveDarritchon/sort-files/issues/25 (bloquée par #22, fusionné ; #23 fusionné ; #24 en PR #34 — même fichier `config_file.rs`, risque de conflit de merge mineur sur `KEYS`)
**ADR**: aucun
**Modules impactés**: `src/config_file.rs`, `tests/config.rs`, `README.md` §4.1 (éventuellement `src/cli.rs` si `OnConflict` doit être exposé autrement)

## 1. Objectif
Le JSON `--config` accepte `on_conflict` ∈ {`skip`, `rename`, `overwrite-older`}, avec le même comportement que `--on-conflict`. Absent = `skip`. Valeur inconnue = erreur claire listant les valeurs permises.

## 2. Périmètre
### Inclus
- Clé racine `on_conflict` (chaîne) dans le chargeur.
- Erreur explicite pour valeur inconnue ou type erroné.
- Un test d'intégration par valeur ; doc README §4.1.

### Hors périmètre
- Autres clés (`format`, `journal`, `report`, verbosité…) : restent « clé inconnue ».
- Moteur de résolution des conflits, `Config`, logique de sauvegarde `overwrite-older`.
- Clé `journal` dans le JSON (le journal par défaut est utilisé).

## 3. État existant
- `OnConflict` (`cli.rs:264`) : enum `Skip` (défaut) / `Rename` / `OverwriteOlder`, dérive `clap::ValueEnum`.
- `RawOptions.on_conflict` existe déjà (`cli.rs:410`), `Default` = `Skip` → « absent = skip » gratuit.
- `build_config` transmet `on_conflict` tel quel ; aucune validation croisée nécessaire.
- `config_file.rs` : `KEYS`, `str_field` (valide non vide/mono-ligne), pattern `type` des règles (match sur chaîne + message « invalide « x » (attendu : …) »).
- Tests CLI de référence : `tests/conflict.rs` (skip/rename), `tests/overwrite.rs` (`set_age`, `setup_older`). Journal isolé par `XDG_STATE_HOME` dans `common::run_in` → `overwrite-older` fonctionne sans `--journal`.
- Le test unitaire `config_file.rs` (`errors`) utilise `on_conflict` comme exemple de « clé inconnue » (introduit en #24) → à remplacer par une clé encore non prise en charge (ex. `journal`).

## 4. Décisions d'architecture
- **Parsing par match explicite sur les noms** `skip` / `rename` / `overwrite-older`, dans `config_file.rs` (même style que `type` des règles). Alternative écartée : `clap::ValueEnum::from_str` — couple le chargeur à clap et produit un message non maîtrisé.
- **Message d'erreur** : `« on_conflict » invalide « x » (attendu : skip, rename ou overwrite-older).` Type non-chaîne : `« on_conflict » doit être une chaîne de caractères.` (via `str_field`).
- Sensible à la casse (comme clap : `Skip` refusé) ; documenté.
- Pas de nouvelle dépendance ; `OnConflict` reste inchangé.

## 5. Plan de travail
1. `config_file.rs` : ajouter `"on_conflict"` à `KEYS` (13 clés avec #24), parser via `str_field` + match.
2. Corriger le test unitaire `errors` (clé « inconnue » → `journal`).
3. Tests unitaires `config_file`.
4. Tests d'intégration `tests/config.rs`.
5. README §4.1 : documenter `on_conflict` ; retirer des « non encore disponibles ».
6. `./scripts/check.sh` jusqu'au vert.

## 6. Fichiers probablement modifiés
- `src/config_file.rs`
- `tests/config.rs`
- `README.md` (§4.1)

## 7. Tests attendus
Unitaires (`config_file`) : absent → `Skip` ; les 3 valeurs → variantes ; `"Skip"`/`"overwrite"` → message avec les 3 valeurs permises ; `3` → « doit être une chaîne ».

Intégration (`tests/config.rs`, binaire réel, comparée à la CLI équivalente) :
- `skip` explicite **et** absent : cible existante, source conservée, code 1, « 1 conflits ».
- `rename` : suffixe `-1`, cible existante intacte, code 0.
- `overwrite-older` : cible plus ancienne (mtime reculé, comme `tests/overwrite.rs::set_age`) remplacée par la source, source déplacée, code 0.
- Valeur inconnue → code ≠ 0, stderr liste `skip`, `rename`, `overwrite-older`, rien déplacé.
- Non-régression : suites existantes vertes.

## 8. Risques et mitigations
- **Conflit de merge avec PR #34** (`KEYS`, test `errors`) → rebaser sur `main` après merge de #34 ; ou choisir la clé « inconnue » `journal` qui ne dépend pas de l'ordre.
- **Écriture hors sandbox** (`overwrite-older` sauvegarde dans `<journal>.backups/`) → journal par défaut isolé via `XDG_STATE_HOME` dans les helpers ; vérifier qu'aucun fichier n'est créé dans le vrai `$HOME`.
- **mtime dans les tests** : reculer d'au moins 1 h pour éviter la granularité du système de fichiers.

## 9. Stop criteria
- Un message CLI existant change ou un test existant casse → corriger avant de poursuivre.
- Besoin de toucher `Config`, le moteur ou ajouter une dépendance → s'arrêter et rapporter.
- `./scripts/check.sh` doit passer avant tout commit.
