# sort-files

Outil en ligne de commande qui **trie des fichiers** : il parcourt un dossier source récursivement et déplace chaque fichier vers le dossier de la **première règle satisfaite**. Une règle est une **expression régulière** recherchée dans le **nom** du fichier (et de ses dossiers) et/ou dans son **contenu texte**.

Fonctions principales :

- règles en **expressions régulières**, ordonnées, positives (`--rule`) ou négatives (`--rule-not`), plus un dossier de repli (`--otherwise`) ;
- simulation complète sans rien modifier (`--dry-run`) ;
- jamais d'écrasement : un fichier cible existant produit un conflit, la source reste en place ;
- compression optionnelle (`--compress`) : images → WebP sans perte, audio → OGG ;
- tableau de bord de progression et rapport détaillé (volumes, durée, types, gains), exportable en JSON ;
- complétion pour bash, zsh, fish, elvish et PowerShell.

> L'outil est le port en Rust de `docs/tri_fichiers.sh` (script bash d'origine, conservé pour référence).

---

## Sommaire

1. [Installation](#1-installation)
2. [Démarrage rapide](#2-démarrage-rapide)
3. [Fonctionnement](#3-fonctionnement)
4. [Référence des options](#4-référence-des-options)
5. [Recherche : nom, contenu, casse](#5-recherche--nom-contenu-casse)
6. [Destinations et arborescence](#6-destinations-et-arborescence)
7. [Compression (`--compress`)](#7-compression---compress)
8. [Rapport d'exécution](#8-rapport-dexécution)
9. [Codes de sortie](#9-codes-de-sortie)
10. [Exemples](#10-exemples)
11. [Sécurité et garanties](#11-sécurité-et-garanties)
12. [Dépannage](#12-dépannage)
13. [Développement](#13-développement)

---

## 1. Installation

### 1.1 Prérequis

| Élément | Obligatoire | Rôle |
|---|---|---|
| Rust **1.88 ou plus récent** (édition 2024) + `cargo` | oui | compilation |
| `cwebp` (paquet *webp*) | seulement avec `--compress` | conversion des images en WebP |
| `ffmpeg` compilé avec **libopus**, et `ffprobe` (livré avec ffmpeg) | seulement avec `--compress` | conversion de l'audio en Ogg/Opus ; `ffprobe` examine le codec et le débit des fichiers audio |

Installer Rust (si absent) :

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
rustup update stable
```

Installer les outils de compression (optionnel) :

```sh
# macOS (Homebrew)
brew install webp ffmpeg

# Debian / Ubuntu
sudo apt install webp ffmpeg

# Fedora
sudo dnf install libwebp-tools ffmpeg
```

Vérifier :

```sh
cargo --version
cwebp -version
ffmpeg -hide_banner -encoders | grep -i opus     # doit afficher libopus
ffprobe -version
```

### 1.2 Compiler et installer

Depuis la racine du dépôt :

```sh
./install.sh
```

Le script :

1. compile en mode release (`cargo build --release`) ;
2. crée le lien symbolique `~/.bin/sort-files` vers `target/release/sort-files`.

Le lien pointe vers le binaire de `target/release` : un simple `cargo build --release` ultérieur met la commande à jour, sans relancer le script.

Points à connaître :

- `~/.bin` doit être dans votre `PATH`. Sinon, ajoutez à `~/.zshrc` ou `~/.bashrc` :
  ```sh
  export PATH="$HOME/.bin:$PATH"
  ```
- Autre dossier d'installation : `BIN_DIR=/usr/local/bin ./install.sh` (droits `sudo` éventuellement nécessaires).
- Les arguments supplémentaires sont transmis à `cargo build` (ex. `./install.sh --locked`).

### 1.3 Installation manuelle

```sh
cargo build --release
./target/release/sort-files --help

# ou, au choix :
cargo install --path .          # installe dans ~/.cargo/bin
```

### 1.4 Complétion du shell

```sh
# zsh
sort-files --completions zsh > ~/.zfunc/_sort-files      # puis : fpath+=~/.zfunc ; autoload -U compinit && compinit

# bash
sort-files --completions bash > ~/.local/share/bash-completion/completions/sort-files

# fish
sort-files --completions fish > ~/.config/fish/completions/sort-files.fish
```

Shells pris en charge : `bash`, `elvish`, `fish`, `powershell`, `zsh`.

### 1.5 Désinstallation

```sh
rm ~/.bin/sort-files        # ou le dossier choisi via BIN_DIR
cargo clean                 # facultatif : supprime target/
```

---

## 2. Démarrage rapide

```sh
# 1. Simuler (rien n'est modifié) : classer ~/Downloads selon deux mots-clés
sort-files -n -i -p --source ~/Downloads \
    --rule 'facture' ~/Documents/Factures \
    --rule 'contrat' ~/Documents/Contrats \
    --otherwise ~/Documents/A_trier

# 2. Si le plan convient, retirer -n pour exécuter réellement
sort-files -i -p --source ~/Downloads \
    --rule 'facture' ~/Documents/Factures \
    --rule 'contrat' ~/Documents/Contrats \
    --otherwise ~/Documents/A_trier
```

**Toujours commencer par `--dry-run` (`-n`).**

---

## 3. Fonctionnement

Forme générale :

```
sort-files --source SOURCE [options] --rule CHAINE DOSSIER [--rule CHAINE DOSSIER ...]
```

Pour chaque fichier ordinaire de `SOURCE` (sous-dossiers inclus) :

1. les règles sont évaluées **dans l'ordre de la ligne de commande**, `--rule` et `--rule-not` mélangés ;
2. la **première règle satisfaite** désigne le dossier de destination ;
3. si aucune règle ne convient : le fichier va dans `--otherwise` s'il est fourni, sinon il **reste en place** (« non classé ») ;
4. le fichier est déplacé (ou converti puis déplacé avec `--compress`), sans jamais écraser une cible existante.

Types de règles :

| Option | Satisfaite quand… |
|---|---|
| `-r, --rule CHAINE DOSSIER` | `CHAINE` est présente dans le nom (fichier ou dossiers parents) **ou** dans le contenu texte |
| `--rule-not CHAINE DOSSIER` | `CHAINE` est absente du nom (fichier **et** dossiers parents) **et** du contenu texte |

Au moins une règle **ou** `--otherwise` est obligatoire.

**Les fichiers suivent le nom de leur dossier** : si un dossier situé sous `SOURCE` contient `CHAINE` dans son nom, tous les fichiers qu'il contient, à n'importe quelle profondeur, satisfont la règle. Exemple avec `--rule cof2 COF2` :

```
SOURCE/cof2_scenario/notes.txt        -->  COF2/cof2_scenario/notes.txt
SOURCE/cof2_scenario/img/carte.png    -->  COF2/cof2_scenario/img/carte.png
SOURCE/cof2_fichier.pdf               -->  COF2/cof2_fichier.pdf
SOURCE/autre/readme.txt               -->  (non classé)
```

Précisions : seuls les dossiers **sous** `SOURCE` comptent (le nom de `SOURCE` et de ses parents est ignoré) ; l'ordre des règles reste prioritaire (un fichier d'un dossier correspondant à une règle antérieure part avec cette règle) ; `--content-only` désactive cette correspondance par dossier.

Ce qui est ignoré :

- les **liens symboliques** (vers fichier ou dossier) : jamais suivis, jamais déplacés ;
- les **fichiers et dossiers cachés** (nom commençant par `.` : `.DS_Store`, `._*`, `.git`, `.env`…) : non parcourus, non comptés, jamais déplacés ni lus ;
- tout ce qui n'est pas un fichier ordinaire.

<a id="exclusions"></a>
**Exclusions** : `--exclude REGEXP` (répétable) et un fichier `.sortignore` à la racine de `SOURCE` écartent des fichiers ou des dossiers du tri.

- Le motif est une expression régulière, **non ancrée** (comme les règles), testée sur le **chemin relatif à `SOURCE`**, séparateur `/`, sans `./` (`archives/2024/a.txt`). Ancrer avec `^` et `$` : `--exclude '^node_modules$'` (dossier à la racine), `--exclude '(^|/)cache($|/)'` (à toute profondeur), `--exclude '\.tmp$'` (extension).
- `-i` s'applique aussi aux exclusions.
- Un **dossier exclu n'est pas parcouru** : son contenu n'est ni lu, ni déplacé, ni compté comme non classé, même s'il satisfait une règle. Le dossier reste en place.
- `.sortignore` : une regexp par ligne ; les lignes vides et celles commençant par `#` sont ignorées ; fichier en UTF-8. Ses motifs s'ajoutent à ceux de `--exclude`. Le fichier lui-même, caché, n'est jamais trié.
- Une regexp invalide (option ou `.sortignore`) arrête l'outil avant tout déplacement (code 2).
- Le bilan indique le nombre d'éléments exclus (`, N exclus`, seulement si N > 0 ; un dossier compte pour 1) ; `--report` contient `totaux.exclus`. Les fichiers cachés restent ignorés d'office et ne sont pas comptés.

```sh
sort-files -s ~/Downloads -r facture Factures --exclude '^archives$' --exclude '\.tmp$'
```

<a id="conflits"></a>
**Conflits** : `--on-conflict skip|rename|overwrite-older` choisit le comportement quand la cible existe déjà.

- `skip` (défaut) : la source reste en place et un **conflit** est signalé (code de sortie 1).
- `rename` : le fichier est déplacé sous le **premier nom libre** `nom-1.ext`, `nom-2.ext`… (suffixe inséré avant la dernière extension : `a.tar.gz` devient `a.tar-1.gz`). Un fichier existant n'est jamais remplacé, et ce n'est pas un conflit : le code de sortie reste 0.
- Fonctionne avec `--dry-run` (la cible renommée prévue est affichée), `--flat` (les doublons de nom issus de sous-dossiers différents sont tous conservés) et `--compress` (le suffixe s'applique au nom converti : `photo-1.webp`).
- **`overwrite-older`** : si la cible est un fichier ordinaire **strictement plus ancien** (date de modification) que la source, il est **déplacé dans `<journal>.backups/`** (fichier `NNNNNN-nom`, dossier en mode `0700`, à côté du journal) puis remplacé. Une cible plus récente, de **même date**, un dossier ou un lien : comportement `skip` (conflit, source conservée). La comparaison est stricte et sensible à la granularité des dates du système de fichiers (ex. 2 s en FAT). Avec `--compress`, la source est comparée au fichier converti existant. `--dry-run` annonce `(remplacerait une cible plus ancienne)` sans rien écrire. Les remplacements sont comptés au bilan (`, N remplacés`, seulement si N > 0) et listés avec leur sauvegarde ; `--report` contient `totaux.remplaces` et le tableau `remplaces` ; en `--format json`, la ligne d'action porte `"remplace": true` (clé absente sinon). `sort-files undo` restaure la source **et** l'ancienne cible depuis la sauvegarde ([§8.6](#86-annuler-un-tri-sort-files-undo)). Les sauvegardes ne sont jamais purgées automatiquement : les supprimer avec le journal quand elles ne servent plus. Si le tri est interrompu entre la sauvegarde et la ligne de journal, l'ancienne cible reste dans le dossier `.backups/`.
- Les fichiers renommés sont suffixés de `(renommé)` sur leur ligne d'action, comptés au bilan (`, N renommés`, seulement si N > 0) et listés ; `--report` contient `totaux.renommes` et le tableau `renommes`. En `--format json`, la ligne d'action porte `"renomme": true` (clé absente sinon).

```sh
sort-files -s ~/Downloads -r facture Factures --flat --on-conflict rename
```

**Dossiers vidés** : après un déplacement réel, les dossiers d'origine que le tri a **vidés** sont supprimés (avec leurs parents devenus vides), `SOURCE` exclue. Un dossier qui contient encore quelque chose (fichier non classé, conflit, erreur, fichier caché) est conservé, de même qu'un dossier qui était déjà vide avant l'exécution. Seul `remove_dir` est utilisé : aucun contenu n'est jamais supprimé par cette étape. Rien n'est supprimé en `--dry-run`.

---

## 4. Référence des options

| Option | Argument | Description |
|---|---|---|
| `-s, --source` | `SOURCE` | **Obligatoire.** Dossier à analyser. Ne peut pas être `/`. |
| `-d, --destination` | `RACINE` | Racine des destinations **relatives**. Défaut : dossier courant. |
| `-n, --dry-run` | | Simule : aucun fichier ni dossier créé, déplacé ou converti. |
| `-r, --rule` | `CHAINE DOSSIER` | Règle positive. Répétable. |
| `--rule-not` | `CHAINE DOSSIER` | Règle négative. Répétable. |
| `--otherwise` | `DOSSIER` | Destination des fichiers sans règle satisfaite. |
| `-i, --ignore-case` | | Ignore la casse pour toutes les recherches. |
| `-q, --hide-unmatched` | | Masque les lignes `[NON CLASSE]`. |
| `-v, -vv` | | Verbosité : `-v` ajoute la règle appliquée, `-vv` ajoute la portée de recherche et le motif de non-classement. Voir [§8.4](#84-niveaux-de-verbosité-et-format-json). |
| `--quiet` | | N'affiche que le bilan et les erreurs/conflits. Incompatible avec `-v`. Distinct de `-q`. |
| `--format` | `text`\|`json` | Format des lignes d'action (défaut `text`). `json` : une ligne JSON par action. Incompatible avec `-p`. |
| `--on-conflict` | `skip` \| `rename` \| `overwrite-older` | Si la cible existe : `skip` (défaut) conserve la source et signale un conflit ; `rename` ajoute le premier suffixe libre `-1`, `-2`… ; `overwrite-older` remplace une cible **strictement plus ancienne** que la source, après l'avoir sauvegardée pour `undo`. Voir [§3](#conflits). |
| `--journal` | `FICHIER` | Chemin du journal d'exécution (fichier inexistant, hors `SOURCE`). Défaut : dossier d'état. Jamais écrit en simulation. Voir [§8.5](#85-journal-dexécution). |
| `--exclude` | `REGEXP` | Exclut du tri les fichiers/dossiers dont le chemin relatif à `SOURCE` correspond. Répétable. Voir [§3](#exclusions). |
| `-p, --dashboard` | | Progression et bilan par destination, sans log par fichier. |
| `--name-only` | | Cherche uniquement dans le nom. Incompatible avec `--content-only`. |
| `--content-only` | | Cherche uniquement dans le contenu texte. |
| `--flat` | | Ne conserve pas les sous-dossiers de `SOURCE`. |
| `-c, --compress` | | Convertit images en WebP et audio en OGG. Voir [§7](#7-compression---compress). |
| `--audio-bitrate` | `BITRATE` | Avec `--compress` : débit audio cible, `64k` (kbit/s) ou `64000` (bit/s), de `6k` à `510k`. Défaut `192k`. Voir [§7](#7-compression---compress). |
| `--audio-vbr` | `off`\|`on`\|`constrained` | Avec `--compress` : mode de débit variable d'Opus. Défaut : celui de libopus (`on`). |
| `--audio-compression-level` | `0`–`10` | Avec `--compress` : effort d'encodage Opus (vitesse ↔ qualité à débit égal). **Ce n'est pas un pourcentage de réduction de taille.** Défaut : celui de libopus. |
| `--audio-channels` | `1`\|`2` | Avec `--compress` : nombre de canaux de sortie. Défaut : ceux de la source. |
| `--keep-originals` | | Avec `--compress` : conserve l'original à sa place (aucune économie d'espace) ; la conversion devient annulable par `undo`. Voir [§7](#7-compression---compress). |
| `--report` | `FICHIER` | Écrit le rapport d'exécution en JSON. Voir [§8](#8-rapport-dexécution). |
| `--config` | `FICHIER` | Lance le tri (ou `undo`, `clean`) décrit par un fichier JSON, qui fournit des valeurs par défaut : les options de la ligne de commande les surchargent (précédence et limites : [§4.1](#41-fichier-json---config)). |
| `clean` | `[JOURNAL]` | Sous-commande : supprime les originaux conservés par `--keep-originals`. Voir [§8.7](#87-supprimer-les-originaux-conservés-sort-files-clean). |
| `undo` | `[JOURNAL]` | Sous-commande : annule une exécution à partir de son journal. Voir [§8.6](#86-annuler-un-tri-sort-files-undo). |
| `--completions` | `SHELL` | Affiche le script de complétion et quitte. |
| `-h, --help` | | Aide. |

Contraintes sur les chaînes : `CHAINE` et `DOSSIER` ne doivent être ni vides ni multilignes. Les `CHAINE` sont des **expressions régulières** (voir [§5](#5-recherche--nom-contenu-casse-et-expressions-régulières)) : pour un caractère spécial littéral, l'échapper (`\.`).

Ancienne syntaxe, toujours acceptée :

```sh
sort-files [options] SOURCE DESTINATION     # équivaut à --source SOURCE --destination DESTINATION
```

### 4.1 Fichier JSON (`--config`)

`sort-files --config tri.json` exécute l'action décrite par le fichier, avec les mêmes validations que la ligne de commande. Le fichier fournit des **valeurs par défaut** ; la ligne de commande les **surcharge**. Chaque option de la ligne de commande a sa clé JSON (voir le tableau ci-dessous) ; un test automatique garantit cette parité, et un autre que chaque option surcharge bien le fichier.

##### Précédence : la ligne de commande l'emporte sur le fichier

1. Seule une option **explicitement passée** surcharge ; les autres gardent la valeur du fichier (les valeurs par défaut de la CLI, comme `--format text`, n'écrasent jamais le fichier).
2. `--rule` et `--rule-not` **complètent** les règles du fichier : elles passent **avant**, dans l'ordre de la ligne de commande, et la première règle satisfaite gagne.
3. `--exclude` **s'ajoute** aux exclusions du fichier (cumul).
4. Les validations portent sur le résultat **fusionné** : mêmes messages et même code de sortie `2` qu'en ligne de commande seule.

```sh
sort-files --config tri.json -n                          # simule le tri décrit par le fichier
sort-files --config tri.json -p --on-conflict rename     # tableau de bord, conflits renommés
sort-files --config tri.json --rule urgent Prioritaire   # règle testée avant celles du fichier
sort-files --config tri.json --exclude '^cache/'         # exclusion ajoutée à celles du fichier
sort-files --config undo.json -n                         # simule l'annulation décrite par le fichier
```

**Limites**

- Un drapeau (`-n`, `-i`, `-p`, `--flat`, `-c`…) ne peut qu'**activer** : il ne désactive pas une valeur `true` du fichier. Pour obtenir le comportement inverse, retirer ou passer à `false` la clé dans le fichier.
- La syntaxe `SOURCE DESTINATION` et `--completions` sont refusées avec `--config`.
- Avec un fichier `undo` ou `clean`, seules `--journal`, `-n`, `--format` et `--quiet` surchargent le fichier ; toute option de tri (`--rule`, `--source`, `--compress`…) est refusée avec un message qui nomme la commande (code `2`, rien n'est touché).
- Une règle ou une exclusion du fichier ne peut pas être retirée depuis la ligne de commande.

**Tri** (`command` absent ou `"sort"`) — exemple complet :

```json
{
  "source": "Downloads",
  "destination": "Archives",
  "rules": [
    { "pattern": "tmp_", "folder": "Temporaires", "type": "rule-not" },
    { "pattern": "facture", "folder": "Admin/Factures" }
  ],
  "otherwise": "A_trier",
  "dry_run": false,
  "ignore_case": true,
  "name_only": false,
  "content_only": false,
  "flat": false,
  "exclude": ["\\.tmp$", "^cache/"],
  "compress": true,
  "keep_originals": true,
  "audio_bitrate": "64k",
  "audio_vbr": "off",
  "audio_compression_level": 10,
  "audio_channels": 2,
  "on_conflict": "rename",
  "report": "rapports/tri.json",
  "journal": "tri.jsonl",
  "verbose": 1,
  "quiet": false,
  "hide_unmatched": false,
  "dashboard": false,
  "format": "text"
}
```

**Annuler un tri** (`"command": "undo"`) — agit comme [`sort-files undo`](#86-annuler-un-tri-sort-files-undo) :

```json
{ "command": "undo", "journal": "tri.jsonl", "dry_run": true, "format": "text", "quiet": false }
```

**Supprimer les originaux conservés** (`"command": "clean"`) — agit comme [`sort-files clean`](#87-supprimer-les-originaux-conservés-sort-files-clean), mêmes clés que `undo` :

```json
{ "command": "clean", "journal": "tri.jsonl", "dry_run": true, "format": "text", "quiet": false }
```

Avec `undo` et `clean`, `journal` désigne le journal **à lire** (absent = le plus récent, comme en ligne de commande) ; avec le tri, c'est le journal **à écrire**.

#### Correspondance option CLI / clé JSON

| Option CLI | Clé JSON | Valeur | Remarque |
|---|---|---|---|
| (sous-commande `undo`, `clean`) | `command` | `sort` (défaut), `undo`, `clean` | Autre valeur refusée. |
| `-s, --source` | `source` | texte | |
| `-d, --destination` | `destination` | texte | |
| `-r, --rule` / `--rule-not` | `rules` | tableau **ordonné** de `{ "pattern", "folder", "type" }` | `type` : `rule` (défaut) ou `rule-not` ; la première règle satisfaite gagne. En CLI avec `--config` : placées **avant** celles du fichier. |
| `--otherwise` | `otherwise` | texte | |
| `-n, --dry-run` | `dry_run` | booléen | Aussi valable avec `undo` et `clean`. |
| `-i, --ignore-case` | `ignore_case` | booléen | |
| `--name-only` | `name_only` | booléen | Refusé avec `content_only`. |
| `--content-only` | `content_only` | booléen | Refusé avec `name_only`. |
| `--flat` | `flat` | booléen | |
| `--exclude` | `exclude` | tableau de motifs regex | Ordre conservé. En CLI avec `--config` : **ajoutées** à celles du fichier. |
| `-c, --compress` | `compress` | booléen | |
| `--keep-originals` | `keep_originals` | booléen | Exige `compress` (code `2` sinon). |
| `--audio-bitrate` | `audio_bitrate` | texte (`"64k"`) ou entier en bit/s | Exige `compress` (code `2` sinon). Défaut `192k`. |
| `--audio-vbr` | `audio_vbr` | `off`, `on`, `constrained` | Exige `compress`. |
| `--audio-compression-level` | `audio_compression_level` | entier de 0 à 10 | Exige `compress`. Effort d'encodage, pas un taux de réduction. |
| `--audio-channels` | `audio_channels` | `1` ou `2` | Exige `compress`. |
| `--on-conflict` | `on_conflict` | `skip` (défaut), `rename`, `overwrite-older` | Casse respectée. |
| `--report` | `report` | chemin | Mêmes validations de chemin que la CLI. |
| `--journal` | `journal` | chemin | Mêmes validations que la CLI (tri) ; journal à lire (`undo`, `clean`). |
| `-v, -vv` | `verbose` | entier de 0 à 255 | `1` = `-v`, `2` = `-vv` ; refusé avec `quiet`. |
| `--quiet` | `quiet` | booléen | Distinct de `hide_unmatched`. Aussi valable avec `undo` et `clean`. |
| `-q, --hide-unmatched` | `hide_unmatched` | booléen | Distinct de `quiet`. |
| `-p, --dashboard` | `dashboard` | booléen | Refusé avec `format: "json"`. |
| `--format` | `format` | `text` (défaut), `json` | Aussi valable avec `undo` et `clean`. |

Sans équivalent JSON : `--config` lui-même, `--completions`, `-h, --help` et l'ancienne syntaxe `SOURCE DESTINATION` (remplacée par `source` et `destination`).

#### Règles de validation

- Les booléens valent `false` par défaut ; une valeur du mauvais type est refusée.
- Toute clé inconnue est refusée. Avec `undo` ou `clean`, une clé propre au tri (`source`, `rules`, `compress`…) est refusée avec un message dédié.
- Les chemins relatifs sont relatifs au **dossier courant**, pas au fichier JSON ; `~` n'est pas développé (le shell ne le fait pas dans un fichier). Les valeurs texte doivent être non vides et sur une seule ligne.
- Les combinaisons interdites en ligne de commande le sont aussi dans le fichier (`name_only` + `content_only`, `keep_originals` sans `compress`, `verbose` + `quiet`, `format: "json"` + `dashboard`).
- JSON invalide, fichier introuvable, clé inconnue ou type erroné : message en français, code de sortie `2`.

---

## 5. Recherche : nom, contenu, casse et expressions régulières

- **Par défaut** : la chaîne est cherchée dans le nom, puis dans le contenu.
- `--name-only` : nom seulement. Aucune lecture de contenu (rapide).
- `--content-only` : contenu seulement.
- `-i` : insensible à la casse (nom et contenu, Unicode).

Le **nom** s'entend comme le nom du fichier **et** les noms des dossiers qui le séparent de `SOURCE` (chemin relatif à `SOURCE`). Chaque composant est testé séparément : une chaîne ne peut pas chevaucher un `/`.

Le **contenu** est lu seulement si le fichier est **texte** : un fichier contenant un octet nul (`\0`) dans ses 8 premiers Ko est considéré **binaire** et jamais fouillé. Conséquences :

- PDF, DOCX, images, audio, archives : seul le **nom** compte ;
- la regexp est testée **ligne par ligne** (fins de ligne `\n` et `\r\n` retirées) : `^` et `$` valent par ligne, et une regexp ne peut pas couvrir plusieurs lignes ; une ligne de plus de 1 Mo est découpée en morceaux ;
- une erreur de lecture avant classement n'entraîne **jamais** de déplacement : le fichier est signalé en erreur et reste en place.

### Expressions régulières

> **Changement incompatible.** Les règles étaient auparavant des sous-chaînes littérales. Elles sont maintenant des expressions régulières : `.`, `+`, `(`, `)`, `[`, `]`, `{`, `}`, `|`, `^`, `$`, `*`, `?` et `\` ont un sens spécial. Pour les chercher tels quels, les échapper (`'\.pdf$'` et non `'.pdf'`). Les chaînes alphanumériques simples (`facture`, `cof2`) fonctionnent comme avant.

Syntaxe : celle du crate Rust [`regex`](https://docs.rs/regex/#syntax) (proche de PCRE, sans références arrière ni lookaround ; temps de recherche linéaire, pas de risque d'explosion exponentielle). Une expression invalide est refusée avant tout traitement (code de sortie 2).

Mémo :

| Motif | Signification |
|---|---|
| `abc` | contient « abc » |
| `^abc` / `abc$` | commence / finit par « abc » (par composant du chemin ou par ligne de contenu) |
| `a.c` | `a`, n'importe quel caractère, `c` |
| `a*` `a+` `a?` | 0 ou plus / 1 ou plus / 0 ou 1 `a` |
| `\d` `\w` `\s` | chiffre / caractère de mot / espace |
| `[a-z]` `[^0-9]` | un caractère dans / hors de l'ensemble |
| `a{4}` `\d{2,4}` | répétitions exactes / bornées |
| `cof2` ou `tor2` (alternance) | l'un ou l'autre : écrire `cof2`, une barre verticale, `tor2` |
| `(?i)` | insensible à la casse pour la suite du motif (ou utiliser `-i`) |
| `\.` | un point littéral |

Pensez à mettre le motif entre **guillemets simples** pour que le shell ne l'interprète pas (`'^facture_\d{4}\.pdf$'`).

Exemples :

```sh
# Factures nommées facture_AAAA.pdf uniquement
sort-files -s ~/Vrac -r '^facture_\d{4}\.pdf$' ~/Admin/Factures

# Deux jeux de mots-clés dans une seule règle
sort-files -s ~/Vrac -i -r 'cof2|tor2' ~/JdR

# Images par extension
sort-files -s ~/Vrac -r '\.(png|jpe?g|tiff?)$' ~/Images

# Fichiers texte dont une ligne commence par TODO
sort-files -s ~/Notes --content-only -r '^TODO\b' ~/Notes/A_faire
```

---

## 6. Destinations et arborescence

- `DOSSIER` peut être **absolu** ou **relatif**.
- Un `DOSSIER` relatif est résolu depuis `--destination` si fourni, sinon depuis le dossier courant.
- Un `DOSSIER` absolu ignore `--destination`.
- Les dossiers manquants sont créés **uniquement lors d'un déplacement réel** (jamais en simulation).
- Par défaut, l'arborescence d'origine est reproduite sous le dossier de destination :

  ```
  SOURCE/2023/janvier/facture.pdf   -->   DOSSIER/2023/janvier/facture.pdf
  ```

- Avec `--flat`, tous les fichiers sont posés directement dans `DOSSIER` :

  ```
  SOURCE/2023/janvier/facture.pdf   -->   DOSSIER/facture.pdf
  ```

  Attention : avec `--flat`, deux fichiers de même nom provenant de sous-dossiers différents entrent en **conflit** (le second reste en place).

- `SOURCE` et les dossiers de destination ne doivent **pas être imbriqués** (ni l'un dans l'autre, ni identiques). Toutes les destinations sont validées **avant** le premier déplacement ; en cas de problème, rien n'est déplacé.
- Un dossier de destination bloqué par un fichier ou un lien symbolique est refusé.

---

## 7. Compression (`--compress`)

Au lieu de simplement déplacer, l'outil **change le format** des images et de l'audio pour gagner de la place.

| Type | Extensions source | Format final | Méthode |
|---|---|---|---|
| Image | `png`, `jpg`, `jpeg`, `tif`, `tiff` | `.webp` | WebP **sans perte** (`cwebp -lossless`) |
| Audio | `mp3`, `wav`, `flac`, `m4a`, `aac`, `aif`, `aiff`, `wma`, `opus`, `ogg` | `.ogg` | Opus dans un conteneur Ogg (`ffmpeg`, libopus), 192 kbit/s par défaut, configurable (voir ci-dessous) |
| Autres | texte, PDF, DOCX, etc. | inchangé | déplacement simple |

Les extensions sont reconnues sans tenir compte de la casse. Ne sont **pas** converties : `gif` (animations), `webp`, `bmp`.

Règles de fonctionnement :

1. La conversion écrit d'abord dans un **fichier temporaire** (`.nom.sortfiles-tmp.ext`) du dossier cible.
2. Si le résultat est **plus petit** que l'original : il devient la cible, puis l'**original est supprimé**.
3. Si le résultat est **plus gros ou égal** (ex. JPG converti en WebP sans perte) : le temporaire est jeté et l'original est **déplacé tel quel**. Il est compté comme « conservé tel quel ».
4. Si la conversion échoue (fichier corrompu, outil en erreur) : la source reste intacte, l'erreur est détaillée dans le rapport.
5. Les contrôles de conflit portent sur le **nom converti** (`photo.png` → `photo.webp`).

**`--keep-originals`.** Avec `--compress --keep-originals`, l'original **n'est ni déplacé ni supprimé** : il reste dans `SOURCE`, et le fichier converti est créé dans le dossier de destination (même gestion des conflits). Le bilan indique « gain aucun (originaux conservés) », `octets_economises` vaut `0` et `totaux.originaux_conserves` compte les conversions concernées. L'option exige `--compress` (code `2` sinon) et double l'espace utilisé ; relancer le même tri reconvertira les originaux restés en place (conflit, ou suffixe avec `--on-conflict rename`).

Pour supprimer les originaux plus tard, en 2 temps, utiliser `sort-files clean` ([§8.7](#87-supprimer-les-originaux-conservés-sort-files-clean)).

> ⚠️ **Sans `--keep-originals`, une conversion n'est pas annulable** : l'original est supprimé et `sort-files undo` ne peut pas le restaurer (`[NON ANNULABLE]`). Avec l'option, `undo` retire le fichier converti (voir [§8.6](#86-annuler-un-tri-sort-files-undo)).

#### Compression audio : débit, VBR, effort, canaux

Le format de sortie est toujours **Opus (codec) dans Ogg (conteneur)**, extension `.ogg`. Trois notions distinctes :

- le **débit cible** (`--audio-bitrate`) est le principal levier de réduction du poids ;
- le **mode VBR** (`--audio-vbr`) règle la façon dont le débit varie autour de la cible (`off` = débit constant) ;
- l'**effort de compression** (`--audio-compression-level`, 0–10) règle le temps de calcul passé par l'encodeur pour la qualité à débit égal : ce n'est **pas** un pourcentage de réduction de taille.

Sans ces options, le comportement reste celui des versions précédentes (192 kbit/s, réglages libopus). Les options `--audio-*` exigent `--compress` (code `2` sinon).

```sh
sort-files --source assets/musics --name-only --ignore-case \
  --rule '\.(opus|ogg|mp3|wav|flac)$' ~/Downloads/musics-optimized \
  --compress --audio-bitrate 64k --audio-vbr off --audio-compression-level 10 \
  --audio-channels 2 --keep-originals --dashboard
```

Chaque fichier audio est d'abord **examiné** (`ffprobe`) : l'extension ne présume ni du codec ni du conteneur. Stratégie retenue :

| Source | Condition | Action |
|---|---|---|
| `.ogg` / `.opus` déjà Opus dans Ogg | débit ≤ cible + 10 % et canaux conformes | `.ogg` : **déplacé tel quel** (« déjà optimisé », aucune perte) ; `.opus` : **remuxé** vers `.ogg` sans réencodage (`-c:a copy`) |
| tout autre cas (MP3, WAV, FLAC, Ogg Vorbis, Opus plus lourd que la cible…) | | **réencodé** en Opus au débit demandé |

Si le réencodage n'est pas plus petit que l'original, l'original est déplacé tel quel ; pour un `.opus` dont le flux est déjà Opus/Ogg, un remuxage sans perte vers `.ogg` est alors tenté en priorité (accepté s'il n'excède pas l'original de plus de 1 %). Sinon, l'original est conservé avec son extension d'origine et un **avertissement** est émis. Un remuxage n'est pas une compression : il ne garantit aucune économie significative.

Tailles indicatives (valeurs **théoriques**, calculées à débit constant, hors surcoût du conteneur) :

| Débit | Taille pour 1 heure | Taille pour 4 heures |
|---|---:|---:|
| 192 kbit/s | 86,4 Mo | 345,6 Mo |
| 128 kbit/s | 57,6 Mo | 230,4 Mo |
| 96 kbit/s | 43,2 Mo | 172,8 Mo |
| 64 kbit/s | 28,8 Mo | 115,2 Mo |
| 48 kbit/s | 21,6 Mo | 86,4 Mo |
| 32 kbit/s | 14,4 Mo | 57,6 Mo |

> ⚠️ **Réencoder un format déjà avec perte (MP3, AAC, Opus, Vorbis…) dégrade encore la qualité**, et chaque nouvelle passe cumule les pertes. Conserver les originaux (`--keep-originals`) et ne réencoder qu'une fois, depuis la meilleure source disponible. Réencoder un Opus à un débit plus élevé que le sien n'améliore rien et alourdit le fichier.

Le bilan (`COMPRESSION AUDIO` du dashboard et objet `audio` du rapport JSON) indique fichiers réencodés, remuxés, déjà optimisés, ignorés, en erreur, tailles avant/après **mesurées** et paramètres d'encodage. En simulation, aucune taille n'est estimée. Avec `--keep-originals`, la réduction porte sur les fichiers produits mais **l'espace disque économisé reste nul** tant que les originaux ne sont pas supprimés (`sort-files clean`).

À savoir :

- L'image WebP est **sans perte** visuelle ; l'audio est **avec perte** (tout OGG l'est) mais à un débit élevé. La conversion d'un MP3 ou d'un AAC (déjà avec perte) vers Opus est un **transcodage avec perte vers avec perte**.
- Si l'audio doit rester strictement sans perte, ne pas utiliser `--compress` sur ces fichiers.
- Un `.ogg` Opus est lu par les lecteurs récents ; de très vieux lecteurs peuvent ne pas le décoder.
- Hors simulation, `cwebp`, `ffmpeg` et `ffprobe` doivent être présents dans le `PATH`, sinon l'outil s'arrête avant tout traitement (code 2). En simulation, ils ne sont pas requis.
- La conversion est séquentielle.
- Le classement (règles) se fait sur le fichier **d'origine**, avant conversion.
- En simulation, les lignes sont suffixées `(converti)` et le gain n'est pas calculable (affiché `—`).

---

## 8. Rapport d'exécution

### 8.1 Mode ligne à ligne (par défaut)

Un message par fichier :

| Préfixe | Signification |
|---|---|
| `[DEPLACE] src -> cible` | fichier déplacé |
| `[CONVERTI] src -> cible (-X%)` | converti puis déplacé, avec le gain |
| `[DRY-RUN] src -> cible` | déplacement prévu en simulation (`(converti)` si conversion) |
| `[NON CLASSE] chemin` | aucune règle satisfaite (masquable avec `-q`) |
| `[CONFLIT]` / `[ERREUR]` | détails sur la sortie d'erreur : source, cible, cause |

Suivi d'un bilan :

```
Bilan : 9 fichiers déplacés, 0 non classés, 0 conflits, 0 erreurs.
Durée : 0,2 s (42,4 fich./s) · Volume : 308,5 Ko
Compression : 3 convertis, 2 conservés tels quels, gain −70 % · 184,4 Ko

PAR TYPE
png               2      4,9 Ko
...
```

### 8.2 Tableau de bord (`-p, --dashboard`)

Remplace les logs individuels par :

- une barre de progression et le nombre de fichiers analysés ;
- des cartes : fichiers déplacés (ou prévus), non classés, conflits, erreurs, **volume traité**, **durée et débit**, et **gain de compression** avec `--compress` ;
- un **bilan par destination** : nombre de fichiers, conflits, erreurs, volume (et convertis / conservés avec `--compress`) ;
- les sections **PAR TYPE** (top 5 des extensions : nombre et volume), **NON CLASSÉS PAR TYPE**, **MEILLEURS GAINS** (top 5 de la compression) ;
- avec `--compress` et de l'audio : une section **COMPRESSION AUDIO** (voir [§7](#7-compression---compress)) et, le cas échéant, **AVERTISSEMENTS** ;
- en fin d'exécution, les **détails des conflits et des erreurs** (source, cible, cause).

Rendu :

- dans un vrai terminal : tableau de bord ratatui animé ;
- terminal trop petit, `NO_COLOR` défini, `TERM=dumb` ou sortie redirigée (`| cat`, fichier) : repli en **texte** avec progression par paliers de 10 %.

Le mode dashboard compte d'abord les fichiers (liste en mémoire). Si l'inventaire est incomplet, il s'arrête sans rien déplacer.

### 8.3 Export JSON (`--report FICHIER`)

```sh
sort-files -s ~/Downloads --otherwise ~/Tri -c -p --report ~/rapports/tri-2026-11-29.json
```

Contenu :

```jsonc
{
  "version": 1,
  "mode": "reel",                  // ou "simulation"
  "source": "/Users/moi/Downloads",
  "compression": true,
  "duree_s": 12.4,
  "debit_fichiers_par_s": 84.2,
  "totaux": { "analyses": 1044, "deplaces": 980, "non_classes": 60, "exclus": 0, "renommes": 0, "remplaces": 0, "conflits": 2, "erreurs": 2,
              "octets_source": 0, "octets_finaux": 0, "convertis": 0,
              "conserves_tels_quels": 0, "octets_economises": 0, "dossiers_supprimes": 0 },
  "destinations": [ { "dossier": "Factures", "deplaces": 54, "octets_source": 0, "octets_finaux": 0, "...": "..." } ],
  "par_type": [ { "extension": "pdf", "fichiers": 120, "octets": 0 } ],
  "non_classes_par_type": [ { "extension": "xyz", "fichiers": 3 } ],
  "meilleurs_gains": [ { "fichier": "/chemin/s.wav", "avant": 264678, "apres": 79601 } ],
  "conflits": [ { "source": "...", "cible": "...", "cause": "..." } ],
  "erreurs":  [ { "source": "...", "cible": null, "cause": "..." } ],
  "renommes": [ { "source": "...", "cible": "..." } ],
  "remplaces": [ { "source": "...", "cible": "...", "sauvegarde": "/chemin/run.jsonl.backups/000001-a.txt" } ]
}
```

Règles de l'option :

- le fichier ne doit **pas exister** (jamais d'écrasement) ;
- son dossier parent doit exister ;
- il ne doit **pas se trouver dans `SOURCE`** ;
- ces trois points sont vérifiés **avant** tout traitement ;
- le rapport est aussi produit en simulation.

Lecture rapide avec `jq` :

```sh
jq '.totaux' rapport.json
jq '.erreurs[] | {source, cause}' rapport.json
```

### 8.4 Niveaux de verbosité et format JSON

**Flux** : les actions (`[DEPLACE]`, `[CONVERTI]`, `[DRY-RUN]`, `[NON CLASSE]`) et le bilan vont sur **stdout** ; les conflits et erreurs vont **toujours sur stderr** (y compris les détails de fin du dashboard). L'ordre relatif entre les deux flux n'est pas garanti.

| Option | Effet |
|---|---|
| (défaut) | Une ligne par action, puis le bilan. |
| `-v` | Ajoute ` [règle : --rule 'motif']` (ou `--rule-not`, `--otherwise`) en fin de ligne. Le format par défaut n'est pas modifié. |
| `-vv` | Ajoute en plus ` [portée : nom\|contenu\|nom et contenu]` et, pour un non-classé, ` [aucune règle satisfaite]`. |
| `--quiet` | Supprime les lignes d'action ; il reste le bilan (stdout) et les conflits/erreurs (stderr). |
| `-q, --hide-unmatched` | Inchangé : masque seulement les `[NON CLASSE]`. |

`--format json` écrit sur stdout **une ligne JSON par action** et rien d'autre (pas de bilan texte ; le code de sortie reste significatif). Les conflits et erreurs restent en texte sur stderr. `-q` masque aussi les non-classés en JSON, `--quiet` supprime toutes les lignes d'action. Les chemins non UTF-8 sont convertis avec perte.

```json
{"action":"deplace","source":"/src/facture.txt","cible":"/dest/A/facture.txt","regle":{"type":"rule","motif":"facture"},"resultat":"ok"}
{"action":"non_classe","source":"/src/zzz.txt","cible":null,"regle":null,"resultat":"non_classe"}
```

| Clé | Valeurs |
|---|---|
| `action` | `deplace`, `converti`, `simule` (`--dry-run`), `non_classe` |
| `source`, `cible` | chemins ; `cible` est `null` pour un non-classé |
| `regle` | `{"type":"rule"\|"rule-not","motif":"…"}`, `{"type":"otherwise"}` ou `null` |
| `resultat` | `ok`, `simule`, `non_classe` |

```sh
sort-files -s ~/Downloads -r facture Factures --format json | jq -r 'select(.action=="deplace") | .cible'
```

---

### 8.5 Journal d'exécution

Chaque exécution **réelle** écrit un journal durable des opérations réussies. Il n'est **jamais** créé avec `-n`.

**Emplacement.** Par défaut : `$XDG_STATE_HOME/sort-files/journals/`, sinon `$HOME/.local/state/sort-files/journals/` (dossier créé à la demande), fichier `sortfiles-AAAAMMJJ-HHMMSS-<pid>.jsonl` (heure UTC). `--journal FICHIER` choisit un autre chemin : le fichier ne doit pas exister, son dossier parent doit exister, il ne doit pas être dans `SOURCE` (code `2` sinon, avant tout traitement). Le fichier est créé en mode `0600` (il contient des chemins complets).

**Format JSONL** : un objet JSON par ligne.

```jsonc
{"type":"debut","version":1,"horodatage":"2026-11-29T10:00:00Z","outil_version":"0.1.0",
 "source":"/Users/moi/Downloads","destination":"/Users/moi","compression":false,"on_conflict":"skip"}
{"type":"operation","operation":"deplace","resultat":"ok",   // ou "converti"
 "source":"/Users/moi/Downloads/a.pdf","cible":"/Users/moi/Factures/a.pdf",  // chemins absolus, cible réellement écrite
 "taille_source":1204,"taille_cible":1204,
 "empreinte_source":"<sha256>","empreinte_cible":"<sha256>",
 "renomme":false,        // true si --on-conflict rename a suffixé la cible
 // "remplace":{"sauvegarde":"…/run.jsonl.backups/000001-a.txt","taille":3,"empreinte":"<sha256>"}
 //   (clé présente seulement si --on-conflict overwrite-older a remplacé une cible plus ancienne)
 "reversible":true}      // false pour une conversion
{"type":"fin","horodatage":"2026-11-29T10:00:03Z",
 "totaux":{"deplaces":1,"renommes":0,"convertis":0,"conflits":0,"erreurs":0,"non_classes":3}}
```

- Seules les opérations **réussies** sont journalisées ; conflits et erreurs sont comptés dans la ligne `fin`.
- **Inversion.** Un déplacement s'inverse en déplaçant `cible` vers `source` (après contrôle de `empreinte_cible`). Une **conversion** (`--compress`) supprime l'original : `reversible` vaut `false`, le journal garde les empreintes mais l'original n'est pas restituable.
- **Robustesse à l'interruption.** Chaque ligne est écrite et synchronisée sur disque juste après l'opération. Après un arrêt brutal, le journal contient toutes les opérations déjà faites mais pas de ligne `fin` ; une dernière ligne tronquée est possible (coupure en plein écriture) et doit être ignorée par le lecteur.
- Empreintes SHA-256 : chaque fichier journalisé est relu une fois (coût I/O proportionnel au volume).
- Si l'écriture du journal échoue (disque plein…), l'erreur est signalée, le tri continue et le code de sortie est `1`.
- À la fin, `Journal écrit : <chemin>` est affiché (sur stderr avec `--format json`).

---

### 8.6 Annuler un tri (`sort-files undo`)

```sh
sort-files undo                      # annule l'exécution du journal le plus récent
sort-files undo ~/tri.jsonl          # annule le journal désigné
sort-files undo -n                   # simule l'annulation
```

| Option | Description |
|---|---|
| `JOURNAL` | Journal à annuler (défaut : le plus récent du dossier par défaut de [§8.5](#85-journal-dexécution), par date de modification). |
| `-n, --dry-run` | Affiche ce qui serait restauré ; rien n'est déplacé ni recréé. |
| `--format` `text`\|`json` | `json` : une ligne par fichier, `{"action","source","cible","detail"}` ; `action` vaut `restaure`, `simule`, `absent`, `modifie`, `conflit`, `non_annulable` ou `erreur`. |
| `--quiet` | N'affiche que le bilan et les problèmes. |

Les opérations sont rejouées **à l'envers** : chaque `cible` retourne vers sa `source` d'origine, et les dossiers d'origine supprimés par le tri sont **recréés** (avec les permissions par défaut). Pour chaque fichier :

- **cible absente** → rien n'est fait, `[ABSENT]` ;
- **empreinte SHA-256 différente** (fichier modifié depuis le tri) → fichier non touché, `[MODIFIE]` ;
- **source déjà occupée** → jamais d'écrasement, `[CONFLIT]` ;
- **remplacement (`overwrite-older`)** : après avoir remis la source en place, `undo` restaure l'ancienne cible depuis `<journal>.backups/` (`[CIBLE RESTAUREE]`). Si la sauvegarde est absente ou modifiée (`[SAUVEGARDE ABSENTE]`, `[SAUVEGARDE MODIFIEE]`), le fichier concerné n'est **pas** annulé (rien n'est touché) ; une cible modifiée depuis le tri reste `[MODIFIE]`. Une conversion sans `--keep-originals` reste `[NON ANNULABLE]`, mais le message indique où se trouve l'ancienne cible sauvegardée ;
- **conversion sans `--keep-originals`** → `[NON ANNULABLE]` : l'original a été supprimé, seul le fichier converti subsiste ;
- **conversion avec `--keep-originals`** → le fichier converti est **supprimé** (`[RETIRE]`) à condition que son empreinte soit inchangée **et** que l'original existe encore avec son empreinte d'origine ; sinon rien n'est supprimé : `[ORIGINAL ABSENT]`, `[ORIGINAL MODIFIE]`, `[MODIFIE]` ou `[ABSENT]`. Avec `-n`, `[DRY-RUN]` ; le bilan ajoute `N convertis retirés` (ou `à retirer`).

Le journal n'est jamais modifié. Relancer `undo` sur le même journal est sans danger : tout est alors rapporté `[ABSENT]`. Une dernière ligne tronquée du journal est ignorée ; toute autre anomalie (version inconnue, ligne invalide) arrête l'annulation avant tout déplacement (code `2`). Les problèmes sont écrits sur stderr (sauf avec `--format json`, où tout est sur stdout). Code de sortie : `0` si tout est restauré (ou simulé), `1` s'il reste des fichiers non restaurés, des conversions ou des erreurs, `2` si le journal est introuvable ou invalide.

> `undo` est reconnu comme **premier argument**. Pour trier un dossier littéralement nommé `undo` avec la syntaxe historique, écrire `--source undo`.

---

### 8.7 Supprimer les originaux conservés (`sort-files clean`)

Tri en **2 temps** : d'abord créer la nouvelle version sans rien supprimer, puis supprimer les originaux une fois le résultat validé.

```sh
# 1. Convertir en gardant les originaux ; le journal sert de rapport
sort-files -s ~/Photos -d ~/Archives -c --keep-originals -r '\.png$' Images --journal ~/photos.jsonl
# 2a. Vérifier les fichiers convertis, puis simuler et supprimer les originaux
sort-files clean ~/photos.jsonl -n
sort-files clean ~/photos.jsonl
# 2b. ... ou abandonner : retirer les fichiers convertis
sort-files undo ~/photos.jsonl
```

`sort-files clean [JOURNAL] [-n] [--format json] [--quiet]` relit le journal (le plus récent par défaut, comme `undo`). Pour chaque conversion faite avec `--keep-originals`, l'**original** n'est supprimé que si le fichier converti **et** l'original ont toujours l'empreinte SHA-256 journalisée :

- `[SUPPRIME]` : les deux empreintes sont conformes, l'original est supprimé ;
- `[CONVERTI ABSENT]` / `[CONVERTI MODIFIE]` : l'original est conservé (il serait sinon la seule copie) ;
- `[ORIGINAL MODIFIE]` : l'original a changé depuis le tri, il est conservé ;
- `[DEJA NETTOYE]` : l'original a déjà été supprimé (relancer `clean` est sans danger).

Les déplacements simples et les conversions faites **sans** `--keep-originals` sont ignorés. Après suppression, les dossiers d'origine **vidés** sont supprimés (jamais `SOURCE`, jamais un dossier non vide). Le journal n'est jamais modifié. Code de sortie : `0` si tout est nettoyé (ou simulé), `1` si au moins un original est conservé pour anomalie ou en cas d'erreur, `2` si le journal est introuvable ou invalide.

> ⚠️ La suppression d'un original est **définitive**. Lancer d'abord `-n` et contrôler les fichiers convertis. Après `clean`, `sort-files undo` ne peut plus que signaler `[ORIGINAL ABSENT]` : les fichiers convertis sont conservés.

---

## 9. Codes de sortie

| Code | Signification |
|---|---|
| `0` | tout s'est bien passé (les non classés et les fichiers renommés par `--on-conflict rename` ou remplacés par `--on-conflict overwrite-older` ne sont **pas** une erreur) |
| `1` | au moins un **conflit** ou une **erreur** ; ou parcours / écriture du rapport incomplet |
| `2` | (`undo` / `clean` : journal introuvable ou invalide) arguments invalides, source ou destination invalide, outil de compression manquant, chemin de rapport ou de journal refusé |

Exemple d'usage dans un script :

```sh
sort-files -s ~/Downloads --otherwise ~/Tri -q || echo "Des fichiers n'ont pas pu être traités"
```

---

## 10. Exemples

**Classer par mot-clé, sans tenir compte de la casse, avec tableau de bord :**

```sh
sort-files -i -q -p --source ~/Downloads \
    --rule 'cof2' ~/Documents/JdR/COF2 \
    --rule 'tor2' ~/Documents/JdR/'The One Ring'/Documents
```

**À plat, destinations relatives à une racine, avec dossier de repli :**

```sh
sort-files -s ~/Downloads -d ~/Archives --flat \
    -r 'facture' 'Admin/Factures' --otherwise 'A_trier'
```

**Chercher seulement dans les noms (rapide, pas de lecture du contenu) :**

```sh
sort-files -s ~/Vrac --name-only -i -r 'vacances' ~/Photos/Vacances
```

**Chercher seulement dans le contenu de fichiers texte :**

```sh
sort-files -s ~/Notes --content-only -r 'TODO' ~/Notes/A_faire
```

**Règle négative : tout ce qui ne mentionne pas « brouillon » va dans « Final » :**

```sh
sort-files -s ~/Textes -i --rule-not 'brouillon' ~/Textes/Final
```

**Mélange ordonné (la première règle satisfaite gagne) :**

```sh
sort-files -s ~/Textes \
    --rule 'urgent' ~/Textes/Urgent \
    --rule-not 'archive' ~/Textes/Courant \
    --otherwise ~/Textes/Archives
```

**Trier et compresser les médias, avec rapport JSON :**

```sh
sort-files -s ~/Camera -d ~/Médiathèque -c -p \
    --report ~/rapports/media.json \
    --rule '\.png$' Images --rule '\.wav$' Sons --otherwise Divers
```

**Vérifier un plan sans rien toucher, puis exporter ses résultats :**

```sh
sort-files -n -p -s ~/Downloads --otherwise ~/Tri --report /tmp/plan.json
```

**Ancienne syntaxe positionnelle :**

```sh
sort-files --otherwise Divers ~/Source ~/Destination
```

---

## 11. Sécurité et garanties

- **Pas d'écrasement sans sauvegarde.** Avec `--on-conflict overwrite-older`, une cible n'est remplacée que si elle est strictement plus ancienne **et** après sauvegarde réussie dans `<journal>.backups/` ; si le déplacement échoue ensuite, elle est remise en place. Sinon, la cible est réservée par création exclusive (`create_new`) avant le déplacement. Si elle existe déjà, ou apparaît entre-temps, c'est un **conflit** et la source reste en place ; avec `--on-conflict rename`, le fichier prend à la place un suffixe libre, sans jamais remplacer l'existant.
- **Journal jamais écrasé, écrit opération par opération.** Voir [§8.5](#85-journal-dexécution).
- **Annulation prudente.** `undo` ne touche jamais un fichier absent ou modifié (contrôle d'empreinte), n'écrase jamais une source existante et ne supprime rien, sauf un fichier converti (`--keep-originals`) vérifié par empreinte, original intact. Voir [§8.6](#86-annuler-un-tri-sort-files-undo).
- **Nettoyage prudent.** `clean` ne supprime un original que si le fichier converti et l'original ont encore leur empreinte journalisée ; sans converti valide, l'original n'est jamais touché. Voir [§8.7](#87-supprimer-les-originaux-conservés-sort-files-clean).
- **Pas de suppression sans cible valide.** Avec `--compress`, l'original n'est supprimé qu'après écriture complète du fichier converti, non vide et plus petit.
- **Lecture en échec = pas de déplacement.**
- **Suppression de dossiers.** Seuls les dossiers vidés par le tri sont supprimés, avec `remove_dir` (refuse tout dossier non vide) ; jamais `SOURCE`, jamais de contenu.
- **Liens symboliques et fichiers cachés.** Ceux de la source ne sont ni suivis ni touchés ; un dossier cible qui est (ou traverse) un lien symbolique ou un fichier est refusé.
- **Exclusions respectées.** Un fichier ou dossier exclu (`--exclude`, `.sortignore`) n'est ni lu, ni déplacé, ni supprimé ; un dossier exclu n'est même pas parcouru.
- **Validation préalable.** Toutes les destinations sont contrôlées avant le premier déplacement.
- **Entre volumes.** Si `rename` échoue car la destination est sur un autre disque, l'outil copie puis supprime la source.
- **Simulation fidèle.** `--dry-run` signale aussi les conflits entre deux fichiers visant la même cible.

Recommandation : lancer `-n` d'abord et garder une sauvegarde pour les opérations importantes, surtout avec `--compress` (l'original est supprimé).

---

## 12. Dépannage

| Message / symptôme | Cause et solution |
|---|---|
| `Indiquer --source SOURCE (voir --help).` | `--source` manquant. |
| `Indiquer au moins une règle ou --otherwise.` | ajouter `--rule …` ou `--otherwise …`. |
| `SOURCE inaccessible.` | le dossier n'existe pas ou n'est pas lisible. |
| `Destination invalide ou imbriquée avec SOURCE` | une destination est dans `SOURCE` (ou l'inverse). Choisir un dossier séparé. |
| `--compress nécessite cwebp …` / `… ffmpeg …` | installer l'outil ([§1.1](#11-prérequis)). |
| `Unknown encoder 'libopus'` dans une erreur | `ffmpeg` sans libopus : utiliser une build qui l'inclut (Homebrew et la plupart des distributions l'incluent). |
| `Expression régulière invalide « … »` | motif mal formé (parenthèse non fermée, `*` initial…) : corriger ou échapper le caractère (`\(`, `\.`). |
| `La cible existe déjà … source conservée.` | conflit : renommer l'un des fichiers, ne pas utiliser `--flat`, ou utiliser `--on-conflict rename`. |
| `Le fichier de rapport existe déjà` | choisir un nouveau nom pour `--report` ou supprimer l'ancien. |
| `Le fichier de rapport ne doit pas être dans SOURCE.` | écrire le rapport hors de `SOURCE`. |
| `Dossier cible bloqué (fichier ou lien symbolique)` | un chemin de destination traverse un fichier ou un lien. Corriger le chemin. |
| Le tableau de bord s'affiche en texte | terminal trop petit, `NO_COLOR`, `TERM=dumb` ou sortie redirigée. Normal. |
| Un fichier texte n'est pas trouvé par son contenu | il contient un octet nul dans ses 8 premiers Ko (considéré binaire) ; ou l'encodage diffère (UTF-16 par exemple) puisque la recherche est sur les octets. |
| `Erreurs de lecture avant classement` | permissions insuffisantes sur un fichier ; il reste en place. |

---

## 13. Développement

Structure :

```
src/
  main.rs      point d'entrée, validation des chemins et destinations
  cli.rs       arguments (clap), configuration, aide
  engine.rs    classement, déplacement, statistiques
  matcher.rs   recherche par expression régulière (nom puis contenu)
  convert.rs   conversion images / audio (cwebp, ffmpeg)
  report.rs    export JSON
  paths.rs     validation des dossiers
  scan.rs      inventaire des fichiers
  ui/          rendu : dashboard ratatui et repli texte
docs/tri_fichiers.sh   script bash d'origine
install.sh             compilation + lien dans ~/.bin
```

Commandes utiles :

```sh
cargo build                 # compilation debug
cargo test                  # tests unitaires + intégration (tests/)
cargo build --release       # binaire optimisé
./scripts/check.sh          # tout ce que fait la CI (build, tests, fmt, clippy)
./target/debug/sort-files -n -s <dossier> --otherwise <dest>   # essai sans risque
```

Tests d'intégration (`tests/`) : le binaire est lancé sur des arborescences temporaires (`tests/common/mod.rs` fournit les helpers). Les scénarios `--compress` qui convertissent réellement des médias sont ignorés (message `SKIP`) si `cwebp` ou `ffmpeg` est absent du `PATH`.

Intégration continue : `.github/workflows/ci.yml` exécute build, `cargo test`, `cargo fmt --check` et `cargo clippy -D warnings` à chaque push et pull request.
