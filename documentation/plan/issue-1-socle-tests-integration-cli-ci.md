# Plan d'implémentation — Socle de tests d'intégration CLI et CI
**Issue** : https://github.com/herveDarritchon/sort-files/issues/1 (bloque #2 à #6)
**ADR** : aucun
**Modules impactés** : `Cargo.toml` (dev-dependencies), `tests/` (nouveau), `.github/workflows/ci.yml` (nouveau), `README.md` §13

## 1. Objectif
Jeu d'essai automatisé qui lance le **binaire** `sort-files` sur des arborescences temporaires et vérifie le résultat, plus une CI GitHub (build + tests + lints) sur push et PR.

## 2. Périmètre
### Inclus
- Harnais de tests d'intégration réutilisable (tmpdir, création d'arbre, exécution du binaire, snapshot de l'arbre résultant).
- Au moins 1 scénario bout en bout par fonctionnalité : tri par règles (`-r`, `--rule-not`, `--otherwise`), regexp (ancres, alternance, `-i`, regexp invalide → code 2), dossier qui entraîne ses fichiers (nom de dossier parent matché), `--dry-run`, `--flat`, `--compress`, fichiers cachés ignorés, suppression des dossiers vidés, conflits (cible existante → source intacte, code 1).
- Skip propre de `--compress` si `cwebp`/`ffmpeg` absents.
- Workflow GitHub Actions : `cargo build`, `cargo test`, `cargo fmt --check`, `cargo clippy -- -D warnings`.

### Hors périmètre
- Modification du code source de l'outil (sauf si un scénario révèle un bug : à signaler, pas à corriger ici).
- Fonctions des tickets #2 à #6.
- Release / packaging / matrice multi-OS (Linux seul suffit au critère).

## 3. État existant
- Crate binaire seule (`src/main.rs`, pas de `lib.rs`), édition 2024, Rust ≥ 1.88. Deps : clap, ratatui, regex, serde_json, clap_complete.
- Tests unitaires `#[cfg(test)]` dans engine, matcher, cli, convert, paths, report, scan, ui. Pas de dossier `tests/`, pas de `.github/`.
- Codes de sortie : 0 ok, 1 conflit/erreur, 2 arguments/source/destination invalides ou outil `--compress` manquant (README §9).
- `main.rs` : `--compress` hors dry-run appelle `convert::check_tools()` → code 2 si outil absent. `convert::has_tool` lance `cwebp -version` / `ffmpeg -version`.
- Sortie par défaut = TUI ratatui avec repli texte (`ui/plain.rs`) : à vérifier que les runs de test sans TTY retombent bien en mode texte (sinon passer `-q`/`-p` ou ajuster).
- Destinations relatives résolues depuis `--destination` puis cwd ; `SOURCE` et destinations ne doivent pas être imbriquées.

