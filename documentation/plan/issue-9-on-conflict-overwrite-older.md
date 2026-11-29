# Plan d'implémentation — `--on-conflict overwrite-older`
**Issue** : https://github.com/herveDarritchon/sort-files/issues/9 (bloquée par #5 et #7, livrées)
**Cible finale (convention CLAUDE.md)** : `documentation/plan/issue-9-on-conflict-overwrite-older.md` (copié à la validation : le mode plan n'autorise que ce fichier)
**Modules impactés** : `src/cli.rs`, `src/engine.rs`, `src/journal.rs`, `src/undo.rs`, `src/report.rs`, `src/ui/mod.rs`, `src/paths.rs`, `tests/overwrite.rs` (nouveau), `README.md`

## Context
`--on-conflict` connaît `skip` (défaut) et `rename` (#5). #9 ajoute `overwrite-older` : si la cible existe, elle n'est remplacée que si elle est **strictement plus ancienne** que la source ; l'ancienne cible est **sauvegardée** pour que `undo` (#7) la restaure. Décisions utilisateur : sauvegarde dans un **dossier à côté du journal** ; `undo` ne touche à rien si la cible actuelle a été modifiée.

## 1. Objectif
Remplacement sûr et annulable d'une cible plus ancienne, avec simulation, comptage (bilan + rapport JSON) et test d'intégration remplacement + annulation.

## 2. Périmètre
### Inclus
- `OnConflict::OverwriteOlder` (`--on-conflict overwrite-older`).
- Règle : cible **fichier ordinaire** et `mtime(cible) < mtime(source)` strictement → remplacement ; plus récente, égale, dossier, lien, ou mtime illisible → **comportement `skip`** (conflit, source conservée), sans modification du chemin existant.
- Sauvegarde : avant remplacement, l'ancienne cible est **déplacée** vers `<journal>.backups/` (nom unique : `NNNNNN-<nom>`), sans jamais écraser ; jamais de suppression sans sauvegarde réussie.
- Conversions (`--compress`) : le contrôle porte sur le nom converti ; comparaison avec la `mtime` de la **source originale**.
- `--dry-run` : ligne `[DRY-RUN] … (remplacerait une cible plus ancienne)` ; aucune sauvegarde, aucun fichier créé ; cible déjà prévue (`planned`) → conflit simulé comme aujourd'hui.
- Journal : champ additif `remplace` sur l'opération `{ "sauvegarde": chemin, "taille", "empreinte" }` (version inchangée, rétrocompatible).
- `undo` : pour une opération avec `remplace` : (1) déplacement habituel `cible → source` (contrôle d'empreinte inchangé), (2) puis `sauvegarde → cible` sans écraser ; sauvegarde absente ou modifiée → rapportée (`[SAUVEGARDE ABSENTE]`, `[SAUVEGARDE MODIFIEE]`), la source est tout de même restaurée ? **Non** : par prudence on n'effectue pas l'étape (1) si la sauvegarde est invalide (undo atomique par fichier, vérification préalable des deux empreintes).
- `clean` (#18) et `undo` d'une conversion avec original conservé : la restauration de la sauvegarde s'applique aussi (même helper).
- Bilan : `, N remplacés` (seulement si N > 0) + liste ; rapport JSON : `totaux.remplaces` (toujours présent) + tableau `remplaces: [{source, cible, sauvegarde}]` ; JSON ligne d'action : clé `remplace: true` conditionnelle (comme `renomme`).
- Un remplacement est compté **déplacé** (agrégats par destination inchangés) **et** `remplaces` ; code de sortie 0 s'il n'y a rien d'autre.
- README : option, sémantique, emplacement des sauvegardes, `undo`, §8.3, §8.5, §8.6, §9, §11 (la garantie « jamais d'écrasement » devient « jamais d'écrasement sans sauvegarde restaurable »).

### Hors périmètre
- `overwrite` inconditionnel, `ask`, comparaison de contenu (identiques → ignorer).
- Purge/rotation des sauvegardes ; `clean` des sauvegardes.
- Restauration de la sauvegarde pour une **conversion sans original conservé** (déjà `[NON ANNULABLE]`) : la sauvegarde reste en place et est signalée.
- Tolérance d'horloge (fuseaux/FAT : granularité 2 s) : comparaison stricte, documentée.

## 3. État existant
- `process_file` (`engine.rs` ~l.392-435) : si `rename_on_conflict()` → `free_target`, sinon `symlink_metadata(&target).is_ok()` → conflit « La cible existe déjà … source conservée ». Dry-run avec `planned` (l.437-).
- `move_resolving` / `move_no_clobber` (`paths.rs`) : réservation `create_new`, rename, repli EXDEV (copie+suppression).
- `OnConflict { Skip, Rename }` (`cli.rs`), `rename_on_conflict()`, `note_renamed` + `Stats.renamed/renamed_details` + `Event.renamed` + clé JSON `renomme` conditionnelle (`output.rs`) + `report.rs` `renommes` : **modèle exact à dupliquer** pour `replaced`.
- Journal (`journal.rs`) : `Operation`, `to_json`, `Entry`, `parse` (champs additifs tolérés) ; `journal_op(...)` dans `engine.rs`.
- `undo.rs` : `restore`, `undo_converted`, `classify`, `Reporter`, `regular_hash`.
- Le chemin du journal est connu de `run` (`OutputFiles.journal`) ; `Journal.path`.

## 4. Décisions d'architecture
- Fonction pure `fn is_older(target: SystemTime, source: SystemTime) -> bool` (stricte) et `fn replace_decision(...)` testables sans I/O.
- Sauvegarde obligatoire = journal obligatoire : en exécution réelle le journal existe toujours (#6) ; si `journal` est `None` (cas impossible en réel) → comportement `skip`. `--dry-run` n'en a pas besoin.
- `Engine::backup_target(&self, target) -> io::Result<PathBuf>` : crée `<journal>.backups/` (0700), déplace `target` via `move_no_clobber` (EXDEV géré), calcule taille et empreinte **avant** le déplacement ; puis `move_resolving(src → target)` ; en cas d'échec du déplacement de la source, **restaure** la sauvegarde à sa place (`move_no_clobber(backup → target)`) et signale l'erreur ; jamais d'état « cible perdue ».
- Course : si la cible réapparaît entre sauvegarde et déplacement (`AlreadyExists`), la sauvegarde est restaurée et le fichier est traité comme conflit (pas de boucle de retry).
- Ordre d'écriture journal : la ligne d'opération (avec `remplace`) n'est écrite qu'**après** la réussite du déplacement ; une interruption entre sauvegarde et journal laisse la cible dans `.backups/` — documenté, et réparable à la main (la ligne `debut` du journal fournit le chemin du dossier).
  *Atténuation retenue : écrire d'abord une ligne `{"type":"sauvegarde", cible, sauvegarde, empreinte}` avant le déplacement ; `parse` l'ignore pour `undo`/`clean` sauf si l'opération correspondante est absente (alors `undo` signale « sauvegarde orpheline » sans rien faire).* À valider à l'implémentation si trop lourd.
- `undo` : vérification préalable de la sauvegarde (existe + empreinte) ; restauration de la cible d'origine **après** le déplacement `cible → source` ; dossier `.backups/` laissé en place (vide ou non) — jamais supprimé.
- Nouveau compteur `Stats.replaced` + `replaced_details: Vec<Diag>` ; `Event.replaced: bool` ; `output.rs` : note texte `(remplacé)` et clé JSON conditionnelle.

## 5. Plan de travail
1. `cli.rs` : variante `OverwriteOlder` (+ aide, NOTES) ; tests de parsing.
2. `engine.rs` : `is_older` + tests unitaires ; branche dans `process_file` (déplacement, repli original après conversion, dry-run) ; `backup_target` et restauration en cas d'échec ; `Stats`/`Event` ; `journal_op` reçoit l'info de remplacement.
3. `journal.rs` : `Operation.replaced: Option<Backup>` + sérialisation `remplace` ; `Entry.backup: Option<…>` ; tests (`parse` rétrocompatible).
4. `undo.rs` : vérification + restauration de la sauvegarde (déplacements et conversions avec original conservé) ; nouveaux messages ; tests unitaires de décision.
5. `output.rs`, `report.rs`, `ui/mod.rs`, `engine::run` : bilan (`, N remplacés` + liste), `totaux.remplaces`, `remplaces[]`.
6. `tests/overwrite.rs` (harnais #1, `filetime`/`File::set_modified` pour fixer les dates) : (a) cible plus ancienne → remplacée, ancienne cible dans `<journal>.backups/`, code 0 ; (b) cible plus récente ou de même date → conflit, intacte, code 1 ; (c) `-n` : remplacement annoncé, disque inchangé ; (d) `undo` : source et ancienne cible restaurées, état initial exact ; (e) cible modifiée après le tri → `undo` ne touche à rien ; (f) sauvegarde supprimée → `undo` ne touche à rien ; (g) bilan `N remplacés` + `--report` `totaux.remplaces`/`remplaces[]` ; (h) `--format json` : clé `remplace` seulement sur les lignes concernées ; (i) `--compress` (skip sans outils) : `photo.webp` plus ancien remplacé puis `undo` avec `--keep-originals` ; (j) défaut `skip`/`rename` inchangés (non-régression).
7. README ; `./scripts/check.sh` ; commit + PR.

## 6. Fichiers critiques
`src/engine.rs` (`process_file`, nouveau `backup_target`), `src/journal.rs`, `src/undo.rs`, `src/cli.rs`, `src/output.rs`, `src/report.rs`, `tests/overwrite.rs`, `README.md`.

## 7. Tests attendus
Unitaires : `is_older` (strict, égal, plus récent), parsing clap, sérialisation/`parse` du champ `remplace`, décision d'`undo`. Intégration : (a)-(j) ci-dessus. `./scripts/check.sh` vert.

## 8. Risques et mitigations
- **Perte de la cible entre sauvegarde et journal** (interruption) : sauvegarde conservée dans `.backups/` + ligne `sauvegarde` préalable ; documenté ; échec de déplacement → restauration immédiate.
- **Horloges / granularité des dates** (FAT 2 s, copies conservant la date) : comparaison stricte ; égalité = `skip` ; README le dit.
- **Sauvegardes qui s'accumulent** : pas de purge (hors périmètre) ; dossier `<journal>.backups/` documenté ; supprimable avec le journal.
- **Espace disque / autre volume** : repli copie+suppression déjà géré ; erreur claire sinon, sans suppression.
- **Non-régression `skip`/`rename`** : chemins inchangés quand l'option n'est pas `overwrite-older` (tests existants verts + test (j)).
- **Garantie « jamais d'écrasement » (README §11)** : reformulée ; l'écrasement n'a lieu que sur une cible plus ancienne, sauvegardée.
- **Conversion sans original conservé** : `undo` reste `[NON ANNULABLE]` ; la sauvegarde est signalée dans le message pour permettre une restauration manuelle.

## 9. Critères d'arrêt
- Les modes `skip`/`rename` changent le moindre comportement ou sortie → corriger.
- Une cible pourrait être supprimée/écrasée sans sauvegarde vérifiée → s'arrêter.
- Besoin de bump de `version` du journal → s'arrêter et demander.
- Critères de l'issue satisfaits + `./scripts/check.sh` vert.

## Vérification de bout en bout
`sort-files -s S -d D -r txt T --on-conflict overwrite-older --journal j.jsonl` avec `D/T/a.txt` plus ancien que `S/a.txt` : `a.txt` remplacé, `j.jsonl.backups/000001-a.txt` contient l'ancien, bilan `1 remplacés` ; cible plus récente : conflit, code 1 ; `-n` : `(remplacerait …)`, rien modifié ; `sort-files undo j.jsonl` : `S/a.txt` et l'ancien `D/T/a.txt` restaurés ; `--report` : `totaux.remplaces`, `remplaces[]` ; `./scripts/check.sh`.
