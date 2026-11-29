# Plan d'implémentation — Exclusions : `--exclude REGEXP` et `.sortignore`
**Issue** : https://github.com/herveDarritchon/sort-files/issues/4 (bloquée par #1, livrée)
**ADR** : aucun
**Modules impactés** : `src/cli.rs`, `src/main.rs`, `src/scan.rs`, `src/engine.rs`, `src/report.rs`, `src/ui/mod.rs` (bilan), `tests/cli.rs` (+ éventuel `tests/exclude.rs`), `README.md` (§3, §4, §8, §11)

## 1. Objectif
Permettre d'écarter du tri des fichiers ou dossiers via `--exclude REGEXP` (répétable) et un fichier `.sortignore` à la racine de la source. Un élément exclu n'est ni lu, ni déplacé, ni compté comme non classé ; un dossier exclu n'est pas parcouru. Le nombre d'éléments exclus apparaît dans le bilan.

## 2. Périmètre
### Inclus
- `--exclude <REGEXP>` répétable, appliqué au **chemin relatif à la source** (séparateur `/`, sans `./` initial), pour fichiers **et** dossiers.
- Exclusion d'un dossier = pas de `read_dir` dessous (élagage dans l'inventaire), donc contenu jamais lu ni compté.
- `.sortignore` à la racine de SOURCE, lu s'il existe : une regexp par ligne, lignes vides et lignes commençant par `#` ignorées. Fusionné avec les `--exclude` (union).
- Compteur `exclus` : ligne de bilan texte (stdout, `-q` compris), et clé dans `--report` (`totaux.exclus`). En `--format json`, pas de bilan texte (inchangé, cf. #2).
- Validation des regexp d'exclusion avant tout déplacement : regexp invalide → code 2, rien déplacé (comme les règles).
- README : option, sémantique (chemin relatif, dossiers élagués), format `.sortignore`, exemples.

### Hors périmètre
- Syntaxe glob/gitignore (négation `!`, `**`, ancrage par dossier) : le ticket impose des regexp.
- `.sortignore` dans les sous-dossiers ou hors source ; option pour changer le nom du fichier.
- Exclusion sur le contenu ; modification des règles `--rule`/`--rule-not`.
- Tickets #3, #5, #6.

## 3. État existant
- `scan::inventory(src)` (`src/scan.rs`) : parcours itératif, ignore déjà les entrées cachées (donc `.sortignore` lui-même n'est jamais trié) et les liens ; retourne `(Vec<PathBuf>, bool)`. Point d'élagage naturel : le `match entry.file_type()` avant `stack.push`.
- `Config` (`cli.rs`) porte les options ; regexp des règles compilées dans `main.rs` (`RegexBuilder` + `ignore_case`) avec échec code 2 via `fail`.
- `engine::run` appelle `scan::inventory`, fixe `stats.total`, imprime le bilan (`Bilan : … non classés, … conflits, … erreurs.`) puis `ui::print_text_summary`. `report::build` sérialise `totaux`.
- `Stats` n'a pas de compteur d'exclusions.
- Les dossiers vidés par déplacement sont élagués par `prune_dirs` (chaîne des seuls dossiers vidés) : un dossier exclu n'étant pas parcouru n'est jamais vidé ni supprimé.

## 4. Décisions d'architecture
- Nouveau type `Excludes` (dans `scan.rs`, ou petit module `exclude.rs`) : `Vec<Regex>` + `fn is_excluded(&self, rel: &str) -> bool` ; construit dans `main.rs` à partir des `--exclude` et du `.sortignore`. Séparation lecture/compilation pour tester sans I/O.
- `inventory(src, &Excludes) -> Inventory { files, complete, excluded }` (struct nommée plutôt que tuple à 3 champs). `excluded` = nombre d'entrées écartées au niveau où le motif a matché (un dossier exclu compte 1, pas son contenu).
- Regexp en `regex::Regex` (UTF-8) sur le chemin relatif `to_string_lossy` ; **suit `-i/--ignore-case`** par cohérence avec les règles (décision à signaler dans le README). Recherche non ancrée (comme les règles), ancrage possible avec `^`/`$`.
- Les entrées cachées restent ignorées d'office et **ne comptent pas** comme exclues (comportement actuel inchangé).
- Erreur de lecture de `.sortignore` existant mais illisible, ou regexp invalide dedans/en CLI : échec code 2 avec message indiquant l'origine (option ou `.sortignore:<ligne>`).
- `Stats.excluded: usize` alimenté après l'inventaire ; bilan : suffixe `, N exclus` affiché seulement si N > 0 (garde la sortie par défaut inchangée → non-régression des tests existants). `report.rs` : `totaux.exclus` (toujours présent, 0 si aucun).
- Dashboard : `total` reste le nombre de fichiers triables ; exclus non comptés dans la progression.

## 5. Plan de travail
1. `cli.rs` : ajouter `--exclude <REGEXP>` (`Append`, `value_parser = text`), champ `Config.exclude: Vec<String>` ; test de parsing (répétition, absence = vide) ; compléter l'aide/NOTES.
2. `scan.rs` (ou `exclude.rs`) : type `Excludes` (compilation, `is_excluded`), lecture/parsing de `.sortignore` (commentaires, lignes vides, numéro de ligne dans les erreurs) ; adapter `inventory` : calcul du chemin relatif, élagage des dossiers exclus, comptage ; tests unitaires (fichier exclu, dossier élagué sans lecture, motif ancré, `-i`, caché non compté, commentaires `.sortignore`).
3. `main.rs` : construire `Excludes` (CLI + `.sortignore`) **avant** le moindre déplacement, échec code 2 sur regexp invalide ; passer à `engine::run`.
4. `engine.rs` : adapter l'appel à `inventory`, renseigner `stats.excluded`, ajouter l'indicateur au bilan (et au dashboard/`print_text_summary` si pertinent) ; inventaire incomplet reste géré comme aujourd'hui.
5. `report.rs` : ajouter `totaux.exclus` ; adapter le test existant.
6. Tests d'intégration (`tests/cli.rs`, harnais de #1) : (a) fichier exclu par `--exclude` reste en place, absent des non classés, compté au bilan ; (b) dossier exclu : contenu non déplacé et non parcouru (même un fichier qui matcherait une règle), compté 1 ; (c) `--exclude` répété ; (d) `.sortignore` seul, puis combiné à `--exclude` ; (e) regexp invalide (CLI et `.sortignore`) → code 2, rien déplacé ; (f) `--dry-run` identique ; (g) `--report` contient `totaux.exclus` ; (h) non-régression : sans exclusion, sortie du bilan identique.
7. README : §3 (fonctionnement), §4 (option), nouvelle sous-section dédiée (sémantique chemin relatif, `.sortignore`, exemples `--exclude '^node_modules$'`, `--exclude '\.tmp$'`), §8.3 (clé `exclus`), §11 (garantie : exclus jamais lus/déplacés).
8. `./scripts/check.sh` (build, test, fmt, clippy -D warnings) puis commit.

## 6. Fichiers probablement modifiés
`src/cli.rs`, `src/main.rs`, `src/scan.rs` (ou nouveau `src/exclude.rs` + `mod`), `src/engine.rs`, `src/report.rs`, `src/ui/mod.rs` (si ligne de bilan dédiée), `tests/cli.rs` (ou `tests/exclude.rs`), `README.md`.

## 7. Tests attendus
- Unitaires : parsing clap, `Excludes::is_excluded` (relatif, ancré, `-i`), parsing `.sortignore`, `inventory` (élagage et comptage).
- Intégration : un test par critère d'acceptation (5), dont le test explicite « dossier exclu + fichier exclu » ; erreurs de regexp ; `--report`.
- `./scripts/check.sh` vert ; scénarios `--compress` skippés sans `cwebp`/`ffmpeg` (acceptable).

## 8. Risques et mitigations
- **Sémantique « chemin relatif » ambiguë** (un motif `tmp` matche aussi `a/tmp_b/x`) : non ancré comme les règles ; documenter l'ancrage `^…$` et `(^|/)nom($|/)` en exemples.
- **Portabilité du séparateur** : normaliser en `/` pour le test des motifs.
- **Changement de signature `inventory`** : tests existants de `scan.rs` à adapter ; périmètre limité.
- **Bilan modifié** : suffixe seulement si N > 0 pour ne pas casser les assertions existantes.
- **`-i` appliqué aux exclusions** : choix de cohérence non imposé par le ticket ; à confirmer avec le propriétaire si contesté.
- **Dossier exclu contenant des fichiers déjà « matchés » par une règle** : volontairement jamais lus ; couvert par test.
- **`.sortignore` non UTF-8** : lecture lossy ou erreur claire (code 2) ; trancher à l'implémentation et documenter.

## 9. Critères d'arrêt
- Un test existant dépend du texte exact du bilan et le suffixe conditionnel ne suffit pas → s'arrêter et valider le format avec le propriétaire.
- Impossible d'élaguer sans refonte du parcours d'inventaire → signaler.
- Critères de l'issue satisfaits + `./scripts/check.sh` vert.

## Vérification de bout en bout
`cargo run -- -s <tmp> -d <dest> -r mot Dossier -n --exclude '^archives$' --exclude '\.tmp$'` : fichiers/dossiers exclus absents de la sortie, bilan avec `N exclus` ; idem avec un `.sortignore` ; regexp invalide → code 2 ; `./scripts/check.sh`.
