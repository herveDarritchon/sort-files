# Plan d'implémentation — Verbosité et sorties : `-v`/`--quiet`, stdout/stderr, `--format json`
**Issue** : https://github.com/herveDarritchon/sort-files/issues/2 (bloquée par #1, livrée)
**ADR** : aucun
**Modules impactés** : `src/cli.rs`, `src/engine.rs`, `src/ui/mod.rs`, nouveau `src/output.rs`, `tests/cli.rs`, `README.md` (§4, §8, §9)

## 1. Objectif
Contrôle du niveau de détail (`-v`/`-vv`, `--quiet`), séparation stricte stdout (actions) / stderr (conflits, erreurs), et `--format json` (une ligne JSON par action) exploitable par script.

## 2. Périmètre
### Inclus
- `-v` / `-vv` (compteur) : `-v` ajoute la règle appliquée ; `-vv` ajoute les détails de décision supplémentaires (règle + motif/portée, cause d'un non-classé), sans casser le format par défaut (suffixe ajouté, préfixes `[DEPLACE]` etc. inchangés).
- `--quiet` (long uniquement, **décision utilisateur** : `-q` reste `--hide-unmatched`) : seulement bilan + erreurs/conflits.
- `--format <text|json>` (défaut `text`) : en json, stdout = une ligne JSON par action {déplacé, converti, simulé, non classé} avec `source`, `cible`, `regle`, `resultat` ; aucun bilan texte sur stdout (**décision utilisateur**) ; conflits/erreurs en texte sur stderr.
- Aucune erreur/conflit sur stdout : corriger `print_details` (mode dashboard, `engine.rs:658`) qui écrit conflits/erreurs sur stdout ; vérifier les autres sites (`engine.rs:636` « Rapport écrit » reste stdout = info).
- README : niveaux de verbosité, `--format json`, schéma des lignes, rappel stdout/stderr.

### Hors périmètre
- Renommer/changer `-q` ; JSON pour le bilan ou pour stderr ; refonte du dashboard TUI/plain ; `--report` (inchangé) ; tickets #3 à #6.

## 3. État existant
- `Config` (`cli.rs`) : `hide_unmatched` (`-q`), `dashboard` (`-p`). Pas de verbosité ni de format.
- Sorties actions via `println!` éparpillés dans `engine.rs` : `[NON CLASSE]` (294), `[DRY-RUN]` (362), `[CONVERTI]` (463), `[DEPLACE]` (499), tous gardés par `!dashboard`.
- Diagnostics : `diagnostic()` (212) → `eprint!` hors dashboard (OK stderr) ; en dashboard stockés puis imprimés sur **stdout** par `print_details` (viol du critère).
- Bilan `println!` (618) + `ui::print_text_summary` (stdout) ; erreurs d'inventaire `eprintln!` (OK).
- `classify()` (260) retourne seulement le dossier cible : la règle gagnante n'est **pas** remontée → à ajouter pour `-v`/json (`ResolvedRule.pattern`, `Kind`, index).
- Codes de sortie inchangés (0 / 1 / 2).

## 4. Décisions d'architecture
- Nouveau module `src/output.rs` : `enum Format {Text, Json}`, `struct Verbosity` (quiet/normal/v/vv), `enum Action {Moved, Converted, DryRun, Unmatched}`, struct `Event {action, source, target: Option, rule: Option<RuleInfo>, outcome}` et `fn emit(&Event)` centralisant le rendu texte/JSON. Les `println!` d'actions du moteur sont remplacés par `emit` → un seul point stdout, un seul point stderr (`diag`).
- `classify()` renvoie `Option<(PathBuf, RuleRef)>` (règle gagnante : motif, kind, ou « otherwise »). Faible impact, testable unitairement.
- JSON via `serde_json` (déjà en dépendance) : `serde_json::to_string(&json!({...}))` une ligne/action ; clés en français cohérentes avec `report.rs` (`source`, `cible`, `regle`, `resultat`, + `action`).
- Interactions : `--format json` implique pas de progression ni de bilan texte ; `--format json` + `--dashboard` → erreur d'argument (code 2, clap `conflicts_with`). `--quiet` + `-v` → conflit clap. `--quiet` masque `[NON CLASSE]`/`[DEPLACE]`/`[DRY-RUN]`/`[CONVERTI]` (comme `hide_unmatched` pour les non classés) ; bilan et diagnostics conservés.
- Mode dashboard : détails conflits/erreurs déplacés sur stderr (le bilan reste stdout).
- Réutilisation : `Diag` (Display existant), `report.rs` comme modèle de clés JSON.

## 5. Plan de travail
1. `cli.rs` : ajouter `-v/--verbose` (`ArgAction::Count`), `--quiet`, `--format` (`ValueEnum`) ; champs `Config.verbose: u8`, `quiet`, `format` ; conflits clap ; tests de parsing (`quiet`/`-v` incompatibles, `-vv` = 2, format invalide → erreur, json + dashboard → erreur).
2. `output.rs` : types + `emit` texte (formats existants + suffixe `règle : …` si `-v`, détails si `-vv`) et JSON ; tests unitaires (sérialisation, une ligne valide, échappement des chemins).
3. `engine.rs` : `classify` remonte la règle ; remplacer les 4 `println!` d'actions par `emit` ; `diagnostic()` passe par le point stderr commun ; `print_details` → stderr.
4. `engine::run` : en `--quiet` et en json, supprimer le texte d'actions et (json) le bilan texte / `print_text_summary` ; garder bilan en `--quiet`. Garder « Rapport écrit » sur stdout sauf json (→ stderr pour ne pas polluer le flux JSON).
5. Tests d'intégration (`tests/cli.rs`, harnais #1) : défaut inchangé (non-régression) ; `--quiet` (stdout = bilan seul, erreurs sur stderr) ; `-v` (règle appliquée, préfixes intacts) ; `-vv` ; `--format json` (chaque ligne stdout parse via `serde_json`, champs source/cible/regle/resultat, dry-run/conflit/non classé) ; conflit : stdout sans erreur, stderr non vide ; dashboard avec conflit : stdout sans `DETAILS DES ERREURS`.
6. README : §4 (nouvelles options), §8 (nouvelle section « Niveaux de verbosité et `--format json` » + exemple `jq`), §9 si précision exit code ; mise à jour des NOTES/`--help`.
7. `./scripts/check.sh` (build, test, fmt, clippy -D warnings) puis commit.

## 6. Fichiers probablement modifiés
`src/cli.rs`, `src/engine.rs`, `src/output.rs` (nouveau), `src/main.rs` (`mod output`), `src/ui/mod.rs` (si bilan à masquer), `tests/cli.rs` (+ éventuel `tests/output.rs`), `README.md`.

## 7. Tests attendus
- Unitaires : parsing clap, rendu `emit` texte/JSON, `classify` rend la bonne règle (Yes/Not/otherwise).
- Intégration : un test par critère d'acceptation (5), plus non-régression de la sortie par défaut et du code de sortie.
- `./scripts/check.sh` vert ; scénarios `--compress` skippés sans `cwebp`/`ffmpeg` (acceptable).

## 8. Risques et mitigations
- **Collision `-q`** : traitée (long seul) ; documenter la différence `--quiet` vs `--hide-unmatched` dans l'aide et le README.
- **Tests existants figés sur le texte actuel** : `-v` n'ajoute qu'un suffixe ; vérifier `tests/cli.rs` avant refactor des `println!`.
- **Mode dashboard / TUI** écrit aussi sur stdout (écran) : `--format json` exclu avec `--dashboard` pour ne pas mélanger.
- **Chemins non UTF-8** dans le JSON : `display()` lossy, cohérent avec `report.rs` ; le documenter.
- **Ordre stdout/stderr entrelacé** non garanti entre flux : sans impact fonctionnel, mentionné au README.
- **`-vv` flou** (détails non spécifiés par le ticket) : limiter à règle + motif/portée (`--name-only`/`--content-only`), ne pas inventer plus.

## 9. Critères d'arrêt
- Un test existant dépend d'un format d'action qu'on ne peut pas conserver → s'arrêter, valider avec le propriétaire.
- Impossible de remonter la règle gagnante sans refonte du moteur → signaler.
- Critères de l'issue satisfaits + `./scripts/check.sh` vert.

## Vérification de bout en bout
`cargo run -- -s <tmp> -d <dest> -r mot Dossier -n --format json | jq .` (une ligne valide/action) ; idem `-v`, `-vv`, `--quiet` ; provoquer un conflit et `2>/dev/null` → stdout sans erreur ; `./scripts/check.sh`.
