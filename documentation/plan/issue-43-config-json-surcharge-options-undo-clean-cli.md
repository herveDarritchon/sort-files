# Implementation plan — `--config` : surcharge des options pour `undo` et `clean`

**Issue**: https://github.com/herveDarritchon/sort-files/issues/43 (bloquée par #41, fusionné ; #42 = PR #46 ouverte, indépendante)
**ADR**: aucun
**Likely impacted modules**: `src/cli.rs` (branche `--config` de `parse_from`, nouvelle surcharge `UndoConfig`, tests unitaires), `tests/config.rs`, `README.md` §4.1 (correction minimale)

## 1. Objectif
Avec un fichier `command: undo` ou `command: clean`, les options CLI **explicitement données** `--journal`, `-n/--dry-run`, `--format`, `--quiet` surchargent les valeurs du fichier ; les autres gardent celle du fichier. Cas visé : `sort-files --config undo.json -n`. Les options propres au tri (`--rule`, `--source`, `--compress`…) restent refusées avec un message clair, code 2, rien touché.

## 2. Périmètre
### Inclus
- Surcharge de `journal`, `dry_run`, `format`, `quiet` pour `Undo` et `Clean` (même mécanisme que le tri : `value_source == CommandLine`, drapeaux qui ne font qu'activer).
- Refus explicite de toute autre option avec un fichier `undo`/`clean`, message nommant la commande du fichier.
- Journal absent des deux côtés = dernier journal (comportement existant d'`undo::run`/`clean::run`).
- Tests unitaires et d'intégration ; correction minimale de l'aide et du README.

### Hors périmètre
- Logique de `undo.rs` / `clean.rs`, format du journal, `config_file.rs`.
- Refonte de la documentation et du tableau de parité (#44).
- Désactivation par la CLI d'un drapeau `true` du fichier.
- Refus conservés de `SOURCE DESTINATION` et `--completions`.

## 3. État existant
- `parse_from` : avec `--config`, refuse d'abord `REFUSED_IDS` (`positional`, `completions`), charge le fichier, puis : `Sort` → `overlay` + `build_config` ; `Undo`/`Clean` → **refus de toute option** (`given` non vide, via `refuse(&given[0])`) sinon `Parsed::Undo|Clean`.
- `UndoConfig { journal: Option<String>, dry_run, format, quiet }` ; `CleanConfig` en est un alias.
- `raw_from_cli` expose déjà `journal`, `dry_run`, `format`, `quiet` depuis `Cli` ; `given` = ids clap explicitement passés (`value_source == CommandLine`), donc les défauts clap (`--format text`) n'écrasent rien.
- En CLI `sort-files undo`, le journal est positionnel ; côté `Cli` de tri c'est l'option `--journal`. Avec `--config`, c'est `--journal` qui surcharge (le positionnel reste refusé).
- `refuse(id)` produit « « --x » ne peut pas être combinée avec --config. » : générique, sans mention de la commande du fichier.
- Test existant à adapter : `config_refuses_options_that_cannot_be_combined` (fichier `undo` + `--rule x Y`) reste valable ; vérifier le nouveau texte du message.
- Références de test : `tests/config.rs` (`run_config`, `json_for`, scénarios undo/clean via config), `tests/undo.rs`, `tests/clean.rs` ; journal par défaut isolé par `XDG_STATE_HOME`.

## 4. Décisions d'architecture
- **`overlay_journal_command(base: UndoConfig, cli: &RawOptions, explicit) -> UndoConfig`** dans `cli.rs` : fonction pure, symétrique d'`overlay`, réutilisant `raw_from_cli` (aucune nouvelle logique de lecture CLI). Une seule fonction sert `Undo` et `Clean` (même type).
- **Liste d'ids** `JOURNAL_IDS = ["journal", "dry_run", "format", "quiet"]` (surchargeables). Toute autre option donnée (hors `REFUSED_IDS`, déjà traités) est refusée.
- **Message de refus dédié** pour ce cas : `« --rule » n'est pas utilisable avec command « undo » (options admises : --journal, --dry-run, --format, --quiet).` Le nom de commande vient de la variante chargée. Code 2, avant toute exécution. Le message générique « ne peut pas être combinée avec --config » reste pour `positional`/`completions`.
- **Garde-fou de classification** (`every_cli_option_is_classified_for_config`) inchangé : `journal`, `dry_run`, `format`, `quiet` sont déjà dans `OVERRIDE_IDS` pour le tri ; ajouter un test qui vérifie que `JOURNAL_IDS` ⊂ `OVERRIDE_IDS` (cohérence) et que chaque id de `JOURNAL_IDS` existe dans `UndoCli`/`CleanCli` (via `undo_command()` / `clean_command()`, `journal` positionnel mappé).
- Pas de nouvelle dépendance ; `config_file.rs`, `main.rs`, `undo.rs`, `clean.rs` inchangés.

## 5. Plan de travail
1. `cli.rs` : ajouter `JOURNAL_IDS` et `overlay_journal_command`.
2. `cli.rs` : réécrire la branche `Undo`/`Clean` de `parse_from` : refuser toute option donnée hors `JOURNAL_IDS` (message dédié, nom de commande), puis surcharger et renvoyer `Parsed::Undo|Clean`.
3. `cli.rs` : mettre à jour le texte `NOTES` / doc-comment de `--config` (options admises avec `undo`/`clean`).
4. Tests unitaires (§7).
5. Tests d'intégration `tests/config.rs` (§7).
6. README §4.1 : corriger la phrase « toute option avec un fichier `undo`/`clean` est refusée » (seules `--journal`, `-n`, `--format`, `--quiet` surchargent), sans refonte (#44).
7. `./scripts/check.sh` jusqu'au vert.

## 6. Fichiers probablement modifiés
- `src/cli.rs`
- `tests/config.rs`
- `README.md` (§4.1, correction minimale)

## 7. Tests attendus
Unitaires (`cli.rs`) :
- `overlay_journal_command` : option explicite remplace ; non explicite conserve (y compris `format` par défaut clap) ; drapeaux `dry_run`/`quiet` seulement activés ; `journal` explicite remplace `None` et une valeur du fichier.
- Cohérence de `JOURNAL_IDS` avec `OVERRIDE_IDS` et avec les arguments d'`undo_command()`/`clean_command()`.

Intégration (`tests/config.rs`, binaire réel) :
- **Undo** : tri réel avec journal explicite, puis `--config undo.json -n` → bilan « restaurations prévues », rien restauré ; puis sans `-n` → restauration.
- `--config undo.json --format json` → lignes JSON valides ; `--quiet` → bilan seul ; `--journal autre.jsonl` l'emporte sur le `journal` du fichier.
- **Clean** : même matrice (`-n`, `--format json`, `--quiet`, journal CLI) ; scénario avec conversion ignoré sans `cwebp`/`ffmpeg` (garde habituelle), scénario de simulation sans outils toujours exécuté.
- Journal absent des deux côtés → dernier journal (`XDG_STATE_HOME` isolé), comme en CLI.
- Option de tri avec `undo` / `clean` (`--rule x Y`, `--source`, `--compress`, `--exclude`) → code 2, message nommant la commande, fichiers intacts.
- Refus conservés : `SRC DEST`, `--completions bash` avec un fichier undo.
- Non-régression : tri via `--config` (#41/#42) et suites `undo`/`clean` CLI inchangées.

## 8. Risques et mitigations
- **Journal positionnel vs `--journal`** : documenter que seule `--journal` surcharge avec `--config` ; test dédié.
- **Défaut clap écrasant le fichier** (`--format`) → `value_source`, test `format` non explicite.
- **Message de refus modifié** pour `undo`/`clean` → un seul test existant concerné (`--rule` avec `undo`), adapté ; le message générique reste pour les autres refus.
- **Phase intermédiaire** : #44 fera la doc complète ; ne corriger ici que les phrases devenues fausses.
- **Dépendance à #46** : indépendante fonctionnellement (touche une autre branche de `parse_from`) ; conflit de rebase possible dans `parse_from` et `tests/config.rs`, à résoudre à la fusion.

## 9. Stop criteria
- Besoin de toucher `config_file.rs`, `undo.rs`, `clean.rs`, le moteur de tri ou d'ajouter une dépendance → s'arrêter et rapporter.
- Un message CLI existant (hors refus `undo`/`clean` documenté) change ou un test existant casse → corriger avant de poursuivre.
- `./scripts/check.sh` doit passer avant tout commit.
