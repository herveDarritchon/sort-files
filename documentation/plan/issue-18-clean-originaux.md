# Plan — `sort-files clean` : nettoyage des originaux en 2 temps

## Context
`--compress --keep-originals` (#8, PR #17 ouverte) crée la version convertie et garde l'original ; `undo` peut retirer le converti. Il manque l'étape inverse : **supprimer les originaux plus tard, en toute sécurité**, une fois la nouvelle version validée. Le journal d'exécution (#6) joue déjà le rôle de « rapport de déplacement » (source, cible, empreintes, `original_conserve`). On ajoute donc une commande `clean` qui consomme ce journal.

Décisions utilisateur : périmètre = **conversions seulement** ; rapport = **journal existant réutilisé** (pas de nouveau format) ; suivi = **nouvelle issue** (PR #17 reste telle quelle, nouvelle branche depuis `main` après fusion de #17).

## 1. Objectif
`sort-files clean [JOURNAL] [-n] [--format json] [--quiet]` : pour chaque conversion du journal avec `original_conserve`, supprimer l'**original** si — et seulement si — le fichier converti existe avec l'empreinte journalisée **et** l'original existe avec son empreinte d'origine. Workflow en 2 temps :
1. `sort-files -s S -c --keep-originals … --journal j.jsonl` (crée les convertis, rien n'est supprimé) ;
2. valider, puis `sort-files clean j.jsonl` (supprime les originaux) ; ou `sort-files undo j.jsonl` pour abandonner (retire les convertis).

## 2. Périmètre
### Inclus
- Sous-commande `clean`, dispatch comme `undo` (`main.rs`, 1er argument), parseur `CleanCli`/`CleanConfig` (`cli.rs`) : `JOURNAL` optionnel (défaut : plus récent, `journal::latest_in`), `-n`, `--format`, `--quiet`.
- Verdicts purs (`clean::classify`) : `Delete` (les deux empreintes OK) · `ConvertedMissing` (converti absent → on ne supprime **jamais** l'original) · `ConvertedModified` · `OriginalMissing` (déjà nettoyé) · `OriginalModified` (original changé depuis → conservé). Seul `Delete` supprime.
- Opérations ignorées et comptées : déplacements simples et conversions sans `original_conserve` (« rien à nettoyer »).
- Suppression : `fs::remove_file(source)` uniquement ; puis élagage des dossiers d'origine **vidés** par ce nettoyage (jamais `SOURCE`, jamais un dossier non vide) en réutilisant `prune_empty` (à rendre `pub(crate)`), `SOURCE` lu dans la ligne `debut` du journal.
- `-n` : liste ce qui serait supprimé, rien n'est modifié.
- Idempotence : second `clean` → originaux `OriginalMissing` « déjà nettoyé » (code 0 si converti intact).
- Indice en fin de tri `--keep-originals` : « Originaux conservés. Pour les supprimer : sort-files clean <journal> ».
- Compatibilité `undo` : après `clean`, `undo` rapporte `[ORIGINAL ABSENT]` et **conserve** le converti (comportement déjà en place, test ajouté).
- README : §4, nouvelle §8.7 « Nettoyer les originaux (`clean`) », §7 (workflow en 2 temps), §9, §11 ; sommaire.

### Hors périmètre
- Mode copie pour les simples déplacements (non retenu) ; suppression de fichiers non journalisés ; corbeille.
- Nouveau format de rapport ou changement de `version` du journal.
- Déduplication à la relance du tri.

## 3. État existant (réutilisable)
- `journal.rs` : `parse` → `Entry { converted, source, target, hash_target, hash_source, original_kept }` ; `latest_in`, `env_default_dir`, `hash_file`. **Manque** : `SOURCE` de la ligne `debut` (à exposer : `parse` retourne aussi l'en-tête, ou `Journal data { source, entries }` — adapter `undo.rs` en conséquence).
- `undo.rs` : `regular_hash`, `resolve_journal`, `Reporter` (texte/JSON, stderr pour problèmes), bilan, codes de sortie → à **mutualiser** (extraire `resolve_journal`, `regular_hash`, `Reporter` dans un module partagé ex. `src/journal_cmd.rs`, ou les rendre `pub(crate)` dans `undo.rs` et les importer ; préférer le 2ᵉ, plus petit).
- `engine.rs` : `prune_empty(src, dirs)` (privée) ; `emptied` construit par `mark_emptied`.
- `main.rs` : dispatch `undo` avant clap ; `cli.rs` : `UndoCli`/`parse_undo` comme modèle.
- Tests : `tests/keep_originals.rs` (helpers `tools`, `png`, `convert`, `undo`), `tests/common`.

## 4. Décisions d'architecture
- Module `src/clean.rs` : `classify` pure + `run(&CleanConfig) -> i32` ; réutilise les helpers d'`undo.rs` (rendus `pub(crate)`), pas de duplication.
- Double contrôle d'empreinte **avant** toute suppression ; ordre inverse du journal (comme `undo`) ; une seule suppression par opération, erreurs rapportées et comptées.
- Codes de sortie : 0 tout nettoyé / déjà nettoyé / simulé ; 1 si au moins un original conservé pour cause d'anomalie (`ConvertedMissing/Modified`, `OriginalModified`) ou erreur ; 2 journal introuvable/invalide.
- Messages : `[SUPPRIME]`, `[DRY-RUN]`, `[DEJA NETTOYE]`, `[CONVERTI ABSENT]`, `[CONVERTI MODIFIE]`, `[ORIGINAL MODIFIE]`, `[ERREUR]` ; JSON : `action` ∈ `supprime|simule|deja_nettoye|converti_absent|converti_modifie|original_modifie|erreur`.
- Bilan : `Bilan clean : N originaux supprimés, N déjà nettoyés, N conservés (anomalie), N ignorés, N erreurs, N dossiers supprimés.`
- Aucune écriture dans le journal (lecture seule), comme `undo`.

## 5. Plan de travail
1. Nouvelle issue GitHub (`gh issue create`, labels `enhancement`, bloquée par #8) — titre « `sort-files clean` : supprimer les originaux conservés » ; nom du plan `documentation/plan/issue-<n>-clean-originaux.md` (CLAUDE.md) ; branche depuis `main` **après fusion de #17**.
2. `journal.rs` : exposer l'en-tête (`source`) ; adapter `undo.rs` ; tests de `parse`.
3. `undo.rs` : helpers `pub(crate)` ; `engine.rs` : `prune_empty` `pub(crate)`.
4. `cli.rs` : `CleanCli`/`CleanConfig`/`parse_clean` + tests ; `main.rs` : dispatch `clean` ; NOTES d'aide.
5. `clean.rs` : `classify` + exécution + élagage + bilan + JSON ; tests unitaires.
6. `engine.rs` : indice de fin de tri avec `--keep-originals` (sur stdout hors `--format json`).
7. `tests/clean.rs` (skip sans `cwebp`/`ffmpeg`, sauf cas sans outil) ; README ; `./scripts/check.sh` ; commit + PR (semantic commit).

## 6. Fichiers critiques
`src/clean.rs` (nouveau), `src/cli.rs`, `src/main.rs`, `src/journal.rs`, `src/undo.rs`, `src/engine.rs` (`prune_empty`, indice), `tests/clean.rs` (nouveau), `README.md`, `documentation/plan/issue-<n>-clean-originaux.md`.

## 7. Tests attendus
- Unitaires : `classify` (5 verdicts + ignorés), `parse` (en-tête `source`, rétrocompat), parsing clap `clean`.
- Intégration : (a) `--keep-originals` puis `clean` → originaux supprimés, convertis intacts, dossiers d'origine vidés supprimés, `SOURCE` conservé ; (b) `clean -n` ne change rien ; (c) original modifié → conservé et rapporté (code 1) ; (d) converti absent ou modifié → original conservé ; (e) second `clean` → « déjà nettoyé », code 0 ; (f) `clean` puis `undo` → converti conservé, `[ORIGINAL ABSENT]` ; (g) journal d'un simple déplacement ou d'une conversion sans option → ignoré, rien supprimé ; (h) journal par défaut (le plus récent), introuvable → code 2 ; (i) `--format json`.
- `./scripts/check.sh` vert.

## 8. Risques et mitigations
- **Perte de données irréversible** : suppression seulement après double contrôle d'empreinte, converti vérifié d'abord ; `-n` disponible ; README recommande `-n` et vérification des convertis.
- **Conversion « plus gros » (repli)** : l'original a été *déplacé* (pas converti), donc absent du périmètre `clean` — cohérent, documenté.
- **Dossiers d'origine** : élagage limité aux dossiers vidés par `clean`, via `remove_dir` ; jamais `SOURCE`.
- **Refactor de `parse`** (en-tête) : couvert par les tests `undo` existants ; critère d'arrêt si un test `undo` change de comportement.
- **Dépendance de branche** : le travail suppose #17 fusionnée (`original_conserve` dans le journal) ; sinon s'appuyer sur la branche `feat/issue-8-keep-originals`.

## 9. Critères d'arrêt
- Le comportement d'`undo` ou du tri existant change → corriger.
- `clean` pourrait supprimer sans les deux empreintes vérifiées → s'arrêter.
- Besoin de changer le format du journal (bump de `version`) → s'arrêter et demander.

## Vérification de bout en bout
`sort-files -s S -d D -c --keep-originals -r png Img --journal j.jsonl` → convertis créés, originaux intacts, indice `clean` affiché ; `sort-files clean j.jsonl -n` (aucun changement) ; `sort-files clean j.jsonl` → originaux supprimés, `Img/x.webp` intact ; relancer → « déjà nettoyé » ; modifier un original avant `clean` → conservé, code 1 ; `sort-files undo j.jsonl` après `clean` → `[ORIGINAL ABSENT]`, converti conservé ; `./scripts/check.sh`.
