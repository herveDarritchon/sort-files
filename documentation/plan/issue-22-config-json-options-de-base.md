# Implementation plan — `--config` : lancer un tri depuis un fichier JSON (options de base)

**Issue**: https://github.com/herveDarritchon/sort-files/issues/22 (bloquée par #21, déjà fusionné : `RawOptions` / `build_config` existent dans `src/cli.rs`)
**ADR**: aucun
**Modules impactés**: `src/cli.rs`, nouveau `src/config_file.rs`, `src/main.rs` (déclaration du module), `tests/config.rs` (nouveau)

## 1. Objectif
`sort-files --config fichier.json` charge `source`, `destination`, `rules`, `otherwise`, `dry_run` depuis un JSON, les convertit en `RawOptions`, puis passe par `build_config` (mêmes validations que la CLI). `--config` est exclusif : toute autre option/argument est refusé. Erreurs claires en français, code de sortie non nul.

## 2. Périmètre
### Inclus
- Option clap `--config FICHIER`.
- Chargeur JSON → `RawOptions` avec validation stricte (clé inconnue, mauvais type, JSON invalide, fichier introuvable).
- Règles ordonnées (tableau JSON), y compris règles d'exclusion (`rule-not`).
- Exclusivité de `--config` avec toute autre option ou argument positionnel.
- Tests unitaires du chargeur + test d'intégration de bout en bout (bac à sable).
- Mention de `--config` dans l'aide (`NOTES`).

