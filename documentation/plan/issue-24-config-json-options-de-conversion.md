# Implementation plan — `--config` : options de conversion

**Issue**: https://github.com/herveDarritchon/sort-files/issues/24 (bloquée par #22, fusionné ; #23 fusionné aussi : `bool_field` existe)
**ADR**: aucun
**Modules impactés**: `src/cli.rs` (`build_config`), `src/config_file.rs`, `tests/config.rs`, `README.md` §4.1

## 1. Objectif
Le JSON `--config` accepte `compress` et `keep_originals` (booléens), avec les mêmes effets et validations que `--compress` et `--keep-originals`. `keep_originals` sans `compress` est refusé.

## 2. Périmètre
### Inclus
- 2 nouvelles clés racine dans le chargeur.
- Refus de `keep_originals` sans `compress`, centralisé dans `build_config`.
- Tests unitaires + intégration ; doc README §4.1.

### Hors périmètre
- Autres clés (`on_conflict`, `format`, `journal`, `report`, verbosité…) : restent « clé inconnue ».
- Moteur de conversion, `Config`, détection `cwebp`/`ffmpeg` (déjà faite dans `main.rs:55`, indépendante de la source des options).

## 3. État existant
- `config_file.rs` : `KEYS` (10 clés), `bool_field` générique réutilisable, `parse` remplit `RawOptions`.
- `RawOptions` (`cli.rs:390`) porte déjà `compress` et `keep_originals`.
- **Écart clé** (même cas que name_only/content_only en #23) : en CLI, `keep_originals` exige `compress` via clap (`#[arg(requires = "compress")]`, `cli.rs:130`). `build_config` ne vérifie rien → un JSON `{"keep_originals":true}` serait accepté à tort.
- Test CLI existant : `tests/keep_originals.rs:56` (`keep_originals_requires_compress`, code 2, rien déplacé).
- Message CLI = message auto-généré par clap (anglais, avec usage) : non reproductible tel quel côté JSON.

## 4. Décisions d'architecture
- **Validation partagée dans `build_config`** : ajouter `if raw.keep_originals && !raw.compress → Err("--keep-originals nécessite --compress.")`. Source de vérité unique ; chemin CLI inchangé (clap intercepte avant, message clap conservé).
- **Écart assumé avec l'issue** : « même message qu'en CLI » est interprété comme *même règle, même code de sortie (2), message français partagé* — le texte clap n'est pas reproductible. À confirmer à la relecture.
- Réutiliser `bool_field` ; ajouter `compress`, `keep_originals` à `KEYS` (12 clés). Pas de nouvelle dépendance.

## 5. Plan de travail
1. `build_config` : ajout de la vérification + test unitaire (les tests existants ligne ~769 doivent rester verts).
2. `config_file.rs` : étendre `KEYS`, parser les 2 booléens.
3. Tests unitaires `config_file` (voir §7) ; corriger le test existant `config_file.rs:196` qui utilise `compress` comme exemple de clé inconnue (choisir une autre clé, ex. `on_conflict`).
4. Tests d'intégration `tests/config.rs`.
5. README §4.1 : documenter les 2 clés, mettre à jour la liste des clés prises en charge.
6. `./scripts/check.sh` jusqu'au vert.

## 6. Fichiers probablement modifiés
- `src/cli.rs` (`build_config` + test)
- `src/config_file.rs`
- `tests/config.rs`
- `README.md` (§4.1)

## 7. Tests attendus
Unitaires (`config_file`) : valeurs par défaut `false` ; parsing `compress`/`keep_originals` ; booléen mal typé (`"compress":"oui"`) → message « doit être un booléen ».
Unitaire (`cli::build_config`) : `keep_originals` sans `compress` → erreur ; avec → OK.

Intégration (`tests/config.rs`) :
- `keep_originals` sans `compress` → code 2, message sur stderr, rien déplacé (toujours exécuté, sans outil).
- `compress` sans outils (PATH vidé, calqué sur `tests/compress.rs::compress_without_tools_exits_2`) → code 2, « --compress nécessite » : prouve que la clé est transmise.
- Scénarios de conversion réels (`compress`, `compress`+`keep_originals` : `.webp` créé, original conservé) : ignorés sans `cwebp`/`ffmpeg` (même garde que `tests/compress.rs`/`keep_originals.rs`), résultat comparé à la CLI équivalente.
- Non-régression : suites existantes vertes.

## 8. Risques et mitigations
- **Acceptation silencieuse de `keep_originals` seul** → vérification centralisée + test dédié.
- **Message différent de la CLI** → documenté (§4), à valider par l'auteur.
- **Test inconnu-clé cassé** (`compress` n'est plus inconnue) → corrigé étape 3.
- **Outils absents en CI/local** → scénarios réels `SKIP`, scénarios sans outil toujours exécutés.

## 9. Stop criteria
- Un message CLI existant change ou un test existant casse → corriger avant de poursuivre.
- Besoin de toucher `Config`, le moteur ou ajouter une dépendance → s'arrêter et rapporter.
- `./scripts/check.sh` doit passer avant tout commit.