## 4. Décisions d'architecture
- Tests dans `tests/` (intégration Cargo), invoquant le binaire via `env!("CARGO_BIN_EXE_sort-files")` : aucune dépendance supplémentaire pour localiser le binaire, aucun refactor en lib.
- Dev-dependency unique : `tempfile` (dossiers temporaires auto-nettoyés). Éviter `assert_cmd` : `std::process::Command` suffit.
- Structure : `tests/common/mod.rs` (helpers) + un fichier par thème (`rules.rs`, `regex.rs`, `inherit_dir.rs`, `dry_run.rs`, `flat.rs`, `compress.rs`, `hidden.rs`, `prune.rs`, `conflicts.rs`) ou un seul `cli.rs` si plus simple.
- Chaque test isole SOURCE et DEST dans deux sous-dossiers distincts du même tmpdir (non imbriqués), utilise `--destination`/chemins absolus et `current_dir` = tmpdir pour ne pas polluer le cwd.
- Skip `--compress` : helper `tool_available(name)` (même sonde que `convert::has_tool`) ; si absent, `eprintln!("SKIP …")` et `return` (pas `#[ignore]` statique, pour que le test s'exécute quand les outils sont là). Ajouter en plus un test **toujours exécuté** : sans les outils dans le `PATH` (PATH vidé/contrôlé), `--compress` sort avec code 2.
- CI : un seul job Ubuntu, `dtolnay/rust-toolchain@stable`, cache `Swatinem/rust-cache`, installation de `webp` et `ffmpeg` via apt pour que les scénarios `--compress` tournent réellement en CI (vérifier support libopus de l'ffmpeg apt). `fail-fast` par défaut ; chaque étape échoue le job.

## 5. Plan de travail
1. Ajouter `[dev-dependencies] tempfile` à `Cargo.toml`.
2. Créer `tests/common/mod.rs` : `fn sandbox()` (tmpdir + `src/` + `dest/`), `write(path, contenu)`, `run(args) -> Output` (binaire, `current_dir`, stdin nul), `tree(dir) -> BTreeSet<String>` (chemins relatifs triés pour assertions), `tool_available`.
3. Écrire les scénarios (un test nominal minimum chacun) :
   - règles : première règle gagnante, `--rule-not`, `--otherwise`, non classé reste en place, code 0.
   - regexp : motif ancré `^facture_\d{4}\.pdf$`, alternance avec `-i`, expression invalide → code 2 et rien déplacé.
   - dossier entraîne ses fichiers : fichier sans mot-clé dans un dossier dont le nom matche → déplacé avec arborescence relative.
   - `--dry-run` : arbre inchangé, destinations non créées, code 0.
   - `--flat` : fichiers à plat ; collision de noms → conflit (voir ci-dessous).
   - cachés : fichiers/dossiers `.xxx` non touchés.
   - élagage : dossiers source vidés supprimés ; dossier contenant encore un fichier non déplacé conservé ; dossier déjà vide au départ non supprimé (comportement actuel de `prune_only_emptied_chain`, à confirmer).
   - conflits : cible existante → source intacte, cible intacte, code 1.
   - `--compress` : image minimale → `.webp`, audio → `.ogg` ; skip propre si outils absents ; test PATH vide → code 2.
4. Exécuter localement `cargo test`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` ; corriger les tests (pas le produit) ; consigner tout bug produit trouvé.
5. Créer `.github/workflows/ci.yml` : triggers `push` (toutes branches) et `pull_request` ; étapes checkout, toolchain stable + rustfmt + clippy, cache, apt `webp ffmpeg`, `cargo build --all-targets --locked`, `cargo test --locked`, `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`.
6. Mettre à jour README §13 (« cargo test » = unitaires + intégration, mention du skip `--compress`, existence de la CI).
7. Vérifier la CI : pousser une branche, constater vert ; casser volontairement un test (ou le build) sur une branche jetable et constater le rouge.

## 6. Fichiers probablement modifiés / créés
- `Cargo.toml` (dev-dependency)
- `tests/common/mod.rs`, `tests/*.rs` (nouveaux)
- `.github/workflows/ci.yml` (nouveau)
- `README.md` §13
- Possible : correctifs de formatage/clippy dans `src/` si `fmt --check` / `clippy -D warnings` échouent sur le code existant (petit commit séparé).

## 7. Tests attendus
- `cargo test` : tous les scénarios ci-dessus verts ; `--compress` skippé proprement sans outils, exécuté avec.
- Idempotence : relancer `cargo test` deux fois, pas de résidu hors tmpdir.
- CI verte sur `main` ; CI rouge sur un test cassé volontairement.

## 8. Risques et mitigations
- **TUI vs sortie texte sans TTY** : vérifier le repli ; sinon forcer le mode texte via flags.
- **ffmpeg sans libopus en CI / local** : si `check_tools` ne teste que `-version`, la conversion audio peut échouer malgré « outil présent ». Mitigation : générer l'audio de test et skipper l'assert audio si la conversion signale l'absence de libopus, ou installer un ffmpeg complet en CI.
- **Fichiers média de test** : générer à l'exécution (PNG 1×1 en octets littéraux ; audio via `ffmpeg -f lavfi`) plutôt que de versionner des binaires.
- **`clippy -D warnings` / `fmt` échouent sur le code existant** : corriger séparément, ne pas affaiblir la CI.
- **Tests dépendant de l'ordre / du cwd** : sandbox par test, `current_dir` explicite.
- **Comportements flous (dossier vide au départ, conflit `--flat`)** : figer le comportement actuel observé et le documenter dans le test.

## 9. Critères d'arrêt
- Un scénario révèle un bug produit nécessitant un changement de `src/` non trivial → s'arrêter, le signaler.
- Impossible d'obtenir un `ffmpeg` avec libopus en CI → décider avec le propriétaire (skip audio en CI vs installation alternative).
- Critères de l'issue satisfaits : couverture bout en bout par fonctionnalité, skip propre `--compress`, CI verte sur `main`, échec test/build ⇒ CI rouge.
