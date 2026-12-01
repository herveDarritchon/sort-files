# Implementation plan — `--config` : règles et exclusions en complément du fichier

**Issue**: https://github.com/herveDarritchon/sort-files/issues/42 (bloquée par #41 — **PR #45 encore ouverte** au moment de la rédaction)
**ADR**: aucun
**Likely impacted modules**: `src/cli.rs` (`overlay`, listes d'ids, branche `--config` de `parse_from`, aide `NOTES`), `tests/config.rs`, `README.md` §4.1 (correction minimale)

## 0. Prérequis
Ce plan s'appuie sur le code de la **PR #45** (ticket #41 : `raw_from_cli`, `overlay`, `OVERRIDE_IDS` / `DEFERRED_IDS` / `REFUSED_IDS`), pas encore fusionnée dans `main`. À implémenter **après fusion de #45**, ou en branche empilée sur `feat/issue-41-config-cli-overrides` (rebase sur `main` une fois #45 fusionnée). Si le code de #45 change en relecture, revalider §3.

## 1. Objectif
Avec `--config`, `--rule`, `--rule-not` et `--exclude` complètent le fichier au lieu d'être refusés :
- les règles CLI sont placées **avant** celles de `rules` du JSON, dans l'ordre d'apparition de la ligne de commande (entre `--rule` et `--rule-not` aussi) — la première règle satisfaite gagne ;
- les motifs `--exclude` s'**ajoutent** à `exclude` du JSON ;
- validations évaluées sur le résultat fusionné (regex invalide : mêmes messages qu'en CLI).
Cas visé : `sort-files --config tri.json --rule urgent Prioritaire`.

## 2. Périmètre
### Inclus
- Fusion des règles (CLI avant JSON) et des exclusions (cumul), pour un fichier de tri.
- Suppression du refus provisoire de `--rule`, `--rule-not`, `--exclude` avec `--config`.
- Tests unitaires et d'intégration ; correction minimale de l'aide et du README.

### Hors périmètre
- `undo` / `clean` avec options CLI (#43) : toute option reste refusée avec un fichier `undo`/`clean`.
- Refonte de la documentation (#44) ; option pour retirer une règle ou une exclusion du fichier.
- `positional` et `--completions` : restent refusés.

## 3. État existant (code de la PR #45)
- `raw_from_cli(cli, &matches) -> RawOptions` produit déjà `rules` dans l'ordre de la ligne de commande (`ordered_rules` pour `--rule` puis `--rule-not`, tri par index d'apparition) et `exclude`.
- `overlay(base, cli, explicit)` surcharge les scalaires/drapeaux **et laisse volontairement `rules` et `exclude` du fichier intacts** ; un test (`overlay_flags_only_activate_and_keep_lists`) fige ce comportement avec `exclude` du fichier `["x"]` et de la CLI `["y"]`.
- `parse_from` : avec un fichier de tri, refuse `given ∩ DEFERRED_IDS` (`rule`, `rule_not`, `exclude`) via `refuse(id)` avant `overlay`. Avec `undo`/`clean`, refuse toute option fournie (`given` non vide).
- `build_config` valide **déjà** chaque règle (« Expression régulière invalide « … » ») et chaque motif d'exclusion (« Expression régulière d'exclusion invalide « … » »), et exige « au moins une règle ou --otherwise » — le tout **après fusion**, sans rien ajouter.
- Garde-fou de classification (`every_cli_option_is_classified_for_config`) : liste `DEFERRED_IDS` pour `rule`, `rule_not`, `exclude`.
- Textes à corriger : `NOTES` (« --rule, --rule-not et --exclude ne sont pas encore combinables »), README §4.1 (« Pour l'instant, `--rule`, `--rule-not`, `--exclude`, … refusés »), test `config_refuses_options_that_cannot_be_combined` (lignes `--rule` et `--exclude`).

## 4. Décisions d'architecture
- **Fusion dans `overlay`** (pas dans `parse_from`) pour garder un point unique, pur et testable :
  - règles : si `explicit("rule")` ou `explicit("rule_not")`, `base.rules = cli.rules ++ base.rules` ; `cli.rules` est déjà trié par ordre d'apparition (aucun nouveau tri) ;
  - exclusions : si `explicit("exclude")`, `base.exclude = base.exclude ++ cli.exclude` (l'ordre n'a pas d'effet sur un filtre d'exclusion ; fichier d'abord, CLI ensuite, sans doublon forcé).
- **Classification** : `rule`, `rule_not`, `exclude` passent de `DEFERRED_IDS` à une nouvelle liste `MERGE_IDS` ; `DEFERRED_IDS` disparaît (le refus pour `undo`/`clean` n'utilise que `given.is_empty()`). Le garde-fou de classification est mis à jour en conséquence.
- **Validation inchangée** : regex invalides et « au moins une règle ou `--otherwise` » restent portées par `build_config` ; une règle CLI seule suffit si le JSON n'a ni `rules` ni `otherwise`.
- Pas de nouvelle dépendance ; `config_file.rs`, `main.rs`, moteur, `undo.rs`, `clean.rs` inchangés.

## 5. Plan de travail
1. `cli.rs` : étendre `overlay` (règles CLI avant JSON, exclusions cumulées) ; créer `MERGE_IDS`, supprimer `DEFERRED_IDS` et son refus dans la branche `Sort` de `parse_from`.
2. `cli.rs` : mettre à jour `NOTES` et le doc-comment de `--config` ; adapter `every_cli_option_is_classified_for_config`.
3. Tests unitaires : fusion des règles/exclusions dans `overlay` ; adapter `overlay_flags_only_activate_and_keep_lists` (le cas « liste du fichier intacte » reste vrai quand `rule`/`exclude` ne sont pas explicites).
4. Tests d'intégration `tests/config.rs` : retirer les lignes `--rule`/`--exclude` de `config_refuses_options_that_cannot_be_combined`, ajouter les cas §7.
5. README §4.1 : corriger la phrase « pour l'instant … refusés » (règles/exclusions désormais combinables, ordre et cumul), sans refonte (#44).
6. `./scripts/check.sh` jusqu'au vert.

## 6. Fichiers probablement modifiés
- `src/cli.rs`
- `tests/config.rs`
- `README.md` (§4.1, correction minimale)

## 7. Tests attendus
Unitaires (`cli.rs`) :
- `overlay` : règles CLI placées avant celles du fichier ; ordre CLI conservé (`--rule-not` avant `--rule` si donné ainsi) ; `rule` ou `rule_not` non explicite → règles du fichier seules.
- `overlay` : exclusions CLI ajoutées à celles du fichier ; non explicite → fichier seul.
- Classification : plus aucune option « différée » ; toute option reste classée.

Intégration (`tests/config.rs`, binaire réel) :
- **Priorité** : fichier avec règle `a`→`J` ; fichier `urgent_a.txt` ; CLI `--rule urgent P` → classé dans `P` (règle CLI d'abord) ; sans la règle CLI → `J` (le JSON seul se comporte comme avant).
- **Ordre CLI** : `--rule-not x X --rule urgent P` (dans cet ordre) respecté, y compris par rapport aux règles du fichier.
- **Règle CLI seule** : fichier sans `rules` ni `otherwise` + `--rule a T` → tri effectué ; fichier vide de règles sans option CLI → erreur « Indiquer au moins une règle ou --otherwise. » (inchangé).
- **Exclusions cumulées** : fichier `exclude: ["\\.tmp$"]` + CLI `--exclude "^cache/"` → fichiers `x.tmp` et `cache/y.txt` intacts, autres triés.
- **Regex invalides** : `--rule "(" X` → « Expression régulière invalide » ; `--exclude "("` → « Expression régulière d'exclusion invalide » ; code 2, rien déplacé.
- **Refus conservés** : `SRC DEST`, `--completions bash`, fichier `undo` + `--rule x Y` → toujours refusés.
- Non-régression : suites existantes vertes ; sans `--config`, `--rule`/`--exclude` inchangés.

## 8. Risques et mitigations
- **Dépendance non fusionnée (PR #45)** → §0 : implémenter après fusion ou en branche empilée ; revalider §3 si #45 évolue.
- **Ordre des règles ambigu** (`--rule` vs `--rule-not` + fichier) → un seul tri par index d'apparition déjà fait par `raw_from_cli` ; concaténation CLI-puis-fichier testée explicitement.
- **Test unitaire existant figeant « listes intactes »** → ne pas l'affaiblir : conserver le cas non explicite, ajouter les cas explicites.
- **Doublons** (même motif dans fichier et CLI) → sans effet fonctionnel ; pas de dédoublonnage (hors périmètre).
- **Régression sans `--config`** → `overlay` n'est appelée qu'avec `--config` ; suites CLI existantes comme filet.

## 9. Stop criteria
- Besoin de toucher `build_config`, `config_file.rs`, le moteur, `undo.rs`/`clean.rs` ou d'ajouter une dépendance → s'arrêter et rapporter.
- Le code de #45 ne correspond plus à §3 (`overlay`, listes d'ids) → s'arrêter et réaligner le plan.
- Un message CLI existant change ou un test existant (hors adaptations listées) casse → corriger avant de poursuivre.
- `./scripts/check.sh` doit passer avant tout commit.
