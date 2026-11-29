# Plan d'implémentation — `sort-files undo` : annuler un tri
**Issue** : https://github.com/herveDarritchon/sort-files/issues/7 (bloquée par #6, livrée ; bloque #8 et #9)
**ADR** : aucun
**Modules impactés** : `src/main.rs`, `src/cli.rs`, `src/journal.rs`, `src/undo.rs` (nouveau), `tests/undo.rs` (nouveau), `README.md`
**Cible finale du plan** : `documentation/plan/issue-7-undo-annuler-un-tri.md`

## 1. Objectif
Annuler une exécution à partir de son journal (#6) : chaque déplacement réussi est rejoué à l'envers (`cible` → `source`), les dossiers d'origine supprimés par le tri sont recréés, et tout fichier absent ou modifié (empreinte différente) est laissé en place et rapporté. Les conversions, non annulables, sont signalées clairement. `--dry-run` simule l'annulation.

## 2. Périmètre
### Inclus
- Sous-commande `sort-files undo [JOURNAL] [options]` :
  - sans argument : journal le plus récent du dossier par défaut (tri par nom de fichier, le nom horodaté UTC est monotone ; départage par date de modification) ;
  - `JOURNAL` explicite : chemin d'un fichier `.jsonl` ;
  - `-n, --dry-run` : affiche le plan d'annulation sans rien modifier (ni dossier recréé).
- Lecture tolérante du journal : lignes `debut` / `operation` / `fin` ; dernière ligne tronquée ignorée (documenté en #6) ; ligne intermédiaire invalide ou `version` inconnue → erreur claire, rien n'est touché (code 2).
- Pour chaque opération `deplace` (en ordre **inverse** du journal) :
  1. `cible` absente ou non régulière → **non restauré : absent** (rapporté) ;
  2. empreinte SHA-256 de `cible` ≠ `empreinte_cible` → **non restauré : modifié** (rapporté, fichier intact) ;
  3. `source` existe déjà → **conflit** (jamais d'écrasement, `create_new` comme `move_no_clobber`) ;
  4. sinon : recréer le dossier parent de `source` (`create_dir_all`) puis déplacer sans écraser (même primitive que le tri, repli copie+suppression entre volumes).
- Opération `converti` : jamais touchée ; listée comme **non annulable** (original supprimé), avec source et cible.
- Bilan texte : `N restaurés, N absents, N modifiés, N conflits, N non annulables, N erreurs, N dossiers recréés` ; code de sortie 0 si tout restauré (ou simulé), 1 s'il reste des fichiers non restaurés, des non annulables ou des erreurs, 2 pour un journal introuvable/illisible.
- `--format json` honoré pour `undo` (une ligne JSON par fichier : `{"action":"restaure|absent|modifie|conflit|non_annulable|erreur", source, cible}`), cohérent avec #2.
- Un journal annulé n'est **pas modifié** (lecture seule). Protection contre double annulation : le 2ᵉ passage trouve les cibles absentes et les rapporte (pas d'état supplémentaire).
- README : §4 (commande `undo`), nouvelle §8.6 « Annuler un tri », §9 (codes), §11 (garanties d'`undo`), sommaire.

### Hors périmètre
- Annulation partielle (choix de fichiers) ou à une date donnée.
- Restauration des originaux supprimés par `--compress`.
- Journal d'annulation (journalisation de l'`undo` lui-même) ; tickets #8 et #9 (dépendants).
- Recréation de dossiers vides qui n'ont jamais contenu un fichier journalisé (non tracés par #6).
- Purge/rotation des journaux.

## 3. État existant
- Journal #6 (`src/journal.rs`) : écriture seulement (`Journal::create/header/record/finish`, `hash_file`, `default_dir`, `default_path`, `file_name`) ; format JSONL v1 documenté en README §8.5 : lignes `operation` avec `source`/`cible` absolues, `empreinte_cible`, `operation` (`deplace`/`converti`), `reversible`.
- Aucun lecteur de journal ni énumération du dossier par défaut.
- CLI : `Cli` clap à plat (`-s` obligatoire, syntaxe historique positionnelle `SOURCE DESTINATION`) ; **aucune sous-commande** (`cli.rs:66-144`, `parse_from`). Un `undo` positionnel serait lu comme `SOURCE` de l'ancienne syntaxe.
- `move_no_clobber` (`engine.rs:737`) : réservation `create_new` + `rename` avec repli inter-volumes — privée à `engine.rs`.
- Dossiers supprimés par le tri : `prune_empty` ne retire que les parents des fichiers déplacés (jamais `SOURCE`) → recréer `parent(source)` suffit.
- Sorties : `Output`/`Event`/`Action` (`output.rs`) pour texte/JSON ; bilan et codes de sortie dans `engine::run`.
- Harnais `tests/common/mod.rs` (`sandbox`, `run_in` avec `XDG_STATE_HOME` isolé, `state_home`) ; modèle `tests/journal.rs` (relit les lignes JSONL, vérifie les empreintes).

## 4. Décisions d'architecture
- **Dispatch avant clap** dans `main.rs` : si `args[1] == "undo"`, parser dédié `UndoCli` (derive clap, `value_parser = text`) ; sinon parcours actuel inchangé. Raison : une vraie sous-commande clap entrerait en conflit avec la syntaxe historique positionnelle et l'aide à plat. Conséquence documentée : un dossier SOURCE littéralement nommé `undo` en syntaxe historique doit s'écrire `--source undo`. Aide principale : ajouter une ligne `sort-files undo --help` dans les NOTES.
- Nouveau module `src/undo.rs` : `read_journal(path) -> Result<JournalData, String>` (pur sur `&str` pour tests), `plan(&JournalData) -> Vec<Step>`, `run(&UndoConfig) -> i32`. Logique de décision (`absent`/`modifie`/`conflit`/`restaure`) dans une fonction `classify(op, fs_state)` pure/testable.
- `src/journal.rs` gagne le **côté lecture** : `latest_in(dir) -> Option<PathBuf>` et `parse_line`. Le format n'est pas modifié (pas de bump de `version`).
- `move_no_clobber` devient `pub(crate)` dans un module partagé (`paths.rs` ou `fsops.rs`) pour éviter la duplication ; aucun changement de comportement du tri.
- Vérification d'empreinte **avant** tout déplacement ; ordre d'exécution inverse du journal (pertinent si une cible a été déplacée par un tri ultérieur… rapporté comme absent).
- `--dry-run` : mêmes décisions que le réel (absent/modifié/conflit calculés sur le disque), sortie `[SIMULATION]`, aucun `create_dir_all`, aucun déplacement ; « dossiers à recréer » compté.
- Pas de journal pour `undo` (hors périmètre) mais le bilan texte reprend le format du tri (`Bilan : …`) pour rester scriptable.
- Réutiliser `Output`/`Action` en ajoutant des actions `Restored`, `Missing`, `Modified`, `NotUndoable` plutôt que d'écrire un second moteur d'affichage ; clés JSON existantes inchangées.

## 5. Plan de travail
1. Extraire `move_no_clobber` vers un module partagé (déplacement mécanique, tests existants verts). Ajouter dans `journal.rs` : `parse_line`, `latest_in`, structure `Entry` (opération désérialisée) + tests unitaires (ligne tronquée, version inconnue, tri par nom).
2. `cli.rs` : `UndoCli`/`UndoConfig` (`JOURNAL` optionnel, `-n`, `--format`, `--quiet`) + tests de parsing ; `main.rs` : dispatch `undo`.
3. `undo.rs` : `classify` pure + tests ; boucle d'exécution inverse, création des dossiers parents, bilan, codes de sortie ; branchement `Output` (actions et JSON).
4. `tests/undo.rs` (harnais #1) : (a) aller-retour : tri réel avec `--journal`, `undo <journal>` → arborescence et contenus d'origine, dossiers vidés recréés ; (b) défaut : sans argument, journal le plus récent du dossier d'état (deux exécutions, seule la dernière annulée) ; (c) journal explicite ; (d) fichier modifié → intact, rapporté, code 1 ; (e) fichier absent → rapporté ; (f) source déjà occupée → jamais écrasée, conflit ; (g) `-n` : disque inchangé, plan affiché, dossiers non recréés ; (h) conversion (`--compress`, skip sans outils) : « non annulable », original absent, cible `.webp` intacte ; (i) journal introuvable/invalide/tronqué en dernière ligne → codes 2 / 2 / traité ; (j) `--format json` ; (k) double `undo` : 2ᵉ passage rapporte tout comme absent, code 1.
5. README : option/commande, §8.6, codes, garanties, mention de la limite « conversions ».
6. `./scripts/check.sh` (build, test, fmt, clippy -D warnings) puis commit.

## 6. Fichiers probablement modifiés
`src/main.rs`, `src/cli.rs`, `src/journal.rs`, `src/engine.rs` (extraction de `move_no_clobber`), `src/paths.rs` ou nouveau `src/fsops.rs`, `src/output.rs`, `src/undo.rs` (nouveau), `tests/undo.rs` (nouveau), `README.md`.

## 7. Expected tests
- Unitaires : `classify` (tous les cas), parsing du journal (ligne tronquée, `version` ≠ 1, ligne invalide au milieu), `latest_in`, parsing clap `undo`.
- Intégration : un test par critère d'acceptation (6) + double `undo`, conflit source, JSON, journal invalide.
- `./scripts/check.sh` vert ; scénario `--compress` ignoré sans `cwebp`/`ffmpeg` (acceptable).

## 8. Risques et mitigations
- **Perte de données** : jamais d'écrasement (`create_new`), aucune suppression, empreinte vérifiée avant déplacement ; en cas de doute (absent/modifié/conflit) le fichier n'est pas touché.
- **Course** entre contrôle d'empreinte et déplacement (fichier modifié entre-temps) : fenêtre acceptée et documentée ; le déplacement reste atomique par fichier.
- **Syntaxe historique** : `undo` réservé comme premier argument ; tests de non-régression sur l'ancienne syntaxe ; documenté.
- **Journal tronqué ou édité** : dernière ligne invalide ignorée, autre ligne invalide → refus global (code 2) pour ne pas annuler à moitié sur des données douteuses.
- **Journal par défaut = « plus récent »** peut viser une exécution déjà annulée : le 2ᵉ passage est inoffensif (tout « absent »). Une marque « annulé » est écartée car elle modifierait le journal ; à reconsidérer avec #8/#9.
- **Chemins absolus** : journal relu sur une autre machine/volume → cibles absentes rapportées, rien de touché.
- **Dossiers recréés** avec les permissions par défaut (pas celles d'origine, non journalisées) : documenté.
- **Fichiers énormes** : hachage en flux (déjà en place).

## 9. Critères d'arrêt
- La sortie ou le code de sortie du tri existant change → s'arrêter et corriger.
- L'extraction de `move_no_clobber` change son comportement → revenir en arrière.
- Le dispatch `undo` casse la syntaxe historique ou l'aide → signaler avant de continuer.
- Besoin de modifier le format du journal (#6) → s'arrêter et demander.
- Critères de l'issue satisfaits + `./scripts/check.sh` vert.

## Vérification de bout en bout
`sort-files -s <src> -d <dest> -r mot Dossier --journal /tmp/j.jsonl` puis `sort-files undo /tmp/j.jsonl -n` (plan, disque inchangé), `sort-files undo /tmp/j.jsonl` (arbre d'origine restauré, dossiers recréés) ; modifier un fichier de `<dest>` avant `undo` → non restauré et rapporté ; `HOME=<tmp> sort-files undo` sans argument → journal le plus récent ; relancer `undo` → tout « absent », code 1 ; `./scripts/check.sh`.
