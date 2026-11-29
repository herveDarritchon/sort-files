# Plan d'implémentation — Journal d'exécution (`--journal`)
**Issue** : https://github.com/herveDarritchon/sort-files/issues/6 (bloquée par #1 et #2, livrées ; bloque #7)
**ADR** : aucun
**Modules impactés** : `src/cli.rs`, `src/engine.rs`, `src/journal.rs` (nouveau), `src/main.rs`, `Cargo.toml`, `tests/journal.rs` (nouveau), `README.md`
**Cible finale du plan** : `documentation/plan/issue-6-journal-execution.md`

## 1. Objectif
Chaque exécution **réelle** écrit un journal durable des opérations : pour chaque fichier traité avec succès, source, cible, taille, empreinte, type d'opération (`deplace` / `converti`) et résultat. Le journal est identifiable (horodatage), rangé dans un emplacement documenté, et contient assez d'information pour qu'une commande d'annulation (#7) puisse inverser chaque opération réussie. L'écriture survit à une interruption.

## 2. Périmètre
### Inclus
- Option `--journal FICHIER` : chemin explicite du journal (même contrat de sécurité que `--report` : le fichier ne doit pas exister, parent existant, hors `SOURCE`, vérifié avant tout traitement).
- Emplacement par défaut documenté : `$XDG_STATE_HOME/sort-files/journals/` sinon `$HOME/.local/state/sort-files/journals/`, fichier `sortfiles-AAAAMMJJ-HHMMSS-<pid>.jsonl` (dossier créé à la demande).
- Format **JSONL** (un objet JSON par ligne, `serde_json` déjà présent) : ligne d'en-tête `{"type":"debut", "version":1, "horodatage", "source", "destination", "compression", "on_conflict", "outil_version"}`, puis une ligne par opération, puis ligne `{"type":"fin", totaux}` si le run se termine normalement.
- Ligne d'opération : `{"type":"operation", "operation":"deplace"|"converti", "resultat":"ok", "source", "cible", "taille_source", "taille_cible", "empreinte_source", "empreinte_cible", "renomme":bool, "reversible":bool}`.
- Écriture **une ligne = un `write` + `flush` (+ `sync_data`)** juste après chaque opération réussie : une interruption (Ctrl-C, kill, panne) laisse un journal valide contenant toutes les opérations déjà faites, sans ligne `fin`.
- Aucun journal en `--dry-run` (ni création de dossier/fichier).
- Chemins écrits **absolus** (canonicalisés au plus près) pour que l'inversion ne dépende pas du dossier courant.
- README : option, emplacement par défaut, format complet, garantie de robustesse, lien avec l'annulation à venir.

### Hors périmètre
- Commande/option d'annulation (`--undo`) : ticket #7.
- Rotation, purge ou compression des journaux.
- Journalisation des conflits/erreurs/non classés (seuls les succès sont nécessaires à l'inversion ; les totaux sont dans la ligne `fin`).
- `--no-journal` / désactivation : à confirmer avec le propriétaire (voir risques) ; non prévu ici.
- Chiffrement, signature ou verrouillage du journal.

## 3. État existant
- `Engine::process_file` (`src/engine.rs:292`) aboutit à trois points de succès réel : `finish_move` (l. 553, déplacement simple et repli « original conservé »), `convert_and_commit` (l. 465, conversion puis suppression de la source) — tous deux appellent `self.out.emit(Event{…})` puis `record(Outcome::Moved)` puis `add_done`. Le dry-run (l. 380-409) émet `Action::DryRun` et n'écrit rien : il ne doit pas journaliser.
- `move_resolving` / `note_renamed` donnent déjà la cible **réellement écrite** et l'info « renommé » (#5) → à réutiliser telle quelle.
- `engine::run` (l. 709) orchestre : inventaire → boucle `process_file` → `prune_dirs` → bilan → `--report` (écrit avec `create_new`, pas d'écrasement). Le chemin de rapport est validé dans `main.rs:66` avant traitement : modèle à suivre pour `--journal`.
- `report::write` (`create_new`, nettoyage en cas d'échec) = modèle pour l'ouverture du journal.
- `Cargo.toml` : aucune dépendance de hachage ni de date (`clap`, `clap_complete`, `ratatui`, `regex`, `serde_json`).
- Codes de sortie : 2 = argument/chemin refusé avant traitement ; 1 = conflit/erreur ou écriture de rapport échouée.
- Harnais d'intégration `tests/common/mod.rs` (`sandbox`, `run_in`, `tree`…), modèles `tests/exclude.rs`, `tests/conflict.rs`.

## 4. Décisions d'architecture
- Nouveau module `src/journal.rs`, API réduite : `Journal::create(path) -> io::Result<Journal>`, `Journal::header(&Config, &Path src, &Path root)`, `Journal::record(&Operation)`, `Journal::finish(&Stats)`, `default_path(now) -> PathBuf`. `Operation` est une struct de données pure ; la sérialisation est testable sans I/O.
- `Engine` reçoit `Option<Journal>` (`None` en simulation). Un seul point d'appel par chemin de succès, **après** que la cible est écrite et, pour une conversion, après la suppression de la source. Échec d'écriture du journal = erreur signalée (`[ERREUR]` stderr, code de sortie ≥ 1) mais le tri continue ; ne jamais défaire une opération déjà réussie.
- **Empreinte** : SHA-256 via la crate `sha2` (nouvelle dépendance, justifiée : `DefaultHasher` n'est ni stable ni cryptographique, inadapté à une vérification d'intégrité avant annulation). Calcul en flux (buffer 64 Kio), pas de chargement complet en mémoire. Pour un déplacement, l'empreinte source = empreinte cible : on hache **la cible une fois écrite** (lecture seule, source disparue) et on réutilise la valeur pour les deux champs ; pour une conversion, `empreinte_source` est calculée **avant** la suppression de la source, `empreinte_cible` sur le fichier converti. Coût I/O additionnel documenté (relecture de chaque fichier).
- **Horodatage** : pas de crate de date. Calcul UTC depuis `SystemTime` (algorithme civil jours→AAAA-MM-JJ, fonction pure testée) ; format ISO 8601 `…Z` dans les lignes, `AAAAMMJJ-HHMMSS` dans le nom de fichier. Évite `chrono`/`time`.
- **Réversibilité** : un déplacement est `reversible: true` (déplacer `cible` → `source`, après contrôle d'empreinte). Une conversion supprime l'original : `reversible: false` ; le journal garde source/cible/empreintes/tailles pour que #7 puisse au minimum l'expliquer, mais la restauration de l'original est impossible. Le plan le dit clairement et le README aussi.
- Validation précoce dans `main.rs` (comme `--report`) : chemin refusé → code 2 ; le journal par défaut est créé **avant** le premier déplacement, et un échec de création (dossier non inscriptible) arrête l'exécution réelle avec code 2 plutôt que de trier sans trace.
- Journal exclu de `SOURCE` (sinon il pourrait être scanné/déplacé) ; l'emplacement par défaut est hors `SOURCE` mais une vérification explicite est faite aussi.
- Aucun changement des sorties texte/JSON existantes, hormis une ligne `Journal écrit : <chemin>` après le bilan (stdout en texte, stderr en `--format json`, comme `Rapport écrit`).

## 5. Plan de travail
1. `Cargo.toml` : ajouter `sha2`. `cli.rs` : option `--journal FICHIER` (`Config.journal: Option<String>`), aide + NOTES ; tests de parsing (défaut absent, valeur donnée).
2. `src/journal.rs` : `Operation`, sérialisation JSONL, hachage SHA-256 en flux, horodatage UTC, `default_path`, `create` (`create_new`, 0600 sous Unix), `record` (write + flush + `sync_data`), `finish`. Tests unitaires : format des lignes, hachage connu (vecteur de test SHA-256), conversion de date (époque, année bissextile), refus d'écrasement.
3. `main.rs` : résolution du chemin (option sinon défaut), contrôles avant traitement (hors `SOURCE`, parent existant, inexistant) ; pas de journal si `--dry-run` ; erreur → code 2.
4. `engine.rs` : champ `journal`, appels dans `finish_move` et `convert_and_commit` (cible effective, `renomme`, `reversible`), ligne `fin` dans `run` avant le bilan, message `Journal écrit : …`, gestion d'échec d'écriture (code ≥ 1).
5. `tests/journal.rs` (harnais #1) : (a) exécution réelle crée un journal au chemin `--journal`, en-tête + 1 ligne par fichier + `fin` ; (b) `--dry-run` ne crée aucun journal (ni dossier par défaut, `HOME`/`XDG_STATE_HOME` pointés sur un sandbox) ; (c) contenu suffisant pour inverser : pour chaque ligne, rejouer `cible → source` dans un sandbox restaure l'arborescence d'origine et les empreintes recalculées correspondent ; (d) emplacement par défaut + nom horodaté sous `XDG_STATE_HOME` ; (e) robustesse : simuler l'interruption (journal tronqué après N lignes / run tué après N opérations via fichier de test ou variable d'environnement de test) → toutes les opérations déjà faites sont présentes et chaque ligne est du JSON valide ; (f) chemin refusé (existe déjà, dans `SOURCE`, parent absent) → code 2, rien déplacé ; (g) `--on-conflict rename` : `cible` = nom réellement écrit, `renomme: true` ; (h) `--compress` (skip si `cwebp`/`ffmpeg` absents) : opération `converti`, `reversible: false`, deux empreintes ; (i) conflits/erreurs absents du journal, comptés dans `fin`.
6. README : §4 (option `--journal`), nouvelle §8.5 « Journal d'exécution » (emplacement par défaut, nommage, format JSONL commenté, robustesse à l'interruption, réversibilité et cas `--compress`), §9 (code 2 si chemin refusé), §11 (garantie : journal jamais écrasé, écrit opération par opération), sommaire.
7. `./scripts/check.sh` (build, test, fmt, clippy -D warnings) puis commit.

## 6. Fichiers probablement modifiés
`Cargo.toml`, `Cargo.lock`, `src/cli.rs`, `src/main.rs`, `src/engine.rs`, `src/journal.rs` (nouveau), `tests/journal.rs` (nouveau), `README.md`.

## 7. Tests attendus
- Unitaires : parsing clap ; sérialisation des lignes (en-tête / opération / fin) ; SHA-256 sur vecteur connu et sur fichier ; conversion date UTC ; `default_path` selon `XDG_STATE_HOME` / `HOME` ; `create` refuse l'existant.
- Intégration : un test par critère d'acceptation (5), plus renommage, `--compress`, chemin refusé.
- `./scripts/check.sh` vert ; scénarios `--compress` ignorés sans `cwebp`/`ffmpeg` (acceptable).

## 8. Risques et mitigations
- **Règle d'inversion des conversions** : l'original est supprimé, donc non restaurable. Le critère « inverser chaque opération réussie » est interprété comme « le journal contient tout ce qu'il faut pour inverser ce qui est inversible » ; **à confirmer avec le propriétaire** (alternative : conserver l'original en corbeille/dossier de sauvegarde, hors périmètre).
- **Coût I/O du hachage** (relecture de chaque fichier, lourd sur gros volumes) : flux 64 Kio, un seul passage ; si jugé trop lent, option de désactivation en suivi (hors périmètre).
- **Nouvelle dépendance `sha2`** : seule dépendance ajoutée ; valider auprès du propriétaire (alternative : empreinte maison, déconseillée).
- **Emplacement par défaut** (`$XDG_STATE_HOME`/`$HOME/.local/state`) : convention Linux appliquée aussi à macOS ; à confirmer. `HOME` absent → erreur claire (code 2) demandant `--journal`.
- **Interruption** : atomicité par ligne via un seul `write` ; une dernière ligne tronquée par une coupure brutale reste possible → le lecteur (#7) doit ignorer une dernière ligne invalide ; documenté dans le README.
- **Opération faite mais ligne non écrite** (coupure entre le déplacement et le `write`) : fenêtre minimale inévitable sans journal d'intention ; documentée. Option plus sûre en suivi : écrire une ligne `intention` avant et `ok` après (coût doublé) — non retenue.
- **Échec d'écriture du journal en cours de route** (disque plein) : erreur visible, code ≥ 1, tri poursuivi ; à confirmer si l'on préfère arrêter le tri.
- **Données sensibles** : chemins complets dans le journal, fichier créé en 0600 ; README le signale.
- **Journal dans `SOURCE`** : refusé avant traitement.

## 9. Critères d'arrêt
- Une sortie ou un code de sortie existant change sans lien avec le journal → s'arrêter et corriger.
- Le hachage ne peut pas s'intégrer sans relire deux fois chaque fichier de façon non bornée, ou sans refonte du flux `convert_and_commit` → signaler.
- Le choix `sha2` / emplacement par défaut / sémantique `converti` non réversible est contesté → s'arrêter et demander.
- Critères de l'issue satisfaits + `./scripts/check.sh` vert.

## Vérification de bout en bout
`HOME=<tmp> cargo run -- -s <src> -d <dest> -r mot Dossier` : journal créé sous `<tmp>/.local/state/sort-files/journals/`, une ligne par fichier, `fin` présente ; relancer avec `--journal <fichier>` : chemin choisi respecté, second lancement refusé (code 2) ; `-n` : aucun journal ; rejouer le journal à l'envers restaure l'arborescence ; `kill` en plein tri : journal valide jusqu'à la dernière opération ; `./scripts/check.sh`.
