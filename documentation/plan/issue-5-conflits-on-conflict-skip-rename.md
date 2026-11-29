# Plan d'implémentation — Conflits : `--on-conflict skip|rename`
**Issue** : https://github.com/herveDarritchon/sort-files/issues/5 (bloquée par #1, livrée)
**ADR** : aucun
**Modules impactés** : `src/cli.rs`, `src/engine.rs`, `src/output.rs`, `src/report.rs`, `src/ui/mod.rs`, `tests/conflict.rs` (nouveau), `README.md`
**Cible finale du plan** : `documentation/plan/issue-5-conflits-on-conflict-skip-rename.md`

## 1. Objectif
Quand la cible existe déjà, laisser l'utilisateur choisir via `--on-conflict` : `skip` (défaut, comportement actuel : source conservée, conflit signalé) ou `rename` (le fichier déplacé reçoit le premier suffixe libre `nom-1.ext`, `nom-2.ext`…). S'applique aux déplacements simples, aux conversions `--compress`, à `--flat` et à `--dry-run`. Le bilan et le rapport JSON comptent et listent les fichiers renommés.

## 2. Périmètre
### Inclus
- Option `--on-conflict <skip|rename>` (`ValueEnum`), défaut `skip`.
- `rename` : jamais d'écrasement, premier suffixe libre `-N` (N ≥ 1) inséré entre le nom (stem) et l'extension.
- Simulation : la cible renommée prévue est affichée ; les cibles déjà prévues (`planned`) sont prises en compte pour que deux fichiers ne visent pas le même nom.
- Conversions : le contrôle porte sur le **nom converti** (`photo.webp` → `photo-1.webp`) ; le repli « résultat plus gros » (original conservé) est aussi renommé si besoin.
- Course (« la cible est apparue pendant le traitement ») : en `rename`, on réessaie avec le suffixe suivant au lieu de déclarer un conflit.
- Compteur `renommés` + liste des fichiers renommés (source → cible) dans le bilan texte et le rapport JSON ; un renommage n'est **pas** un conflit (code de sortie 0 s'il n'y a rien d'autre).
- README : option, sémantique, exemples, code de sortie, §11.

### Hors périmètre
- Politique `overwrite`, `ask`, ou comparaison de contenu (identiques → ignorer).
- Suffixes configurables / format de suffixe personnalisé.
- Gestion spéciale des doubles extensions (`a.tar.gz` → `a.tar-1.gz`, accepté et documenté).
- Tickets #3, #6.

