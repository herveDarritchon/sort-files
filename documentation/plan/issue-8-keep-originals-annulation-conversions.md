# Plan d'implémentation — `--keep-originals` pour `--compress` et annulation des conversions
**Issue** : https://github.com/herveDarritchon/sort-files/issues/8 (bloquée par #7, livrée et fusionnée)
**ADR** : aucun
**Modules impactés** : `src/cli.rs`, `src/engine.rs`, `src/journal.rs`, `src/undo.rs`, `src/ui/mod.rs`, `src/report.rs`, `tests/keep_originals.rs` (nouveau), `tests/undo.rs`, `README.md`
**Cible finale (convention CLAUDE.md)** : `documentation/plan/issue-8-keep-originals-annulation-conversions.md` — non écrit ici : le mode plan n'autorise que ce fichier ; à copier à la validation.

## Context
`--compress` supprime l'original après conversion ; `undo` (#7) la déclare donc « non annulable ». #8 ajoute `--keep-originals` : convertir sans supprimer l'original, ce qui rend la conversion annulable (`undo` supprime le fichier converti), et documenter que sans l'option elle ne l'est pas.

## 1. Objectif
`--compress --keep-originals` : l'original reste **à sa place** (non déplacé, non supprimé), le fichier converti est créé dans le dossier de destination. Le bilan n'annonce aucune économie. `undo` retire le fichier converti si l'original existe encore et est intact. Sans l'option, comportement strictement inchangé.

