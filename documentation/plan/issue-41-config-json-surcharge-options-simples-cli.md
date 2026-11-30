# Implementation plan — `--config` : surcharge des options simples par la CLI (tri)

**Issue**: https://github.com/herveDarritchon/sort-files/issues/41 (aucun bloqueur ; suivie de #42 règles/exclusions, #43 undo/clean, #44 doc/parité)
**ADR**: aucun
**Likely impacted modules**: `src/cli.rs` (`parse_from`, attribut de `--keep-originals`, aide), `tests/config.rs`, `README.md` §4 et §4.1 (correction minimale), éventuellement `tests/keep_originals.rs`

## 1. Objectif
Avec `--config tri.json` (`command` absent ou `sort`), les options de la ligne de commande ne sont plus refusées : celles **explicitement données** surchargent les valeurs du JSON, les autres gardent la valeur du fichier. Cas visé : `sort-files --config tri.json -n` ou `-p`. Validations évaluées sur le résultat fusionné, mêmes messages qu'en CLI seule.

## 2. Périmètre
### Inclus
- Surcharge des options scalaires et drapeaux : `source`, `destination`, `otherwise`, `dry_run`, `ignore_case`, `name_only`, `content_only`, `flat`, `compress`, `keep_originals`, `on_conflict`, `report`, `journal`, `verbose`, `quiet`, `hide_unmatched`, `dashboard`, `format`.
- Un drapeau ne peut qu'**activer** ; il ne désactive pas un `true` du JSON.
- Seule une option explicitement présente sur la ligne de commande surcharge (les valeurs par défaut clap — `--format text`, `--on-conflict skip` implicites — n'écrasent jamais le JSON).
- Refus **conservés** : syntaxe positionnelle `SOURCE DESTINATION`, `--completions`.
- Refus **temporaires** (levés par #42 / #43) : `--rule`, `--rule-not`, `--exclude` avec `--config` ; toute option avec un fichier `command: undo|clean`. Évite d'ignorer silencieusement une option.

### Hors périmètre
- Fusion des règles et des exclusions (#42), surcharge pour `undo`/`clean` (#43).
- Refonte de la documentation (#44) — seulement la correction minimale des phrases devenues fausses.
- Option `--no-xxx` pour désactiver un drapeau du JSON.

## 3. État existant
- `parse_from` (`cli.rs`) : si `cli.config` est présent, refuse toute autre option `ValueSource::CommandLine` avec « --config est exclusif… », **avant** de charger le fichier ; puis `config_file::load(path)` → `ConfigFile::{Sort, Undo, Clean}` → `build_config(raw)` / `Parsed::Undo|Clean`.
- Sans `--config`, `RawOptions` est construit champ par champ depuis `Cli` + règles ordonnées (`ordered_rules`), puis `build_config`.
- `build_config` porte déjà toutes les incompatibilités inter-champs (`name_only`/`content_only`, `keep_originals`/`compress`, `verbose`/`quiet`, `format json`/`dashboard`) — vérifiées **sur la fusion** sans rien ajouter.
- Défauts clap implicites : `format` (`default_value_t = Text`), `on_conflict` (`default_value_t = Skip`) → `value_source` = `DefaultValue`, distinguable d'un argument donné.
- **Piège** : `--keep-originals` déclare `requires = "compress"` côté clap (`cli.rs`, `#[arg(long, requires = "compress")]`). Clap l'évalue avant toute fusion : `--config f.json --keep-originals` échouerait même si le JSON contient `compress: true`. Les autres exclusions clap (`name_only`/`content_only`, `-v`/`--quiet`) ne concernent que deux options **toutes deux sur la CLI** : sans effet sur la fusion.
- Tests existants à adapter : `tests/config.rs::config_is_exclusive` (attend le refus de `--flat`, `-n`, `--format json`, `SRC DEST`, `--completions`) ; le message d'aide `--config` « (exclusif : aucune autre option) » et le paragraphe `NOTES` « sans autre option » ; `README.md` (« ne se combine avec **aucune** autre option », tableau §4).

## 4. Décisions d'architecture
- **Extraire `raw_from_cli(&Cli, &ArgMatches) -> RawOptions`** (bloc existant de `parse_from`, aucune logique nouvelle) et ajouter **`overlay(base: RawOptions, cli: RawOptions, explicit: impl Fn(&str) -> bool) -> RawOptions`** : pour chaque champ surchargeable, si `explicit("<id clap>")` alors la valeur CLI remplace/active, sinon le JSON est conservé. Pure et testable sans clap ; le prédicat est `matches.value_source(id) == Some(CommandLine)`.
- **Ordre de `parse_from` avec `--config`** : (1) refuser `positional` et `completions` ; (2) charger le fichier ; (3) `Sort` → refuser `rule`/`rule_not`/`exclude` (temporaire), sinon `overlay` puis `build_config` ; `Undo`/`Clean` → refuser toute autre option (temporaire, comportement actuel).
- **Message unique de refus** : `« --xxx » ne peut pas être combinée avec --config.` (plus de mention d'« exclusivité », cf. #44). Même code de sortie 2.
- **`--keep-originals`** : retirer `requires = "compress"` côté clap ; la règle reste garantie par `build_config` (« --keep-originals nécessite --compress. », déjà partagé CLI/JSON depuis #24, code 2). **Écart assumé** : sans `--config`, le message d'erreur n'est plus celui de clap (anglais, avec usage) mais le message français partagé ; comportement (rejet, code 2) identique. À confirmer à la relecture.
- **Garde-fou anti-oubli** : un test unitaire classe **chaque** option de `Cli` dans l'une des trois listes `OVERRIDE` / `DEFERRED` (#42/#43) / `REFUSED` et échoue si une nouvelle option n'est classée nulle part (prépare la parité #44).
- Pas de nouvelle dépendance ; `config_file.rs`, `main.rs`, `undo.rs`, `clean.rs` inchangés.

## 5. Plan de travail
1. `cli.rs` : extraire `raw_from_cli` ; ajouter `overlay` + la liste des ids surchargeables.
2. `cli.rs` : réorganiser la branche `--config` de `parse_from` (ordre §4), nouveau message de refus.
3. `cli.rs` : retirer `requires = "compress"` de `--keep-originals` ; mettre à jour le doc-comment de `--config` et le texte `NOTES`.
4. Tests unitaires : `overlay` (§7) et garde-fou de classification des options.
5. Tests d'intégration `tests/config.rs` : remplacer `config_is_exclusive` par les nouveaux cas (§7).
6. README : corriger les phrases devenues fausses (§4 tableau `--config`, §4.1 intro), sans refonte (#44).
7. `./scripts/check.sh` jusqu'au vert.

## 6. Fichiers probablement modifiés
- `src/cli.rs`
- `tests/config.rs`
- `README.md` (corrections minimales §4 / §4.1)
- `tests/keep_originals.rs` seulement si une assertion dépendait du texte clap (le contrôle actuel porte sur le code 2).

## 7. Tests attendus
Unitaires (`cli.rs`) :
- `overlay` : option scalaire explicite remplace le JSON ; non explicite le conserve ; drapeau explicite active ; drapeau absent laisse un `true` du JSON ; `verbose` explicite remplace ; `format`/`on_conflict` par défaut n'écrasent pas.
- Classification : toute option de `Cli` appartient à `OVERRIDE`, `DEFERRED` ou `REFUSED`.
- `--keep-originals` sans `compress` toujours refusé (parse), message « --keep-originals nécessite --compress. ».

Intégration (`tests/config.rs`, binaire réel) :
- `--config` + `-n` : rien déplacé, règles du JSON appliquées (aperçu `[DRY-RUN]`).
- `--config` + `--format json` : sortie JSON ; `-p` : détails de tableau de bord sur stderr.
- `--config` (JSON `on_conflict: skip`) + `--on-conflict rename` : renommage appliqué.
- `--config` + `--destination` / `--source` : valeur CLI l'emporte.
- JSON `name_only` + CLI `--content-only` → refusé (message habituel) ; JSON `quiet` + CLI `-v` → refusé ; JSON `compress` + CLI `--keep-originals` (avec `-n`, donc sans outils) → accepté ; `--keep-originals` seul sans compress nulle part → refusé.
- Options absentes de la CLI : valeurs du JSON conservées (un test avec `ignore_case` du JSON non repassé).
- Refus conservés : `SRC DEST`, `--completions bash` ; refus temporaires : `--rule x Y`, `--exclude x` avec `--config` ; fichier `command: undo` + `-n`.
- Non-régression : sans `--config`, suites existantes vertes.

## 8. Risques et mitigations
- **`requires` de clap** (piège §3) → retrait ciblé, règle conservée par `build_config`, test dédié ; écart de message documenté.
- **Valeur par défaut qui écraserait le JSON** → décision par `value_source`, jamais par comparaison de valeur ; tests `format`/`on_conflict`.
- **Drapeau non désactivable** → limite assumée (#44 la documente) ; aucun `--no-xxx`.
- **Régression du chemin sans `--config`** → extraction pure de `raw_from_cli`, aucun changement de logique ; suites CLI existantes comme filet.
- **Phase intermédiaire incohérente** (règles/exclusions et undo/clean encore refusés) → messages explicites, levés par #42 et #43.

## 9. Stop criteria
- Besoin de toucher `config_file.rs`, `build_config` (sauf message), le moteur, `undo.rs`/`clean.rs` ou d'ajouter une dépendance → s'arrêter et rapporter.
- Un message CLI existant (hors `--keep-originals` documenté) change ou un test existant (hors `config_is_exclusive`) casse → corriger avant de poursuivre.
- `./scripts/check.sh` doit passer avant tout commit.
