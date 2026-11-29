# Plan d'implémentation — `--literal` et guide de migration regexp
**Issue** : https://github.com/herveDarritchon/sort-files/issues/3 (bloquée par #1, livrée)
**ADR** : aucun
**Modules impactés** : `src/cli.rs`, `src/main.rs`, `tests/cli.rs`, `README.md` (§4, §5)

## 1. Objectif
Permettre de relancer des règles littérales (ancien comportement sous-chaîne) via `--literal` : les motifs sont échappés automatiquement, `.` `+` `(` etc. sont des caractères ordinaires. Ajouter au README un guide de migration avec tableau « avant / après ».

## 2. Périmètre
### Inclus
- Option `--literal` (booléenne, globale à toutes les règles `--rule` / `--rule-not`).
- Sans `--literal` : comportement regexp strictement inchangé.
- README : option dans §4, guide de migration (tableau avant/après) dans §5 « Expressions régulières ».
- Test d'intégration : même classement qu'avec l'ancien comportement littéral.

### Hors périmètre
- Règle par règle (`--literal` ne se mélange pas avec regexp dans une même ligne de commande) ; option courte `-l` ; variable d'environnement/config ; autres tickets (#4–#6).

## 3. État existant
- `cli.rs:213-221` : validation `regex::bytes::Regex::new(&r.pattern)` sur le motif brut (échoue sur `(`, `[`…).
- `main.rs:91-100` : construction de `ResolvedRule.re` via `RegexBuilder::new(&r.pattern).case_insensitive(..)` ; `ResolvedRule.pattern` conservé brut (affiché par `-v`, JSON `regle.motif`, rapport).
- `matcher.rs` : consomme uniquement `&Regex` → aucun changement.
- README §5 : encart « Changement incompatible » + mémo regexp ; pas de tableau avant/après. Tests d'intégration : harnais `tests/common/mod.rs` (`sandbox()`, `file()`, `run()`), cas existants dans `tests/cli.rs` (ex. `anchored_regex_matches_only_exact_names`, `invalid_regex_exits_2_and_moves_nothing`).

## 4. Décisions d'architecture
- Échappement via `regex::escape(&pattern)` (déjà dans la dépendance `regex`) appliqué **avant** compilation ; pas de nouveau moteur de matching.
- Le motif **affiché** (`-v`, JSON, rapport) reste le texte saisi par l'utilisateur (non échappé) : un seul point de vérité `ResolvedRule.pattern` ; l'échappement n'intervient qu'à la construction de `re`.
- `Config.literal: bool` ajouté ; helper unique (ex. `fn compile(pattern, literal, ignore_case) -> Result<Regex>`) réutilisé par la validation de `cli.rs` et la construction de `main.rs` pour éviter la duplication/divergence (DRY).
- Avec `--literal`, un motif ne peut plus être invalide → la validation d'expression ne produit jamais d'erreur dans ce mode ; `-i` reste combinable (`case_insensitive`).
- Nom de l'option : `--literal` (imposé par l'issue), sans alias court (`-l` non réservé).

## 5. Plan de travail
1. `cli.rs` : ajouter `--literal` (aide : « Traiter les motifs comme du texte littéral, sans regexp ») ; champ `Config.literal` ; extraire le helper de compilation (escape conditionnel + `RegexBuilder`) ; l'utiliser dans la validation.
2. `main.rs` : remplacer la construction inline de `re` par le helper ; passer `cfg.literal`.
3. Tests unitaires `cli.rs` : parsing `--literal` ; motif invalide en regexp (`(`) accepté avec `--literal` ; helper : `a.c` littéral ne matche pas `abc`.
4. Tests d'intégration `tests/cli.rs` :
   - `literal_treats_metacharacters_as_plain_chars` : fichiers `a.pdf`, `abc`, `v1+2`, `f(1)` ; règles `--literal -r '.pdf' …`, `-r '1+2' …`, `-r '(1)' …`, `--rule-not` avec `.` ; vérifier le classement attendu (ancien comportement sous-chaîne).
   - `literal_matches_same_classification_as_before_regex_switch` : jeu de fichiers/règles représentatif (positives, négatives, `--otherwise`, contenu texte, `-i`, dossier parent) dont le résultat attendu est figé en dur comme l'ancien classement sous-chaîne ; exécuté avec `--literal`.
   - `without_literal_regex_behavior_unchanged` : même motif `.pdf` sans `--literal` matche `abc.pdf` ET `xpdf` (le `.` est joker) ; `(` seul sans `--literal` → code 2 (déjà couvert par `invalid_regex_exits_2…`, vérifier non-régression) ; `(` avec `--literal` → code 0.
5. README :
   - §4 : ligne `--literal` dans le tableau des options.
   - §5 : sous-section « Migrer d'anciennes règles littérales » : 2 voies (`--literal` immédiat, ou réécrire en regexp) + tableau avant/après (ex. `.pdf` → `\.pdf$`, `a+b` → `a\+b`, `(v2)` → `\(v2\)`, `[draft]` → `\[draft\]`, `1.0` → `1\.0`, `a|b` → `a\|b`, `$HOME` → `\$HOME`, `facture` → `facture` inchangé) ; mention de la combinaison avec `-i`, `--name-only`/`--content-only` ; adapter l'encart « Changement incompatible » pour renvoyer vers `--literal`. Mettre à jour le Sommaire si un ancre est ajoutée.
6. `./scripts/check.sh` (build, test, fmt, clippy -D warnings) puis commit (message conventionnel, `(#3)`).

## 6. Fichiers probablement modifiés
`src/cli.rs`, `src/main.rs`, `tests/cli.rs`, `README.md`.

## 7. Tests attendus
- Unitaires : parsing, helper de compilation (littéral vs regexp, `-i`).
- Intégration : un test par critère d'acceptation (littéral sur toutes règles, regexp inchangée, classement identique à l'ancien) ; critère README vérifié par relecture (tableau présent).
- `./scripts/check.sh` vert ; scénarios `--compress` skippés sans `cwebp`/`ffmpeg` (acceptable).

## 8. Risques et mitigations
- **Divergence entre validation et construction** de la regexp → helper unique.
- **Affichage du motif** : afficher le brut (cohérent avec la saisie) ; documenter que `-v`/JSON montrent le motif saisi, pas l'échappé.
- **Règle d'un dossier parent** : `--literal` s'applique aussi à la correspondance par nom de dossier (même `Regex`) → couvert par le test de classement.
- **Tableau du guide erroné** : valider chaque ligne « après » par un test (ou exemple exécuté à la main) pour éviter une doc fausse.
- **Echappement des caractères Unicode/espaces** : `regex::escape` gère les métacaractères ; tester un motif avec espace et accent.

## 9. Critères d'arrêt
- Un test existant dépend d'une validation regexp qu'on ne peut conserver sans `--literal` → s'arrêter, valider avec le propriétaire.
- `--literal` demandé par règle plutôt que global → clarifier avant de coder.
- Critères de l'issue satisfaits + `./scripts/check.sh` vert.

## Vérification de bout en bout
`cargo run -- -s <tmp> -d <dest> -n --literal -r '.pdf' Docs -r '(v2)' V2` (dry-run, motifs littéraux acceptés) ; même ligne sans `--literal` → `(v2)` valide mais regexp, `(` seul → code 2 ; `./scripts/check.sh`.
