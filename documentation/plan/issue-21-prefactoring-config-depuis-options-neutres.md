# Implementation plan — Préfactoring : construire la configuration depuis une struct d'options neutre

**Issue**: https://github.com/herveDarritchon/sort-files/issues/21
**Modules impactés**: `src/cli.rs`, `src/main.rs` (lecture seule a priori), tests unitaires `cli.rs`

## 1. Objectif
Extraire de `cli::parse_from` la validation + construction de `Config` dans une entrée unique `build_config(RawOptions) -> Result<Config, String>`, indépendante de clap. `parse_from` ne fait plus que : parse clap → `RawOptions` → `build_config` → mappe l'erreur `String` en `clap::Error` (`ErrorKind::ValueValidation`). Point d'entrée partagé que le futur mode fichier JSON réutilisera. **Zéro changement de comportement visible.**

## 2. Périmètre
### Inclus
- Struct `RawOptions` (pub, sans type clap) : règles déjà ordonnées (`Vec<Rule>`), `otherwise`, `source`, `destination`, `positional`, `dry_run`, `ignore_case`, `flat`, `name_only`, `content_only`, `hide_unmatched`, `dashboard`, `compress`, `keep_originals`, `report`, `verbose`, `quiet`, `format`, `exclude`, `on_conflict`, `journal`.
- Déplacement vers `build_config` de **toutes** les validations aujourd'hui dans `parse_from` : regex des règles (`regex::bytes`), regex d'exclusion, syntaxe positionnelle (2 args, pas de mélange avec `--source/--destination`), `--source` requis, règle ou `--otherwise` requis, `--format json` incompatible avec `--dashboard`, calcul de `SearchMode`.
- Messages d'erreur strictement identiques (mêmes chaînes, même `ErrorKind::ValueValidation` via `cmd.error`).
- Tests unitaires directs de `build_config` (sans clap).

### Hors périmètre
- Mode fichier JSON, désérialisation serde, nouveau flag.
- Conflits portés par clap (`--name-only`/`--content-only`, `--verbose`/`--quiet`, `--keep-originals` requiert `--compress`) : restent des attributs clap (erreurs clap natives, formatage inchangé). À noter dans le plan : `build_config` ne les revalide pas ici ; décision à prendre dans l'issue du mode JSON (ou les dupliquer ici sans changer les messages CLI — non retenu : risque de changer le texte d'erreur).
- `undo` / `clean` (`parse_undo`, `parse_clean`).
- Complétions shell (`--completions` reste géré avant, dans `parse_from`).

## 3. État existant
- `cli.rs:315-405` `parse_from` : mélange parsing clap, ordre `--rule`/`--rule-not` (`ordered_rules`, dépend de `ArgMatches`), validations, construction de `Config`.
- `Config` (`cli.rs:283`) consommé par `main.rs:44` et le moteur ; ne change pas.
- Tests existants `cli.rs` (`errors`, `legacy_positional`, `rules_keep_order_and_kind`, …) servent de filet de non-régression.

## 4. Décisions d'architecture
- `ordered_rules` (couplé à `ArgMatches`) reste côté clap : `parse_from` produit `Vec<Rule>` ordonné puis remplit `RawOptions`.
- `build_config` retourne `Result<Config, String>` (message prêt à l'affichage) ; pas de dépendance à clap → réutilisable par le mode JSON. `parse_from` convertit via `cmd.error(ErrorKind::ValueValidation, msg)`.
- Ordre des validations **inchangé** (regex règles → regex exclusion → positionnel → source → règle/otherwise → json+dashboard) pour conserver le message affiché quand plusieurs erreurs coexistent.
- `RawOptions` et `build_config` placés dans `cli.rs` (module unique, pas de nouveau fichier) ; extraction en module dédié laissée à l'issue suivante si utile.

## 5. Plan de travail
1. Définir `RawOptions` (+ `Default` si utile aux tests).
2. Écrire `build_config` en déplaçant le corps de validation/construction de `parse_from` (copie fidèle des messages).
3. Réécrire `parse_from` : completions → règles ordonnées → `RawOptions` → `build_config` → mapping d'erreur.
4. Ajouter tests unitaires `build_config` (un par validation : regex règle, regex exclusion, positionnel invalide, source manquante, ni règle ni otherwise, json+dashboard, positionnel valide, mode name/content/both).
5. `./scripts/check.sh`.

## 6. Fichiers probablement modifiés
`src/cli.rs` uniquement (+ ce plan dans `documentation/plan/`).

## 7. Tests attendus
- Existants `cli.rs` inchangés et verts (preuve de non-régression des messages).
- `tests/cli.rs` (intégration) inchangé et vert.
- Nouveaux tests unitaires `build_config` comparant les messages exacts.
- `./scripts/check.sh` vert (scénarios `--compress` possiblement `SKIP` sans `cwebp`/`ffmpeg`).

## 8. Risques et mitigations
- Dérive de message/ordre d'erreur → copier les chaînes telles quelles, garder l'ordre, tests sur messages exacts.
- Perte de l'ordre `--rule`/`--rule-not` → `ordered_rules` reste dans `parse_from`, test `rules_keep_order_and_kind` existant.
- Duplication future des conflits clap dans le mode JSON → consigné hors périmètre, à traiter dans l'issue JSON.

## 9. Stop criteria
- Un test existant échoue ou un message d'erreur CLI change → corriger avant de continuer.
- Nécessité de toucher `Config` ou le moteur → hors périmètre, s'arrêter et rapporter.
- `./scripts/check.sh` doit passer avant tout commit.