### Hors périmètre
- Autres clés (`ignore_case`, `flat`, `exclude`, `on_conflict`, `compress`, `format`, `journal`, `report`, verbosité…) : une clé connue de la CLI mais non prise en charge ici est traitée comme **clé inconnue** (à étendre dans les tickets suivants).
- Résolution des chemins relatifs par rapport au fichier JSON (l'issue impose le dossier courant).
- `undo` / `clean`, génération de schéma JSON, TOML/YAML.

## 3. État existant
- `cli.rs:315` `parse_from` : clap → `RawOptions` → `build_config` → erreur `String` convertie en `clap::Error` (`ErrorKind::ValueValidation`). `main.rs:44` appelle `parse_from` et fait `e.exit()` (code 2).
- `RawOptions` (`cli.rs:362`) neutre, `build_config` (`cli.rs:387`) porte déjà toutes les validations (regex, source requise, règle ou otherwise requis…).
- `serde_json` déjà en dépendance (utilisé dans `journal.rs` avec `Value`) ; pas de `serde` derive.
- `text()` (`cli.rs:61`) : validation « non vide, mono-ligne » des valeurs CLI.
- Tests d'intégration : `tests/common/mod.rs` (`sandbox()`, `run`, `run_in`, `src_tree`, `dest_tree`, `code`, `stderr`).

## 4. Décisions d'architecture
- **Parsing manuel via `serde_json::Value`** (pas de derive) : permet de produire des messages français précis (chemin de la clé, type attendu) et de détecter les clés inconnues sans dépendance supplémentaire.
- **Nouveau module `src/config_file.rs`** : `pub fn load(path: &str) -> Result<RawOptions, String>`. Messages préfixés par le chemin du fichier. Aucune dépendance à clap.
- **Format des règles** : `{"pattern": "...", "folder": "...", "type": "rule" | "rule-not"}` ; `type` facultatif (défaut `"rule"`). Les noms reprennent ceux de la CLI (`--rule`, `--rule-not`). Les valeurs `pattern`/`folder`/`otherwise`/`source`/`destination` suivent les mêmes contraintes que `text()` (non vide, pas de saut de ligne) → rendre `text` réutilisable (`pub(crate)`) plutôt que dupliquer.
- **Valeurs par défaut** : champs absents = défauts CLI (`dry_run=false`, `format=Text`, `on_conflict=Skip`, etc.) via un constructeur `RawOptions::default()` partagé avec les tests existants (`raw()` de `cli.rs`).
- **Exclusivité** : dans `parse_from`, juste après `try_get_matches_from_mut`, si `--config` est présent, parcourir `matches.ids()` et refuser tout id ≠ `config` dont `value_source` est `CommandLine` (les valeurs par défaut de `format`/`on_conflict` ne comptent pas ; `positional` et `completions` comptent). Erreur `cmd.error(ErrorKind::ValueValidation, "--config est exclusif : ne pas le combiner avec d'autres options (« --xxx » trouvée).")`. `--config` + `--completions` : refusé aussi.
- Le flux devient : `config` présent → `config_file::load` → `build_config` ; sinon chemin CLI actuel. Même mapping d'erreur (`String` → `clap::Error`), donc code de sortie 2 cohérent avec l'existant.
- Pas de `deny_unknown_fields` serde : la détection des clés inconnues est faite à la main (objet racine **et** objets de règles).

## 5. Plan de travail
1. Rendre `text` réutilisable ; ajouter `Default` pour `RawOptions` (et adapter le helper de tests `raw()` si pertinent).
2. Créer `src/config_file.rs` : lecture fichier (erreur « fichier introuvable / illisible »), `serde_json::from_str` (erreur « JSON invalide : … ligne/colonne »), racine = objet, clés autorisées `source|destination|rules|otherwise|dry_run`, typage (`string`, `bool`, tableau d'objets), règles ordonnées, `type` ∈ {`rule`, `rule-not`}, application de `text`-validation. Déclarer `mod config_file;` dans `main.rs`.
3. Ajouter `--config FICHIER` à `Cli` + exclusivité dans `parse_from` + branchement vers `config_file::load` → `build_config`.
4. Mettre à jour `NOTES`/aide (exemple JSON court, exclusivité, chemins relatifs au dossier courant).
5. Tests unitaires `config_file` (voir §7) puis `tests/config.rs` d'intégration.
6. `./scripts/check.sh` ; corriger jusqu'au vert.

## 6. Fichiers probablement modifiés
- `src/cli.rs` (option `--config`, exclusivité, `Default`, `text` visible, aide)
- `src/config_file.rs` (nouveau)
- `src/main.rs` (`mod config_file;`)
- `tests/config.rs` (nouveau)
- README/doc utilisateur si elle liste les options (à vérifier à l'implémentation)

## 7. Tests attendus
Unitaires (`config_file`) :
- JSON valide minimal (`source` + `otherwise`) et complet (5 clés) → `RawOptions` attendu.
- Ordre des règles conservé, mélange `rule` / `rule-not` (`type` omis = `rule`).
- JSON invalide ; racine non-objet ; clé inconnue (racine) ; clé inconnue (règle) ; type erroné (`dry_run` = "oui", `rules` non tableau, règle non objet, `pattern` manquant, `type` invalide) ; chaîne vide / multiligne ; fichier introuvable → messages français précis.
- Regex invalide dans une règle → message identique à la CLI (via `build_config`).

Intégration (`tests/config.rs`, binaire réel, bac à sable) :
- Tri réel via `--config` == tri par ligne de commande équivalente (comparaison `dest_tree`/`src_tree`).
- Ordre des règles respecté, incluant une règle `rule-not` placée avant une règle positive.
- `dry_run: true` → rien déplacé.
- Chemins relatifs résolus depuis le dossier courant (pas le dossier du JSON).
- Erreurs : JSON invalide, fichier absent, clé inconnue, mauvais type → code ≠ 0, message en français sur stderr.
- `--config f.json --flat`, `--config f.json -n`, `--config f.json SRC DEST`, `--config f.json --completions bash` → refusés, message explicite d'exclusivité, code ≠ 0.
- Non-régression : suites existantes (`tests/cli.rs`, etc.) inchangées et vertes.

## 8. Risques et mitigations
- **Faux positifs d'exclusivité** (valeurs par défaut de clap comptées comme options) → filtrer sur `ValueSource::CommandLine`, test dédié `--config` seul.
- **Divergence CLI/JSON** (validations dupliquées) → tout passe par `build_config` ; seul le typage JSON est propre au chargeur.
- **Choix des noms de clés des règles** (`pattern`/`folder`/`type`) non figés par l'issue → décision documentée ici ; à confirmer avant implémentation si le propriétaire préfère d'autres noms (ex. français).
- **Ordre du message d'erreur** quand plusieurs problèmes coexistent → ordre de validation du chargeur documenté et testé (JSON → clés → types → `build_config`).
- Scénarios `--compress` possiblement `SKIP` dans `check.sh` sans `cwebp`/`ffmpeg` (non concernés ici).

## 9. Stop criteria
- Un test existant échoue ou un message d'erreur CLI existant change → corriger avant de continuer.
- Besoin de modifier `Config`, le moteur ou `main.rs` au-delà de `mod config_file;` → hors périmètre, s'arrêter et rapporter.
- Besoin d'ajouter `serde` derive ou une nouvelle dépendance → s'arrêter et rapporter.
- `./scripts/check.sh` doit passer avant tout commit.
