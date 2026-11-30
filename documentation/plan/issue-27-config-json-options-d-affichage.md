# Implementation plan — `--config` : options d'affichage

**Issue**: https://github.com/herveDarritchon/sort-files/issues/27 (bloquée par #22, fusionné ; #23 à #26 fusionnés : `config_file.rs` à jour sur `main`)
**ADR**: aucun
**Modules impactés**: `src/cli.rs` (`build_config`), `src/config_file.rs`, `tests/config.rs`, `README.md` §4.1

## 1. Objectif
Le JSON `--config` accepte `verbose` (entier = niveaux), `quiet`, `hide_unmatched`, `dashboard` (booléens) et `format` (`text` | `json`), avec le même effet que `-v/-vv`, `--quiet`, `-q/--hide-unmatched`, `-p/--dashboard`, `--format`. Les incompatibilités CLI sont conservées avec les mêmes messages.

## 2. Périmètre
### Inclus
- 5 nouvelles clés racine dans le chargeur.
- Refus de `verbose` > 0 avec `quiet` (règle partagée dans `build_config`).
- Refus de `format: "json"` avec `dashboard` (déjà dans `build_config`, message inchangé).
- Tests unitaires + intégration ; doc README §4.1.

### Hors périmètre
- Moteur, UI (`src/ui/*`), `Config`, format des sorties.
- Positionnel (`positional`) : jamais dans le JSON.
- Nouvelle clé hors liste de l'issue.

## 3. État existant
- `RawOptions` (`cli.rs:390`) porte déjà `verbose: u8`, `quiet`, `hide_unmatched`, `dashboard`, `format: Format` (`Default` = `Text`).
- `Format` (`cli.rs:257`) : `Text` / `Json`, dérive `clap::ValueEnum`.
- `build_config` refuse déjà `format == Json && dashboard` (« --format json est incompatible avec --dashboard. », `cli.rs:450`) → rien à ajouter pour ce cas.
- **Écart clé** : `verbose`/`quiet` sont exclusifs en CLI via clap (`#[arg(short='v', conflicts_with="quiet")]`, `cli.rs:136`). `build_config` ne vérifie rien → un JSON `{"verbose":1,"quiet":true}` serait accepté à tort (même cas que #23/#24).
- **Piège de nommage** : `-q` en CLI = `--hide-unmatched` ; `--quiet` (sans forme courte) = bilan seul. Le JSON utilise les noms longs : `hide_unmatched` et `quiet`, deux options distinctes.
- `verbose` CLI = compteur `u8` (`-v`, `-vv`, ou plus). Aucun plafond dans `build_config`.
- `config_file.rs` : `bool_field` réutilisable ; pattern `match` sur chaîne pour `on_conflict`/`type`. **Plus aucune clé `RawOptions` restante après #27** : les tests « clé inconnue » (`config_file.rs::errors`, `tests/config.rs::config_errors_are_clear`, qui utilisent `format`) doivent passer à une clé inventée (ex. `couleur`).
- Tests de référence : `tests/output.rs` (`json_lines`, `json_with_dashboard_is_refused`, `dashboard_details_go_to_stderr`, `quiet_*`, `verbose_*`), `tests/config.rs` (`json_for`, `run_config`).

## 4. Décisions d'architecture
- **Validation partagée dans `build_config`** : ajouter `raw.verbose > 0 && raw.quiet` → `Err("--verbose et --quiet sont incompatibles.")`, avant le calcul de `mode`. Source de vérité unique ; chemin CLI inchangé (clap intercepte avant, message clap conservé).
- **Écart assumé avec l'issue** : « mêmes messages » = même règle, même code de sortie (2), message français partagé pour verbose/quiet (le texte clap n'est pas reproductible, cf. #24). `format json` + `dashboard` : message strictement identique (même code).
- **`verbose`** : entier JSON ≥ 0 et ≤ 255 (`u8`). Refus des négatifs, flottants, booléens, chaînes : `« verbose » doit être un entier entre 0 et 255.` Pas de plafond fonctionnel inventé (comme la CLI).
- **`format`** : match explicite `text` / `json` (casse respectée), erreur `« format » invalide « x » (attendu : text ou json).`, cohérent avec `on_conflict`.
- Booléens via `bool_field` existant. Pas de nouvelle dépendance.

## 5. Plan de travail
1. `build_config` : conflit `verbose`/`quiet` + test unitaire (tests existants à `cli.rs` ~726+ doivent rester verts).
2. `config_file.rs` : `KEYS` +5 (20 clés), helper de lecture `verbose` (u8), parsing `format`, booléens via `bool_field`.
3. Remplacer la clé « inconnue » `format` par `couleur` dans les 2 tests existants.
4. Tests unitaires `config_file`.
5. Tests d'intégration `tests/config.rs`.
6. README §4.1 : documenter les 5 clés, supprimer « les autres options ne sont pas encore disponibles » ; corriger la liste des options équivalentes (`-v`, `--quiet`, `-q`, `-p`, `--format`).
7. `./scripts/check.sh` jusqu'au vert.

## 6. Fichiers probablement modifiés
- `src/cli.rs` (`build_config` + test)
- `src/config_file.rs`
- `tests/config.rs`
- `README.md` (§4.1)

## 7. Tests attendus
Unitaires (`config_file`) : défauts (`verbose` 0, booléens `false`, `format` Text) ; valeurs transmises ; `verbose` : `-1`, `1.5`, `256`, `"1"`, `true` → erreur précise ; booléen mal typé pour `quiet`, `hide_unmatched`, `dashboard` ; `format` : `"yaml"`/`"JSON"`/`3` → erreurs.
Unitaire (`cli::build_config`) : `verbose>0`+`quiet` → erreur ; `verbose` seul / `quiet` seul → OK.

Intégration (`tests/config.rs`, binaire réel, sorties comparées à la CLI équivalente) :
- `format: "json"` : stdout = lignes JSON valides, une par action (cf. `tests/output.rs::json_emits_one_valid_line_per_action`).
- `quiet: true` : stdout limité au bilan.
- `verbose: 1` puis `2` : détails de règle (`-v`) puis de portée (`-vv`) présents, identiques à la CLI.
- `hide_unmatched: true` : fichier non classé non listé.
- `dashboard: true` : détails sur stderr comme `dashboard_details_go_to_stderr`.
- `verbose: 1` + `quiet: true` → code 2, message d'incompatibilité, rien déplacé.
- `format: "json"` + `dashboard: true` → code 2, message CLI identique, rien déplacé.
- `format` inconnu → code 2, valeurs permises listées.
- Non-régression : suites existantes vertes.

## 8. Risques et mitigations
- **Confusion `-q`/`quiet`** → noms longs explicites dans le README et les tests ; un test dédié `hide_unmatched` distinct de `quiet`.
- **Conflit silencieux verbose/quiet** → vérification centralisée dans `build_config` + test dédié.
- **Débordement `u8`** → conversion contrôlée (`u8::try_from`), erreur claire plutôt que troncature.
- **Dashboard en CI (non-TTY)** → s'aligner sur `tests/output.rs::dashboard_details_go_to_stderr` qui s'exécute déjà sans terminal.
- **Plus de clé « inconnue » naturelle** → clé inventée dans les tests, documenté.

## 9. Stop criteria
- Un message CLI existant change ou un test existant casse → corriger avant de poursuivre.
- Besoin de toucher `Config`, le moteur, l'UI ou ajouter une dépendance → s'arrêter et rapporter.
- `./scripts/check.sh` doit passer avant tout commit.