## 3. État existant
- `Engine::process_file` (`src/engine.rs:288`) calcule `target`, puis : `symlink_metadata(&target).is_ok()` → diagnostic conflit « La cible existe déjà … source conservée » (l. 348). En dry-run, collision avec `planned` → conflit simulé (l. 359-374).
- `convert_and_commit` : `move_no_clobber(&tmp, target)` ; `AlreadyExists` → conflit « apparue pendant le traitement » (l. 496). Repli original : second contrôle `orig` (l. 413).
- `finish_move` : `AlreadyExists` → conflit (l. 529).
- `move_no_clobber` réserve la cible par `create_new` : garantit déjà le non-écrasement, base sûre pour le retry.
- `Outcome {Moved, Conflict, Error}` et `Stats` (`skipped` = conflits) ; `Output`/`Event`/`Action` (`src/output.rs`) rendent texte et JSON ; `report::build` sérialise `totaux`.
- Bilan : `Bilan : … conflits, … erreurs{exclus}.` — le suffixe `, N exclus` conditionnel (issue #4) est le modèle à suivre.
- `Config` (`cli.rs`) : options `ValueEnum` existantes (`Format`) = modèle pour `OnConflict`.
- Tests d'intégration : harnais `tests/common/mod.rs` (`sandbox`, `run_in`, `tree`, …), modèle `tests/exclude.rs`.

## 4. Décisions d'architecture
- `enum OnConflict { Skip, Rename }` (`clap::ValueEnum`, `Default = Skip`) dans `cli.rs`, `Config.on_conflict`.
- Fonction pure `fn suffixed(name: &Path/OsStr, n: usize) -> OsString` (stem + `-n` + `.ext` ; fichier sans extension → `nom-n` ; fichier caché `.env` → `.env-n`), testable sans I/O.
- Fonction `fn free_target(&self, dir: &Path, name: &OsStr) -> PathBuf` dans `Engine` : retourne le premier candidat (nom d'origine, puis `-1`, `-2`…) tel que `symlink_metadata` échoue **et** (en dry-run) aucune collision avec `planned`. Remplace les contrôles « existe déjà » quand `on_conflict == Rename` ; en `Skip`, le chemin actuel est strictement inchangé.
- Retry sur course : `finish_move` / `convert_and_commit` en `Rename` bouclent sur le candidat suivant à `AlreadyExists` (borne de sécurité, ex. 10 000 essais → erreur claire).
- Nouveau `Outcome::Renamed`? **Non** : un fichier renommé est `Moved` (compté dans « déplacés ») **et** marqué renommé via `stats.renamed += 1` et `stats.renamed_details.push(Diag{source, target, cause:"renommé"})`. Évite de casser les agrégats par destination.
- `Event` gagne une note texte `(renommé)` ; JSON : clé `"renomme": true` **ajoutée seulement quand vrai** (les lignes existantes restent identiques → non-régression). À signaler dans le README.
- Bilan texte : suffixe `, N renommés` seulement si N > 0 ; puis, si N > 0, bloc `=== FICHIERS RENOMMÉS (N) ===` (`source -> cible`) sur stdout (hors `--format json`, comme le bilan). Dashboard : détails de fin comme pour les conflits.
- Rapport : `totaux.renommes` (toujours présent, 0 si aucun) + tableau `renommes: [{source, cible}]`.

## 5. Plan de travail
1. `cli.rs` : `OnConflict`, option `--on-conflict` (défaut `skip`), champ `Config.on_conflict`, aide/NOTES ; tests de parsing (défaut, `skip`, `rename`, valeur invalide → erreur clap).
2. `engine.rs` : `suffixed` + tests unitaires (avec/sans extension, caché, multi-points) ; `free_target` ; brancher dans `process_file` (déplacement, dry-run avec `planned`, repli original après conversion) ; boucles de retry dans `finish_move` / `convert_and_commit` ; alimenter `Stats.renamed` / `renamed_details`.
3. `output.rs` : note `(renommé)` en texte, clé `renomme` en JSON (conditionnelle) ; tests de rendu.
4. `engine::run` : suffixe `, N renommés` + bloc des fichiers renommés ; en dashboard, détails de fin. `ui/mod.rs` : ligne/carte seulement si nécessaire et N > 0.
5. `report.rs` : `totaux.renommes` + `renommes[]` ; adapter le test existant.
6. `tests/conflict.rs` (harnais #1) : (a) défaut = `skip` : sortie et arborescence identiques à l'actuel, conflit, code 1 ; (b) `rename` : cible existante → `nom-1.ext`, original intact ; `nom-1` déjà présent → `nom-2` (premier suffixe libre) ; jamais d'écrasement ; (c) `--dry-run` : cible renommée affichée, disque inchangé, deux sources visant la même cible → `-1`, `-2` distincts ; (d) `--flat` : doublons de nom provenant de sous-dossiers différents tous déplacés, renommés ; (e) `--compress` (skip si `cwebp`/`ffmpeg` absents) : `photo.webp` existant → `photo-1.webp` ; (f) bilan : `N renommés` + liste ; `--report` : `totaux.renommes` et `renommes[]` ; (g) code de sortie 0 en `rename` sans autre conflit ; (h) `--format json` : clé `renomme` présente uniquement sur les lignes renommées.
7. README : §4 (option), section dédiée (suffixe, exemples `--on-conflict rename`, `--flat`, `--compress`), §8.3 (clés `renommes`), §10 (code de sortie), §11 (garantie « jamais d'écrasement » inchangée), dépannage (l. ~586 : proposer `--on-conflict rename`).
8. `./scripts/check.sh` (build, test, fmt, clippy -D warnings) puis commit.

## 6. Fichiers probablement modifiés
`src/cli.rs`, `src/engine.rs`, `src/output.rs`, `src/report.rs`, `src/ui/mod.rs` (si ligne dédiée), `tests/conflict.rs` (nouveau), `README.md`.

## 7. Tests attendus
- Unitaires : parsing clap ; `suffixed` ; `free_target` (saut de suffixes occupés, planned) ; rendu `Output` (note, JSON conditionnel) ; `report::build`.
- Intégration : un test par critère d'acceptation (5) + `--flat`, `--dry-run`, JSON.
- `./scripts/check.sh` vert ; scénarios `--compress` skippés sans `cwebp`/`ffmpeg` (acceptable).

## 8. Risques et mitigations
- **Régression du défaut `skip`** : le code actuel n'est emprunté que si `Skip` ; test (a) compare avec le comportement d'origine.
- **Course / TOCTOU** : `move_no_clobber` (`create_new`) reste l'arbitre ; retry sur `AlreadyExists` en `Rename`.
- **Boucle infinie / dossier énorme de suffixes** : borne d'essais → erreur explicite.
- **Collisions en dry-run** : `planned` testé en préfixe dans les deux sens (cas fichier vs dossier) pour chaque candidat.
- **Nom converti vs original** : le suffixe s'applique au nom effectivement écrit ; l'ordre « converti » puis « repli original » doit rester cohérent (test dédié si outils présents).
- **Doubles extensions** (`a.tar.gz`) : `a.tar-1.gz` ; documenté, hors périmètre.
- **JSON** : clé `renomme` conditionnelle pour ne pas changer les lignes existantes ; à confirmer si le propriétaire préfère une clé toujours présente.
- **Noms trop longs** (255 octets) après ajout du suffixe : l'erreur de création remonte comme erreur normale.

## 9. Critères d'arrêt
- Le défaut `skip` change la moindre sortie existante → s'arrêter et corriger.
- Le retry ne peut pas s'intégrer sans refonte du flux `convert_and_commit` → signaler.
- Critères de l'issue satisfaits + `./scripts/check.sh` vert.

## Vérification de bout en bout
`cargo run -- -s <tmp> -d <dest> -r mot Dossier --on-conflict rename` avec une cible déjà présente : `nom-1.ext` créé, original intact, bilan `N renommés` + liste ; idem `-n` (cible prévue renommée), `--flat`, `--report`, `--compress` ; sans l'option : conflit comme avant ; `./scripts/check.sh`.