## 2. Périmètre
### Inclus
- Option `--keep-originals` (exige `--compress` : erreur clap sinon, code 2).
- Conversion : écrire la cible convertie (même mécanique : temporaire → `move_resolving`, conflits / `--on-conflict rename` inchangés) puis **ne pas** supprimer la source ; l'original n'est pas ajouté à `emptied` (aucun dossier d'origine supprimé).
- Statistiques : `saved_bytes` et `top_savings` non alimentés ; nouveau compteur/indicateur « originaux conservés » ; bilan texte, dashboard et `--report` indiquent « aucune économie (originaux conservés) » ; `octets_economises = 0`.
- Journal : opération `converti` avec `reversible: true` et nouveau champ `original_conserve: true` ; sans option, `false` (comportement #6 inchangé). Version de journal **inchangée** (champ additif).
- `undo` : pour un `converti` avec `original_conserve` : (1) original (`source`) existe et `empreinte_source` identique, (2) cible existe et `empreinte_cible` identique → **suppression de la cible** (`remove_file`) ; sinon rien n'est touché et c'est rapporté (`[ORIGINAL ABSENT]`, `[ORIGINAL MODIFIE]`, `[MODIFIE]`, `[ABSENT]`). `--dry-run` simule. Conversions sans original conservé : toujours `[NON ANNULABLE]`.
- README : §4, §7 (règle 2 et option), §8.6/§9/§11 (garantie `undo` : supprime uniquement un fichier converti vérifié), **avertissement explicite** : sans `--keep-originals`, la conversion n'est pas annulable.

### Hors périmètre
- Corbeille / sauvegarde des originaux ; restauration d'originaux supprimés (conversions faites sans l'option).
- Déduplication à la relance (voir risques) ; tickets #9.
- Changement du format du journal (pas de bump de `version`).

## 3. État existant
- `convert_and_commit` (`engine.rs` ~l.465-560) : conversion → `move_resolving(tmp, target)` → `fs::remove_file(path)` (suppression source) → `journal_op(true, …)` avec `src_hash` calculé **avant** la suppression → `Event Converted` → `add_done(converted=true, after=Some)` (alimente `saved_bytes`) → `mark_emptied`.
- Repli « résultat ≥ original » : temporaire jeté, original déplacé tel quel (`finish_move(..., kept=true)`).
- `Stats::add_done` (`engine.rs:116`) calcule `saved_bytes`/`top_savings` ; `ui/mod.rs:129-134` (gain affiché si `converted_in > 0`) ; `report.rs:63` `octets_economises`.
- Journal `Operation::to_json` : `reversible: !converted` ; `undo::Entry` ne lit que `converted`, `source`, `target`, `hash_target` ; `undo::classify` renvoie `NotUndoable` si converti (`undo.rs:24`).
- `undo` garantit aujourd'hui qu'il « ne supprime rien » (README §11, §8.6) : cette garantie évolue.
- Harnais : `tests/common`, `tests/compress.rs` (tests de conversion, skip sans `cwebp`/`ffmpeg`), `tests/undo.rs::conversion_is_reported_as_not_undoable`.

## 4. Décisions d'architecture
- `Config.keep_originals: bool` ; `#[arg(long, requires = "compress")]`. Les tests de parsing couvrent l'erreur sans `-c`.
- Dans `convert_and_commit`, une seule branche : `if !keep { remove_file(path) … mark_emptied }`. Le hachage de la source (journal) est conservé dans les deux cas ; en mode keep il est calculé après la conversion (la source existe encore) — même valeur.
- Repli « résultat plus gros » **inchangé** (l'original est déplacé tel quel : aucune conversion n'a eu lieu). À confirmer (voir risques).
- `Operation` gagne `original_kept: bool` ; `reversible = !converted || original_kept` ; sérialisé `original_conserve`.
- `undo::Entry` gagne `hash_source`, `original_kept` (absent → `false`, compatible avec les journaux #6). `classify` devient `classify(entry_kind, target_hash, expected_target, source_hash, expected_source, source_exists)` ou deux fonctions (déplacement / conversion conservée) — fonction pure testée par cas. Nouveaux verdicts : `RemoveConverted`, `OriginalMissing`, `OriginalModified`.
- Suppression par `undo` : `fs::remove_file(cible)` uniquement après les deux contrôles d'empreinte ; jamais de dossier supprimé ; cible de type non fichier → non touchée.
- Stats : `kept_originals` (conversions sans suppression) distinct de `kept_original` existant (« conservé tel quel », résultat plus gros) pour ne pas mélanger les sémantiques ; `add_done` : si `keep_originals`, `saved_bytes += 0`, pas de `top_savings`. Libellé du bilan : « économie : aucune (originaux conservés) ».
- `--report` : clé additive `originaux_conserves` dans `totaux` ; `octets_economises` reste présent (0).

## 5. Plan de travail
1. `cli.rs` : option + `Config.keep_originals` + aide/NOTES + tests de parsing (défaut `false`, `-c --keep-originals`, erreur sans `-c`).
2. `engine.rs` : branche keep dans `convert_and_commit` (pas de suppression, pas de `mark_emptied`), stats (`saved_bytes` non alimenté, compteur `kept_originals`), dry-run : note `(converti, original conservé)` ; `journal_op` reçoit `original_kept`.
3. `journal.rs` : `original_kept` dans `Operation` (`reversible`, `original_conserve`), tests de sérialisation ; `parse` lit `empreinte_source` et `original_conserve` (défaut `false`) ; tests (journal #6 sans le champ reste lisible).
4. `undo.rs` : verdicts et exécution de la suppression de la cible convertie (réel et `-n`), bilan (`N convertis retirés`), messages ; tests unitaires de `classify`.
5. `ui/mod.rs`, `report.rs` : affichage « aucune économie (originaux conservés) », clé de rapport.
6. Tests d'intégration (cf. §7), README, `./scripts/check.sh`, commit.

## 6. Fichiers probablement modifiés
`src/cli.rs`, `src/engine.rs`, `src/journal.rs`, `src/undo.rs`, `src/ui/mod.rs`, `src/report.rs`, `tests/undo.rs`, `tests/keep_originals.rs` (nouveau), `README.md`.

## 7. Tests attendus
- Unitaires : parsing clap ; sérialisation journal (`reversible`/`original_conserve`) ; `parse` rétrocompatible ; `classify` (original absent/modifié, cible absente/modifiée, ok, conversion sans original conservé = non annulable).
- Intégration (`cwebp`/`ffmpeg` requis → skip sinon, comme `compress.rs`) : (a) `-c --keep-originals` : original intact à sa place, `.webp` créé, code 0 ; (b) bilan/`--report` : économie nulle, `originaux_conserves` ; (c) sans option : original supprimé (non-régression) ; (d) `undo` : cible retirée, état d'avant rétabli ; (e) original modifié ou absent → `undo` ne touche à rien et rapporte ; (f) cible modifiée → non supprimée ; (g) `undo -n` ne supprime rien ; (h) journal #6 existant (sans `original_conserve`) : conversion toujours `[NON ANNULABLE]` ; (i) `--keep-originals` sans `-c` → code 2 (sans outils, toujours exécuté) ; (j) conflit de nom converti inchangé.
- `./scripts/check.sh` vert.

## 8. Risques et mitigations
- **Relance du tri** : l'original reste dans `SOURCE`, donc une seconde exécution le reconvertit et tombe en conflit (ou `-1` avec `rename`). Documenté ; hors périmètre (pas de déduplication).
- **Garantie d'`undo` modifiée** (« ne supprime rien ») : suppression limitée à un fichier dont l'empreinte correspond au journal ET dont l'original est intact ; README §8.6/§11 mis à jour.
- **Repli « résultat plus gros »** : l'original est déplacé (et non laissé en place) avec l'option — cohérent avec « aucune conversion effectuée » mais pas avec « original à sa place ». **À confirmer** ; alternative : le laisser en place sans rien écrire.
- **Rétrocompatibilité des journaux** : champ additif, défaut `false` ; test dédié.
- **Espace disque** : l'option double l'usage ; mentionné dans le README.

## 9. Critères d'arrêt
- Le comportement sans `--keep-originals` change (sorties, suppression de l'original, journal) → corriger.
- Un format de journal incompatible (bump de `version`) devient nécessaire → s'arrêter et demander.
- `undo` pourrait supprimer un fichier sans double contrôle d'empreinte → s'arrêter.
- Critères de l'issue satisfaits + `./scripts/check.sh` vert.

## Vérification de bout en bout
`sort-files -s <src> -d <dest> -c --keep-originals -r png Img --journal j.jsonl` : original présent, `Img/x.webp` créé, bilan « aucune économie » ; `sort-files undo j.jsonl -n` (aucun changement) puis `undo j.jsonl` : `.webp` supprimé, original intact ; modifier l'original avant `undo` → rapporté, rien supprimé ; sans `--keep-originals` : original supprimé et `[NON ANNULABLE]` ; `./scripts/check.sh`.
