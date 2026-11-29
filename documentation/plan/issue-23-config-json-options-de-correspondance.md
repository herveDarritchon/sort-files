# Implementation plan — `--config` : options de correspondance

**Issue**: https://github.com/herveDarritchon/sort-files/issues/23 (bloquée par #22, fusionné : `src/config_file.rs` existe)
**ADR**: aucun
**Modules impactés**: `src/config_file.rs`, `src/cli.rs` (`build_config`), `tests/config.rs`, `README.md` §4.1

## 1. Objectif
Le JSON `--config` accepte `ignore_case`, `name_only`, `content_only`, `flat` (booléens) et `exclude` (tableau de motifs regex), avec exactement les effets et validations des options CLI `--ignore-case`, `--name-only`, `--content-only`, `--flat`, `--exclude`.

## 2. Périmètre
### Inclus
- 5 nouvelles clés racine dans le chargeur.
- Refus de `name_only` + `content_only` (comme la CLI).
- Tests unitaires + intégration ; doc README §4.1.

### Hors périmètre
- Autres clés (`on_conflict`, `compress`, `format`, `journal`, `report`, verbosité…) : restent « clé inconnue ».
- `.sortignore` (déjà géré par le moteur), chemins relatifs au JSON, changement du moteur/`Config`.

## 3. État existant
- `config_file.rs` : `KEYS` (5 clés), `parse` construit `RawOptions { ..Default }`, `dry_run` lu via `as_bool` avec message « doit être un booléen ». Clé inconnue → `check_keys`.
- `RawOptions` (`cli.rs:390`) porte déjà `ignore_case`, `flat`, `name_only`, `content_only`, `exclude`.
- `build_config` valide déjà chaque motif `exclude` (message « Expression régulière d'exclusion invalide… »).
- **Écart clé** : en CLI, `name_only`/`content_only` sont exclusifs via clap (`#[arg(conflicts_with)]`, `cli.rs:118`). `build_config` ne vérifie rien : `(true, _) => Name` ferait gagner `name_only` silencieusement → un JSON avec les deux serait accepté à tort.
- `exclude` CLI : `value_parser = text` (non vide, mono-ligne) par motif.

## 4. Décisions d'architecture
- **Validation partagée dans `build_config`** : ajouter le refus `name_only && content_only` (« --name-only et --content-only sont incompatibles. ») avant le calcul de `mode`. Source de vérité unique ; chemin CLI inchangé (clap intercepte avant, message clap conservé). Évite de dupliquer la règle dans le chargeur.
- **Booléens** : factoriser un helper `bool_field(obj, key)` dans `config_file.rs` (même message que `dry_run`, généralisé : « « <clé> » doit être un booléen (true ou false). ») et le réutiliser pour `dry_run`. Le message `dry_run` existant doit rester identique.
- **`exclude`** : tableau de chaînes ; chaque élément validé par `text` (parité CLI), erreur indexée `« exclude[n] »` ; ordre conservé ; regex validée ensuite par `build_config`.
- Pas de nouvelle dépendance, pas de derive serde (cohérent avec #22).

## 5. Plan de travail
1. `build_config` : ajout du conflit `name_only`/`content_only` + test unitaire (adapter les tests existants lignes ~544-551 qui posent chaque flag séparément : doivent rester verts).
2. `config_file.rs` : étendre `KEYS` (10 clés), helper `bool_field`, parser les 4 booléens, parser `exclude` (tableau de `text`).
3. Tests unitaires `config_file` (voir §7).
4. Tests d'intégration `tests/config.rs`.
5. README §4.1 : documenter les 5 clés + exemple ; retirer ces clés des « non prises en charge » s'il y a une liste.
6. `./scripts/check.sh` jusqu'au vert.

## 6. Fichiers probablement modifiés
- `src/cli.rs` (`build_config` + test)
- `src/config_file.rs`
- `tests/config.rs`
- `README.md` (§4.1, éventuellement tableau des options)

## 7. Tests attendus
Unitaires (`config_file`) :
- Parsing des 5 clés → `RawOptions` attendu ; valeurs par défaut (absentes = `false`/vide).
- `exclude` : ordre conservé ; non-tableau, élément non-chaîne, élément vide/multiligne → messages précis.
- Booléen mal typé pour chacune des 4 clés (`"ignore_case":"oui"`).
Unitaire (`cli::build_config`) : `name_only`+`content_only` → erreur.

Intégration (`tests/config.rs`, binaire réel, comparaison avec la ligne de commande équivalente) :
- `ignore_case` : `FACTURE.txt` classé avec motif `facture` ; sans la clé, non classé.
- `name_only` : fichier dont seul le contenu matche → non classé ; `content_only` : fichier dont seul le nom matche → non classé.
- `name_only` + `content_only` → code ≠ 0, message d'incompatibilité sur stderr, rien déplacé.
- `flat` : sous-dossiers de la source non reproduits (`dest_tree` identique à `--flat`).
- `exclude` : fichiers/chemins correspondants intacts dans la source ; motif regex invalide → code ≠ 0, même message qu'en CLI.
- Non-régression : suites existantes vertes.

## 8. Risques et mitigations
- **Conflit silencieux** (name_only gagne) → vérification centralisée dans `build_config`, test dédié.
- **Message CLI modifié** → clap intercepte en amont ; test CLI existant sur le conflit inchangé.
- **Parité `exclude`** (`text` + regex) → réutilisation de `text` et de `build_config`.
- **Accès au contenu en test** : `content_only` requiert un fichier texte lisible → utiliser des `.txt` en bac à sable.

## 9. Stop criteria
- Un message d'erreur CLI existant change ou un test existant casse → corriger avant de poursuivre.
- Besoin de toucher `Config`, le moteur ou ajouter une dépendance → s'arrêter et rapporter.
- `./scripts/check.sh` doit passer avant tout commit.
