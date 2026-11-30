# Implementation plan — Parité CLI / JSON, README et aide

**Issue**: https://github.com/herveDarritchon/sort-files/issues/30 (bloquée par #23 à #29, tous fusionnés ; PR #39 fusionnée)
**ADR**: aucun
**Likely impacted modules**: `src/config_file.rs` (tests de parité), `src/cli.rs` (accesseurs de test, aide), `tests/cli.rs` ou `tests/config.rs` (aide), `README.md` §4.1 (+ lien dans le tableau §4)

## 1. Objectif
Verrouiller par un test que toute option de la ligne de commande a sa clé JSON, et documenter proprement le mode fichier : section « Fichier JSON » du README (exemples complets tri / `undo` / `clean`, tableau option CLI ↔ clé JSON) et mention de `--config` dans l'aide.

## 2. Périmètre
### Inclus
- Test de parité CLI → JSON (tri, `undo`, `clean`) qui échoue si une option n'a pas de clé.
- Test garantissant que chaque clé du tableau est réellement lue par le chargeur.
- README : section « Fichier JSON » restructurée (exemples + tableau), garde-fou test README ↔ clés.
- Aide `--help` : mention de `--config` vérifiée par test (texte ajusté si besoin).

### Hors périmètre
- Nouvelles clés ou nouveau comportement JSON ; moteur, `undo.rs`, `clean.rs`.
- Génération automatique du README depuis le code.
- Changement de la syntaxe des clés (noms existants conservés).

## 3. État existant
- Clés JSON actuelles = `KEYS` (21, dont `command`) et `JOURNAL_COMMAND_KEYS` (5) dans `config_file.rs`. Les id clap de `Cli` sont en snake_case identiques aux clés (`source`, `destination`, `dry_run`, `ignore_case`, `hide_unmatched`, `dashboard`, `name_only`, `content_only`, `flat`, `compress`, `keep_originals`, `report`, `verbose`, `quiet`, `format`, `exclude`, `journal`, `on_conflict`, `otherwise`), sauf `rule` et `rule_not` → clé `rules`.
- Arguments `Cli` non représentés par une clé, par nature : `help` (`-h`), `config` (pas d'imbrication), `completions` (n'exécute pas de tri), `positional` (ancienne syntaxe, déjà couverte par `source`/`destination`).
- `cli::command()` (public) expose `Cli::command()` ; `UndoCli`/`CleanCli` sont privés (arguments `journal`, `dry_run`, `format`, `quiet`).
- Le binaire n'a pas de crate lib : les tests d'intégration (`tests/*.rs`) ne peuvent pas appeler `cli::command()` → le test de parité doit être un **test unitaire in-crate**.
- Aide : `NOTES` (`cli.rs`) mentionne déjà `--config` (clés, `command`, `undo`/`clean`) ; l'argument `--config` a son doc-comment. Aucun test ne verrouille cette mention.
- README : §4 « Référence des options » (tableau CLI), §4.1 « Fichier de configuration (`--config`) » = un exemple de tri + 4 puces très denses ; lien d'ancre `#41-fichier-de-configuration---config` dans la ligne `--config` du tableau §4. Aucun exemple `clean`, aucun tableau CLI ↔ JSON.

## 4. Décisions d'architecture
- **Source de vérité du test** : une table `PARITY: [(cli_id, json_key, sample_json_value)]` dans le module `tests` de `config_file.rs`.
  - **Test 1 – couverture CLI** : pour chaque argument de `cli::command()` hors exemptions (`help`, `config`, `completions`, `positional`, listées avec leur raison), l'id doit figurer dans `PARITY` ; `rule`/`rule_not` pointent vers `rules`. Un nouvel argument CLI sans ligne ⇒ échec avec message explicite (« option --x sans clé JSON : ajouter la clé et une ligne dans PARITY »).
  - **Test 2 – clé réellement lue** : pour chaque ligne, le JSON `{ "<clé>": <échantillon> }` doit produire des `RawOptions` différents du défaut (comparaison via `Debug`) — attrape une clé listée dans `KEYS` mais jamais lue.
  - **Test 3 – pas de clé orpheline** : toute clé de `KEYS` (hors `command`) est dans `PARITY`.
  - **Test 4 – `undo` / `clean`** : les arguments de `UndoCli`/`CleanCli` (hors `help`, `journal` positionnel mappé sur la clé `journal`) sont tous dans `JOURNAL_COMMAND_KEYS`. Requiert deux accesseurs `#[cfg(test)] pub fn undo_command()` / `clean_command()` dans `cli.rs` (pas de code mort hors test).
- **Garde-fou README** (test unitaire via `include_str!("../README.md")`) : la section §4.1 contient chaque clé de `PARITY` entre accents graves. Évite que la doc diverge des clés.
- **Aide** : test d'intégration `--help` → stdout contient `--config`, `command` et `undo`. Ajuster `NOTES`/doc-comment de `--config` uniquement si le test ou la relecture montre une mention incomplète (ex. citer `clean`).
- **README** : retitrer §4.1 « Fichier JSON (`--config`) » (ancre `#41-fichier-json---config`, lien du tableau §4 mis à jour). Structure : principe → exemple de tri **complet** (toutes les familles de clés) → `undo` → `clean` → tableau CLI ↔ JSON (option, clé, type/valeurs, remarque) → règles de validation (refus, code 2, chemins relatifs). Le texte actuel est repris, pas réécrit sur le fond.
- Aucune nouvelle dépendance.

## 5. Plan de travail
1. `cli.rs` : accesseurs `#[cfg(test)]` `undo_command()` / `clean_command()`.
2. `config_file.rs` (module `tests`) : table `PARITY`, tests 1 à 4, test README.
3. `README.md` : restructurer §4.1 (exemples complets tri/undo/clean, tableau CLI ↔ JSON), mettre à jour l'ancre dans le tableau §4.
4. Test d'intégration de l'aide ; ajuster le texte d'aide si nécessaire.
5. Vérifier que le test de parité échoue réellement : ajouter temporairement un argument factice ou retirer une ligne de `PARITY`, constater l'échec, annuler (sans commit).
6. `./scripts/check.sh` jusqu'au vert.

## 6. Fichiers probablement modifiés
- `src/config_file.rs` (tests uniquement)
- `src/cli.rs` (accesseurs `#[cfg(test)]`, éventuel ajustement de l'aide)
- `tests/config.rs` (test de l'aide)
- `README.md`

## 7. Tests attendus
- Parité CLI → JSON (test 1) : échoue si une option CLI n'a pas de ligne `PARITY`.
- Clé lue (test 2) : chaque échantillon modifie les `RawOptions`.
- Pas d'orphelin (test 3) ; parité `undo`/`clean` (test 4).
- README ↔ clés : chaque clé documentée dans §4.1.
- `--help` mentionne `--config`, `command`, `undo`.
- Preuve d'échec (étape 5) réalisée une fois manuellement.
- Non-régression : toutes les suites existantes vertes.

## 8. Risques et mitigations
- **Test trop couplé aux id clap** (renommage d'un champ) → message d'erreur explicite ; table unique à mettre à jour, volontairement.
- **Clé lue mais sans effet observable** (échantillon égal au défaut) → choisir des échantillons non défaut, vérifiés par test 2.
- **Test README fragile** (formatage) → ne vérifier que la présence de `` `clé` `` dans la section ; ne pas figer la mise en forme.
- **Accesseurs de test** → `#[cfg(test)]` pour éviter `dead_code` en build normal.
- **Ancre README modifiée** → mettre à jour le seul lien interne connu (tableau §4) et chercher d'autres occurrences avant de conclure.

## 9. Stop criteria
- Une option CLI sans équivalent JSON légitime (au-delà des 4 exemptions) → s'arrêter et rapporter plutôt que d'ajouter une clé non demandée.
- Besoin de modifier le comportement du chargeur, `undo.rs`, `clean.rs` ou d'ajouter une dépendance → s'arrêter et rapporter.
- `./scripts/check.sh` doit passer avant tout commit.
