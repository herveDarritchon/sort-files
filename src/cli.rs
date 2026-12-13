//! Analyse des arguments (même syntaxe que `tri_fichiers.sh`) avec clap.

use crate::config_file::ConfigFile;
use crate::convert::{AudioOptions, Vbr};
use clap::builder::styling::{AnsiColor, Styles};
use clap::error::ErrorKind;
use clap::parser::ValueSource;
use clap::{ArgAction, ArgMatches, Command, CommandFactory, FromArgMatches, Parser};
use clap_complete::Shell;

const ABOUT: &str = "Parcourt SOURCE récursivement et déplace les fichiers ordinaires vers le \
répertoire de la première règle satisfaite. Les liens source ne sont pas suivis.";

const NOTES: &str = "\
Les CHAINE sont des expressions régulières (syntaxe du crate Rust « regex ») ; échapper
. + * ? ( ) [ ] { } | ^ $ \\ pour un caractère littéral (ex. '\\.pdf$').
Le nom est testé par composant du chemin relatif à SOURCE (^ et $ valent par composant) ;
le contenu texte est testé ligne par ligne (pas de regexp multiligne).
DOSSIER peut être absolu ou relatif au dossier courant (ou à --destination).
Les destinations absolues sont indépendantes de --destination.
Les dossiers manquants sont créés seulement lors du déplacement réel.
Par défaut, les sous-dossiers d'origine sont conservés sous DOSSIER.
Sans --otherwise, les fichiers non classés restent en place.
--dashboard compte les fichiers avant le traitement (liste en mémoire).
En mode dashboard, les fichiers non classés ne sont pas listés ;
les erreurs et conflits sont détaillés en fin de bilan (cause, source et cible).
Hors terminal, progression par paliers.
Les fichiers et dossiers cachés (nom commençant par « . ») sont ignorés ; les liens
symboliques ne sont pas suivis. Après un déplacement réel, les dossiers d'origine
vidés par le tri sont supprimés (jamais SOURCE, jamais un dossier non vide).
--config FICHIER lance le tri décrit par un fichier JSON ; les options données en ligne de commande
surchargent celles du fichier (avec undo/clean : seulement --journal, -n, --format, --quiet ; --rule et --rule-not passent avant les règles du fichier, --exclude s'ajoute à ses exclusions). Clés : source,
destination, rules (tableau ordonné de {\"pattern\", \"folder\", \"type\": \"rule\"|\"rule-not\"}),
otherwise, dry_run et les autres options (voir le README) ; \"command\": \"undo\" annule un tri,
\"clean\" supprime les originaux conservés (clés : journal, dry_run, format, quiet) ; chemins relatifs au dossier courant.
Les fichiers existants ne sont jamais volontairement écrasés.
SOURCE et les dossiers cibles ne doivent pas être imbriqués.
Les contenus binaires (PDF, Office, images, etc.) ne sont pas extraits.
Le nom d'un dossier correspondant à une règle entraîne les fichiers qu'il contient
(chemin relatif à SOURCE ; le nom de SOURCE lui-même est exclu).
La recherche textuelle porte sur les octets du fichier (littéral).
--compress : images (png, jpg, tiff) -> WebP sans perte, audio (mp3, wav, flac,
m4a, aac, aiff, wma, opus, ogg) -> OGG (Opus, 192 kbps par défaut) ; texte, PDF, DOCX etc. sont déplacés tels quels.
L'original est supprimé après conversion ; s'il est plus petit que le résultat, il est
simplement déplacé. mp3/jpg -> conversion avec perte vers avec perte. Exige cwebp, ffmpeg (libopus) et ffprobe.
--audio-bitrate (ex. 64k), --audio-vbr (off|on|constrained), --audio-compression-level (0-10, effort
de l'encodeur, pas un taux de réduction) et --audio-channels (1|2) règlent l'audio (avec --compress).
Un flux Opus/Ogg déjà conforme au débit demandé n'est pas réencodé (.opus : remuxé en .ogg).
--keep-originals (avec --compress) conserve l'original à sa place : aucune économie d'espace,
mais `sort-files undo` peut retirer les fichiers convertis. Sans elle, une conversion n'est pas annulable.
--report FICHIER écrit un rapport JSON (totaux, destinations, types, erreurs) ;
le fichier ne doit pas exister et ne doit pas se trouver dans SOURCE.
L'ancienne syntaxe [options] SOURCE DESTINATION reste acceptée.
`sort-files clean [JOURNAL] [-n]` supprime ensuite les originaux conservés par --keep-originals.
`sort-files undo [JOURNAL] [-n]` annule une exécution à partir de son journal
(voir `sort-files undo --help`) ; pour trier un dossier nommé « undo », écrire --source undo.

Exemples :
  sort-files -n -i -q -p --source ~/Downloads \\
      --rule 'cof2' ~/Documents/JdR/COF2 \\
      --rule 'tor2' ~/Documents/JdR/'The One Ring'/Documents

  sort-files -s ~/Downloads -d ~/Archives --flat \\
      -r 'facture' 'Admin/Factures' --otherwise 'A_trier'";

const STYLES: Styles = Styles::styled()
    .header(AnsiColor::Yellow.on_default().bold())
    .usage(AnsiColor::Yellow.on_default().bold())
    .literal(AnsiColor::Green.on_default().bold())
    .placeholder(AnsiColor::Cyan.on_default());

pub(crate) fn text(s: &str) -> Result<String, String> {
    if s.is_empty() {
        Err("La chaîne ne doit pas être vide.".into())
    } else if s.contains('\n') {
        Err("Les chaînes multilignes ne sont pas prises en charge.".into())
    } else {
        Ok(s.to_string())
    }
}

#[derive(Parser)]
#[command(
    name = "sort-files",
    about = ABOUT,
    after_help = NOTES,
    override_usage = "sort-files --source SOURCE [options] --rule CHAINE DOSSIER ...",
    styles = STYLES,
    disable_help_flag = true
)]
struct Cli {
    /// Afficher cette aide
    #[arg(short = 'h', long, action = ArgAction::Help)]
    help: Option<bool>,
    /// Répertoire à analyser (obligatoire)
    #[arg(short = 's', long, value_name = "SOURCE", value_parser = text)]
    source: Option<String>,
    /// Racine facultative des destinations relatives
    #[arg(short = 'd', long, value_name = "RACINE", value_parser = text)]
    destination: Option<String>,
    /// Simuler sans modifier source ni destination
    #[arg(short = 'n', long)]
    dry_run: bool,
    /// CHAINE présente dans le nom OU le texte
    #[arg(short = 'r', long = "rule", num_args = 2, value_names = ["CHAINE", "DOSSIER"],
          action = ArgAction::Append, value_parser = text)]
    rule: Vec<String>,
    /// CHAINE absente du nom ET du texte (si texte)
    #[arg(long = "rule-not", num_args = 2, value_names = ["CHAINE", "DOSSIER"],
          action = ArgAction::Append, value_parser = text)]
    rule_not: Vec<String>,
    /// Destination des fichiers sans règle satisfaite
    #[arg(long, value_name = "DOSSIER", value_parser = text)]
    otherwise: Option<String>,
    /// Ignorer la casse
    #[arg(short = 'i', long)]
    ignore_case: bool,
    /// Masquer les logs des fichiers non classés
    #[arg(short = 'q', long)]
    hide_unmatched: bool,
    /// Progression et bilan par destination, sans logs individuels
    #[arg(short = 'p', long)]
    dashboard: bool,
    /// Chercher uniquement dans le nom
    #[arg(long, conflicts_with = "content_only")]
    name_only: bool,
    /// Chercher uniquement dans le contenu textuel
    #[arg(long)]
    content_only: bool,
    /// Ne pas conserver les sous-dossiers de SOURCE
    #[arg(long)]
    flat: bool,
    /// Convertir images en WebP et audio en OGG (nécessite cwebp, ffmpeg)
    #[arg(short = 'c', long)]
    compress: bool,
    /// Avec --compress : conserver l'original à sa place (conversion annulable par undo)
    #[arg(long)]
    keep_originals: bool,
    /// Avec --compress : débit audio cible, ex. 64k ou 64000 (défaut : 192k)
    #[arg(long, value_name = "BITRATE", value_parser = text)]
    audio_bitrate: Option<String>,
    /// Avec --compress : mode de débit Opus : off, on ou constrained (défaut : celui de libopus)
    #[arg(long, value_name = "MODE", value_enum)]
    audio_vbr: Option<Vbr>,
    /// Avec --compress : effort d'encodage Opus de 0 à 10 (défaut : celui de libopus)
    #[arg(long, value_name = "LEVEL")]
    audio_compression_level: Option<u8>,
    /// Avec --compress : nombre de canaux de sortie, 1 ou 2 (défaut : ceux de la source)
    #[arg(long, value_name = "CHANNELS")]
    audio_channels: Option<u8>,
    /// Écrire le rapport d'exécution au format JSON (fichier inexistant)
    #[arg(long, value_name = "FICHIER", value_parser = text)]
    report: Option<String>,
    /// Niveau de détail : -v règle appliquée, -vv détails de décision
    #[arg(short = 'v', long, action = ArgAction::Count, conflicts_with = "quiet")]
    verbose: u8,
    /// N'afficher que le bilan et les erreurs
    #[arg(long)]
    quiet: bool,
    /// Format des lignes d'action : text (défaut) ou json (une ligne par action)
    #[arg(long, value_enum, default_value_t = Format::Text)]
    format: Format,
    /// Exclure du tri les chemins (relatifs à SOURCE) correspondant à REGEXP ; répétable
    #[arg(long, value_name = "REGEXP", action = ArgAction::Append, value_parser = text)]
    exclude: Vec<String>,
    /// Chemin du journal d'exécution JSONL (fichier inexistant ; défaut : dossier d'état)
    #[arg(long, value_name = "FICHIER", value_parser = text)]
    journal: Option<String>,
    /// Si la cible existe : skip (source conservée, défaut), rename (suffixe -1, -2…) ou
    /// overwrite-older (remplace une cible plus ancienne, sauvegardée pour undo)
    #[arg(long, value_enum, default_value_t = OnConflict::Skip)]
    on_conflict: OnConflict,
    /// Lancer l'action décrite par un fichier JSON ; les options de la ligne de commande le surchargent
    #[arg(long, value_name = "FICHIER", value_parser = text)]
    config: Option<String>,
    /// Générer le script de complétion pour un shell
    #[arg(long, value_name = "SHELL")]
    completions: Option<Shell>,
    /// Ancienne syntaxe : SOURCE DESTINATION
    #[arg(value_name = "SOURCE DESTINATION", hide = true)]
    positional: Vec<String>,
}

/// `sort-files undo` : annule une exécution à partir de son journal.
#[derive(Parser)]
#[command(
    name = "sort-files undo",
    about = "Annule une exécution : les fichiers déplacés retournent à leur emplacement d'origine \
(sans écraser ; fichier absent ou modifié = non touché et rapporté). Les conversions \
(--compress) ne sont pas annulables.",
    override_usage = "sort-files undo [JOURNAL] [options]",
    styles = STYLES,
    disable_help_flag = true
)]
struct UndoCli {
    /// Afficher cette aide
    #[arg(short = 'h', long, action = ArgAction::Help)]
    help: Option<bool>,
    /// Journal à annuler (défaut : le plus récent du dossier d'état)
    #[arg(value_name = "JOURNAL", value_parser = text)]
    journal: Option<String>,
    /// Simuler sans rien modifier
    #[arg(short = 'n', long)]
    dry_run: bool,
    /// Format des lignes : text (défaut) ou json (une ligne par fichier)
    #[arg(long, value_enum, default_value_t = Format::Text)]
    format: Format,
    /// N'afficher que le bilan et les problèmes
    #[arg(long)]
    quiet: bool,
}

#[derive(Clone, Debug)]
pub struct UndoConfig {
    pub journal: Option<String>,
    pub dry_run: bool,
    pub format: Format,
    pub quiet: bool,
}

/// `args[0]` = programme, puis les arguments qui suivent `undo`.
pub fn parse_undo(args: &[String]) -> Result<UndoConfig, clap::Error> {
    let cli = UndoCli::try_parse_from(args)?;
    Ok(UndoConfig {
        journal: cli.journal,
        dry_run: cli.dry_run,
        format: cli.format,
        quiet: cli.quiet,
    })
}

/// `sort-files clean` : supprime les originaux conservés par `--keep-originals`.
#[derive(Parser)]
#[command(
    name = "sort-files clean",
    about = "Supprime les originaux conservés par --compress --keep-originals, \
une fois la version convertie validée. Un original n'est supprimé que si le fichier converti \
et l'original ont toujours l'empreinte journalisée.",
    override_usage = "sort-files clean [JOURNAL] [options]",
    styles = STYLES,
    disable_help_flag = true
)]
struct CleanCli {
    /// Afficher cette aide
    #[arg(short = 'h', long, action = ArgAction::Help)]
    help: Option<bool>,
    /// Journal à nettoyer (défaut : le plus récent du dossier d'état)
    #[arg(value_name = "JOURNAL", value_parser = text)]
    journal: Option<String>,
    /// Simuler sans rien supprimer
    #[arg(short = 'n', long)]
    dry_run: bool,
    /// Format des lignes : text (défaut) ou json (une ligne par fichier)
    #[arg(long, value_enum, default_value_t = Format::Text)]
    format: Format,
    /// N'afficher que le bilan et les problèmes
    #[arg(long)]
    quiet: bool,
}

/// Mêmes options que `undo`.
pub type CleanConfig = UndoConfig;

/// `args[0]` = programme, puis les arguments qui suivent `clean`.
pub fn parse_clean(args: &[String]) -> Result<CleanConfig, clap::Error> {
    let cli = CleanCli::try_parse_from(args)?;
    Ok(UndoConfig {
        journal: cli.journal,
        dry_run: cli.dry_run,
        format: cli.format,
        quiet: cli.quiet,
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, clap::ValueEnum)]
pub enum Format {
    #[default]
    Text,
    Json,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, clap::ValueEnum)]
pub enum OnConflict {
    #[default]
    Skip,
    Rename,
    OverwriteOlder,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Yes,
    Not,
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub pattern: String,
    pub folder: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SearchMode {
    Both,
    Name,
    Content,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub rules: Vec<Rule>,
    pub otherwise: Option<String>,
    pub source: String,
    pub root: Option<String>,
    pub dry_run: bool,
    pub ignore_case: bool,
    pub flat: bool,
    pub mode: SearchMode,
    pub hide_unmatched: bool,
    pub dashboard: bool,
    pub compress: bool,
    pub keep_originals: bool,
    pub audio: AudioOptions,
    pub report: Option<String>,
    pub verbose: u8,
    pub quiet: bool,
    pub format: Format,
    pub exclude: Vec<String>,
    pub on_conflict: OnConflict,
    pub journal: Option<String>,
}

pub enum Parsed {
    Run(Box<Config>),
    Completions(Shell),
    Undo(UndoConfig),
    Clean(CleanConfig),
}

pub fn command() -> Command {
    Cli::command()
}

/// Définitions clap de `undo` et `clean` : pour le test de parité avec les clés JSON.
#[cfg(test)]
pub fn undo_command() -> Command {
    UndoCli::command()
}

#[cfg(test)]
pub fn clean_command() -> Command {
    CleanCli::command()
}

/// `args[0]` est le nom du programme. Les erreurs clap s'affichent via `exit()`.
pub fn parse_from(args: &[String]) -> Result<Parsed, clap::Error> {
    let mut cmd = Cli::command();
    let matches = cmd.try_get_matches_from_mut(args)?;
    let cli = Cli::from_arg_matches(&matches).map_err(|e| e.format(&mut cmd))?;
    if let Some(path) = cli.config.clone() {
        let given: Vec<String> = cmd
            .get_arguments()
            .map(|a| a.get_id().to_string())
            .filter(|id| {
                id != "config" && matches.value_source(id) == Some(ValueSource::CommandLine)
            })
            .collect();
        let snapshot = cmd.clone();
        let opt_name = |id: &str| {
            snapshot
                .get_arguments()
                .find(|a| a.get_id() == id)
                .and_then(|a| a.get_long())
                .map_or("SOURCE DESTINATION".to_string(), |l| format!("--{l}"))
        };
        let refuse = |id: &str| {
            snapshot.clone().error(
                ErrorKind::ValueValidation,
                format!(
                    "« {} » ne peut pas être combinée avec --config.",
                    opt_name(id)
                ),
            )
        };
        // `undo` / `clean` : seules les options communes surchargent, le reste est refusé.
        let journal_command = |name: &str, base: UndoConfig, cli_raw: &RawOptions| {
            if let Some(id) = given.iter().find(|id| !JOURNAL_IDS.contains(&id.as_str())) {
                return Err(snapshot.clone().error(
                    ErrorKind::ValueValidation,
                    format!(
                        "« {} » n'est pas utilisable avec command « {name} » (options admises : --journal, --dry-run, --format, --quiet).",
                        opt_name(id)
                    ),
                ));
            }
            Ok(overlay_journal_command(base, cli_raw, &|id| {
                given.iter().any(|g| g == id)
            }))
        };
        if let Some(id) = given.iter().find(|id| REFUSED_IDS.contains(&id.as_str())) {
            return Err(refuse(id));
        }
        let file = crate::config_file::load(&path)
            .map_err(|msg| cmd.error(ErrorKind::ValueValidation, msg))?;
        let cli_raw = raw_from_cli(cli, &matches);
        return match file {
            ConfigFile::Sort(base) => {
                let merged = overlay(*base, cli_raw, &|id| given.iter().any(|g| g == id));
                build_config(merged)
                    .map(|c| Parsed::Run(Box::new(c)))
                    .map_err(|msg| cmd.error(ErrorKind::ValueValidation, msg))
            }
            ConfigFile::Undo(base) => journal_command("undo", base, &cli_raw).map(Parsed::Undo),
            ConfigFile::Clean(base) => journal_command("clean", base, &cli_raw).map(Parsed::Clean),
        };
    }
    if let Some(shell) = cli.completions {
        return Ok(Parsed::Completions(shell));
    }

    let raw = raw_from_cli(cli, &matches);
    build_config(raw)
        .map(|c| Parsed::Run(Box::new(c)))
        .map_err(|msg| cmd.error(ErrorKind::ValueValidation, msg))
}

/// Construit les options brutes depuis la ligne de commande (règles dans leur ordre d'apparition).
fn raw_from_cli(cli: Cli, matches: &ArgMatches) -> RawOptions {
    let mut rules = ordered_rules(matches, "rule", Kind::Yes, &cli.rule);
    rules.extend(ordered_rules(matches, "rule_not", Kind::Not, &cli.rule_not));
    rules.sort_by_key(|(i, _)| *i);
    RawOptions {
        rules: rules.into_iter().map(|(_, r)| r).collect(),
        otherwise: cli.otherwise,
        source: cli.source,
        destination: cli.destination,
        positional: cli.positional,
        dry_run: cli.dry_run,
        ignore_case: cli.ignore_case,
        flat: cli.flat,
        name_only: cli.name_only,
        content_only: cli.content_only,
        hide_unmatched: cli.hide_unmatched,
        dashboard: cli.dashboard,
        compress: cli.compress,
        keep_originals: cli.keep_originals,
        audio_bitrate: cli.audio_bitrate,
        audio_vbr: cli.audio_vbr,
        audio_compression_level: cli.audio_compression_level,
        audio_channels: cli.audio_channels,
        report: cli.report,
        verbose: cli.verbose,
        quiet: cli.quiet,
        format: cli.format,
        exclude: cli.exclude,
        on_conflict: cli.on_conflict,
        journal: cli.journal,
    }
}

/// Options CLI qui surchargent le fichier `--config` (liste de référence des tests : garde-fou
/// de classification et de couverture de `overlay`).
#[cfg(test)]
const OVERRIDE_IDS: [&str; 22] = [
    "source",
    "destination",
    "otherwise",
    "dry_run",
    "ignore_case",
    "hide_unmatched",
    "dashboard",
    "name_only",
    "content_only",
    "flat",
    "compress",
    "keep_originals",
    "audio_bitrate",
    "audio_vbr",
    "audio_compression_level",
    "audio_channels",
    "report",
    "verbose",
    "quiet",
    "format",
    "journal",
    "on_conflict",
];
/// Options répétables qui complètent le fichier `--config` (règles avant celles du fichier,
/// exclusions cumulées).
#[cfg(test)]
const MERGE_IDS: [&str; 3] = ["rule", "rule_not", "exclude"];
/// Options jamais combinables avec `--config`.
const REFUSED_IDS: [&str; 2] = ["positional", "completions"];

/// Options CLI qui surchargent un fichier `undo` / `clean`.
const JOURNAL_IDS: [&str; 4] = ["journal", "dry_run", "format", "quiet"];

/// Surcharge d'un fichier `undo` / `clean` par les options CLI explicitement données.
fn overlay_journal_command(
    mut base: UndoConfig,
    cli: &RawOptions,
    explicit: &dyn Fn(&str) -> bool,
) -> UndoConfig {
    if explicit("journal") {
        base.journal = cli.journal.clone();
    }
    if explicit("format") {
        base.format = cli.format;
    }
    base.dry_run |= explicit("dry_run");
    base.quiet |= explicit("quiet");
    base
}

/// Applique les options CLI explicitement données (`explicit(id)`) par-dessus celles du fichier.
/// Un drapeau ne fait qu'activer. Les règles de la CLI passent avant celles du fichier (la
/// première satisfaite gagne) ; les exclusions de la CLI s'ajoutent à celles du fichier.
fn overlay(mut base: RawOptions, cli: RawOptions, explicit: &dyn Fn(&str) -> bool) -> RawOptions {
    macro_rules! scalar {
        ($($id:literal => $field:ident),* $(,)?) => {
            $(if explicit($id) { base.$field = cli.$field.clone(); })*
        };
    }
    macro_rules! flag {
        ($($id:literal => $field:ident),* $(,)?) => {
            $(if explicit($id) { base.$field = true; })*
        };
    }
    scalar! {
        "source" => source, "destination" => destination, "otherwise" => otherwise,
        "report" => report, "journal" => journal, "verbose" => verbose,
        "format" => format, "on_conflict" => on_conflict,
        "audio_bitrate" => audio_bitrate, "audio_vbr" => audio_vbr,
        "audio_compression_level" => audio_compression_level,
        "audio_channels" => audio_channels,
    }
    flag! {
        "dry_run" => dry_run, "ignore_case" => ignore_case, "hide_unmatched" => hide_unmatched,
        "dashboard" => dashboard, "name_only" => name_only, "content_only" => content_only,
        "flat" => flat, "compress" => compress, "keep_originals" => keep_originals,
        "quiet" => quiet,
    }
    if explicit("rule") || explicit("rule_not") {
        let mut rules = cli.rules;
        rules.append(&mut base.rules);
        base.rules = rules;
    }
    if explicit("exclude") {
        base.exclude.extend(cli.exclude);
    }
    base
}

/// Options brutes, indépendantes de clap (règles déjà ordonnées). Point d'entrée
/// partagé de la validation : la ligne de commande et, plus tard, un fichier JSON.
#[derive(Clone, Debug, Default)]
pub struct RawOptions {
    pub rules: Vec<Rule>,
    pub otherwise: Option<String>,
    pub source: Option<String>,
    pub destination: Option<String>,
    pub positional: Vec<String>,
    pub dry_run: bool,
    pub ignore_case: bool,
    pub flat: bool,
    pub name_only: bool,
    pub content_only: bool,
    pub hide_unmatched: bool,
    pub dashboard: bool,
    pub compress: bool,
    pub keep_originals: bool,
    /// Débit brut (`64k`, `64000`) ; validé par `build_config`.
    pub audio_bitrate: Option<String>,
    pub audio_vbr: Option<Vbr>,
    pub audio_compression_level: Option<u8>,
    pub audio_channels: Option<u8>,
    pub report: Option<String>,
    pub verbose: u8,
    pub quiet: bool,
    pub format: Format,
    pub exclude: Vec<String>,
    pub on_conflict: OnConflict,
    pub journal: Option<String>,
}

/// Valide les options brutes et construit la `Config`. Erreur : message prêt à afficher.
pub fn build_config(raw: RawOptions) -> Result<Config, String> {
    let rules = raw.rules;
    for r in &rules {
        if let Err(e) = regex::bytes::Regex::new(&r.pattern) {
            return Err(format!(
                "Expression régulière invalide « {} » : {e}",
                r.pattern
            ));
        }
    }
    for pattern in &raw.exclude {
        if let Err(e) = regex::Regex::new(pattern) {
            return Err(format!(
                "Expression régulière d'exclusion invalide « {pattern} » : {e}"
            ));
        }
    }
    let (mut source, mut root) = (raw.source, raw.destination);
    // Compatibilité avec l'ancienne syntaxe positionnelle.
    if !raw.positional.is_empty() {
        if raw.positional.len() != 2 || source.is_some() || root.is_some() {
            return Err(
                "Utiliser --source (et éventuellement --destination), ou SOURCE DESTINATION."
                    .into(),
            );
        }
        source = Some(raw.positional[0].clone());
        root = Some(raw.positional[1].clone());
    }
    let Some(source) = source else {
        return Err("Indiquer --source SOURCE (voir --help).".into());
    };
    if rules.is_empty() && raw.otherwise.is_none() {
        return Err("Indiquer au moins une règle ou --otherwise.".into());
    }
    if raw.format == Format::Json && raw.dashboard {
        return Err("--format json est incompatible avec --dashboard.".into());
    }
    if raw.keep_originals && !raw.compress {
        return Err("--keep-originals nécessite --compress.".into());
    }
    if !raw.compress
        && (raw.audio_bitrate.is_some()
            || raw.audio_vbr.is_some()
            || raw.audio_compression_level.is_some()
            || raw.audio_channels.is_some())
    {
        return Err("Les options --audio-* nécessitent --compress.".into());
    }
    let audio = AudioOptions::from_raw(
        raw.audio_bitrate.as_deref(),
        raw.audio_vbr,
        raw.audio_compression_level,
        raw.audio_channels,
    )?;
    if raw.verbose > 0 && raw.quiet {
        return Err("--verbose et --quiet sont incompatibles.".into());
    }
    let mode = match (raw.name_only, raw.content_only) {
        (true, true) => {
            return Err("--name-only et --content-only sont incompatibles.".into());
        }
        (true, false) => SearchMode::Name,
        (false, true) => SearchMode::Content,
        (false, false) => SearchMode::Both,
    };
    Ok(Config {
        rules,
        otherwise: raw.otherwise,
        source,
        root,
        dry_run: raw.dry_run,
        ignore_case: raw.ignore_case,
        flat: raw.flat,
        mode,
        hide_unmatched: raw.hide_unmatched,
        dashboard: raw.dashboard,
        compress: raw.compress,
        keep_originals: raw.keep_originals,
        audio,
        report: raw.report,
        verbose: raw.verbose,
        quiet: raw.quiet,
        format: raw.format,
        exclude: raw.exclude,
        on_conflict: raw.on_conflict,
        journal: raw.journal,
    })
}

/// Associe chaque paire (CHAINE, DOSSIER) à l'index de sa première valeur sur la
/// ligne de commande, pour conserver l'ordre entre --rule et --rule-not.
fn ordered_rules(m: &ArgMatches, id: &str, kind: Kind, values: &[String]) -> Vec<(usize, Rule)> {
    let indices: Vec<usize> = m.indices_of(id).map(|i| i.collect()).unwrap_or_default();
    values
        .chunks(2)
        .zip(indices.chunks(2))
        .map(|(v, i)| {
            (
                i[0],
                Rule {
                    pattern: v[0].clone(),
                    folder: v[1].clone(),
                    kind,
                },
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw() -> RawOptions {
        RawOptions {
            rules: vec![],
            otherwise: Some("z".into()),
            source: Some("s".into()),
            destination: None,
            positional: vec![],
            dry_run: false,
            ignore_case: false,
            flat: false,
            name_only: false,
            content_only: false,
            hide_unmatched: false,
            dashboard: false,
            compress: false,
            keep_originals: false,
            audio_bitrate: None,
            audio_vbr: None,
            audio_compression_level: None,
            audio_channels: None,
            report: None,
            verbose: 0,
            quiet: false,
            format: Format::Text,
            exclude: vec![],
            on_conflict: OnConflict::Skip,
            journal: None,
        }
    }

    fn rule(pattern: &str) -> Rule {
        Rule {
            pattern: pattern.into(),
            folder: "A".into(),
            kind: Kind::Yes,
        }
    }

    #[test]
    fn build_config_ok_and_mode() {
        let c = build_config(raw()).unwrap();
        assert_eq!(c.source, "s");
        assert_eq!(c.mode, SearchMode::Both);
        let c = build_config(RawOptions {
            name_only: true,
            ..raw()
        })
        .unwrap();
        assert_eq!(c.mode, SearchMode::Name);
        let c = build_config(RawOptions {
            content_only: true,
            ..raw()
        })
        .unwrap();
        assert_eq!(c.mode, SearchMode::Content);
        let err = build_config(RawOptions {
            name_only: true,
            content_only: true,
            ..raw()
        })
        .unwrap_err();
        assert_eq!(err, "--name-only et --content-only sont incompatibles.");
    }

    #[test]
    fn build_config_errors() {
        let err = |o: RawOptions| build_config(o).unwrap_err();
        assert!(
            err(RawOptions {
                rules: vec![rule("(")],
                ..raw()
            })
            .starts_with("Expression régulière invalide « ( » :")
        );
        assert!(
            err(RawOptions {
                exclude: vec!["[".into()],
                ..raw()
            })
            .starts_with("Expression régulière d'exclusion invalide « [ » :")
        );
        assert_eq!(
            err(RawOptions {
                source: None,
                ..raw()
            }),
            "Indiquer --source SOURCE (voir --help)."
        );
        assert_eq!(
            err(RawOptions {
                otherwise: None,
                ..raw()
            }),
            "Indiquer au moins une règle ou --otherwise."
        );
        assert_eq!(
            err(RawOptions {
                format: Format::Json,
                dashboard: true,
                ..raw()
            }),
            "--format json est incompatible avec --dashboard."
        );
        let positional =
            "Utiliser --source (et éventuellement --destination), ou SOURCE DESTINATION.";
        assert_eq!(
            err(RawOptions {
                positional: vec!["a".into()],
                source: None,
                ..raw()
            }),
            positional
        );
        assert_eq!(
            err(RawOptions {
                positional: vec!["a".into(), "b".into()],
                ..raw()
            }),
            positional
        );
    }

    #[test]
    fn build_config_positional() {
        let c = build_config(RawOptions {
            positional: vec!["a".into(), "b".into()],
            source: None,
            ..raw()
        })
        .unwrap();
        assert_eq!((c.source.as_str(), c.root.as_deref()), ("a", Some("b")));
    }

    fn p(a: &[&str]) -> Result<Parsed, clap::Error> {
        let mut v = vec!["sort-files".to_string()];
        v.extend(a.iter().map(|s| s.to_string()));
        parse_from(&v)
    }

    fn cfg(a: &[&str]) -> Config {
        match p(a) {
            Ok(Parsed::Run(c)) => *c,
            _ => panic!("parse failed"),
        }
    }

    #[test]
    fn rules_keep_order_and_kind() {
        let c = cfg(&[
            "-s",
            "src",
            "-r",
            "a",
            "A",
            "--rule-not",
            "b",
            "B",
            "-r",
            "c",
            "C",
            "-n",
            "-i",
        ]);
        let pats: Vec<_> = c.rules.iter().map(|r| r.pattern.as_str()).collect();
        assert_eq!(pats, ["a", "b", "c"]);
        assert_eq!(c.rules[1].kind, Kind::Not);
        assert!(c.dry_run && c.ignore_case && !c.compress);
        assert!(cfg(&["-s", "s", "-c", "--otherwise", "o"]).compress);
    }

    #[test]
    fn rule_not_before_rule() {
        let c = cfg(&["-s", "s", "--rule-not", "x", "X", "-r", "y", "Y"]);
        assert_eq!(c.rules[0].pattern, "x");
        assert_eq!(c.rules[1].pattern, "y");
    }

    #[test]
    fn legacy_positional() {
        let c = cfg(&["--otherwise", "X", "src", "dst"]);
        assert_eq!(c.source, "src");
        assert_eq!(c.root.as_deref(), Some("dst"));
    }

    #[test]
    fn errors() {
        assert!(p(&["-r", "a", "A"]).is_err());
        assert!(p(&["-s", "x"]).is_err());
        assert!(p(&["-s", "x", "-s", "y", "--otherwise", "z"]).is_err());
        assert!(
            p(&[
                "-s",
                "x",
                "--name-only",
                "--content-only",
                "--otherwise",
                "z"
            ])
            .is_err()
        );
        assert!(p(&["-s", "x", "-r", "", "A"]).is_err());
        assert!(p(&["-s", "x", "-r", "a\nb", "A"]).is_err());
        assert!(p(&["-s", "x", "--bogus"]).is_err());
        assert!(p(&["-s", "x", "-r", "(", "A"]).is_err());
        assert!(p(&["-s", "x", "--rule-not", "[", "A"]).is_err());
        assert!(p(&["-s", "x", "-r", "a.*b|^c\\d+$", "A"]).is_ok());
        assert!(p(&["-s", "x", "a", "b", "--otherwise", "z"]).is_err());
        assert!(p(&["--completions", "zsh"]).is_ok());
    }

    #[test]
    fn exclude_option() {
        let base = ["-s", "s", "--otherwise", "o"];
        assert!(cfg(&base).exclude.is_empty());
        let c = cfg(&[&base[..], &["--exclude", "^a$", "--exclude", r"\.tmp$"]].concat());
        assert_eq!(c.exclude, ["^a$", r"\.tmp$"]);
        assert!(p(&[&base[..], &["--exclude", "("]].concat()).is_err());
    }

    #[test]
    fn on_conflict_option() {
        let base = ["-s", "s", "--otherwise", "o"];
        assert_eq!(cfg(&base).on_conflict, OnConflict::Skip);
        let c = cfg(&[&base[..], &["--on-conflict", "rename"]].concat());
        assert_eq!(c.on_conflict, OnConflict::Rename);
        let c = cfg(&[&base[..], &["--on-conflict", "overwrite-older"]].concat());
        assert_eq!(c.on_conflict, OnConflict::OverwriteOlder);
        let c = cfg(&[&base[..], &["--on-conflict", "skip"]].concat());
        assert_eq!(c.on_conflict, OnConflict::Skip);
        assert!(p(&[&base[..], &["--on-conflict", "overwrite"]].concat()).is_err());
    }

    #[test]
    fn audio_options_defaults_and_values() {
        let base = ["-s", "s", "--otherwise", "o", "-c"];
        // Sans option : rétrocompatibilité (192k, aucun réglage libopus imposé).
        assert_eq!(cfg(&base).audio, AudioOptions::default());
        let c = cfg(&[
            &base[..],
            &[
                "--audio-bitrate",
                "64k",
                "--audio-vbr",
                "constrained",
                "--audio-compression-level",
                "10",
                "--audio-channels",
                "2",
            ],
        ]
        .concat());
        assert_eq!(c.audio.bitrate_bps, 64_000);
        assert_eq!(c.audio.vbr, Some(Vbr::Constrained));
        assert_eq!(c.audio.compression_level, Some(10));
        assert_eq!(c.audio.channels, Some(2));
    }

    fn err_of(args: &[&str]) -> String {
        match parse_from(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>()) {
            Err(e) => e.to_string(),
            Ok(_) => panic!("erreur attendue : {args:?}"),
        }
    }

    #[test]
    fn audio_options_are_validated() {
        let base = ["sort-files", "-s", "s", "--otherwise", "o", "-c"];
        let with = |extra: &[&str]| err_of(&[&base[..], extra].concat());
        assert!(with(&["--audio-bitrate", "abc"]).contains("Débit audio invalide"));
        assert!(with(&["--audio-bitrate", "5k"]).contains("hors limites"));
        assert!(with(&["--audio-bitrate", "600k"]).contains("hors limites"));
        assert!(with(&["--audio-vbr", "maybe"]).contains("audio-vbr"));
        assert!(with(&["--audio-compression-level", "11"]).contains("entre 0 et 10"));
        assert!(with(&["--audio-compression-level", "x"]).contains("audio-compression-level"));
        assert!(with(&["--audio-channels", "3"]).contains("1 ou 2"));
    }

    #[test]
    fn audio_options_require_compress() {
        for extra in [
            &["--audio-bitrate", "64k"][..],
            &["--audio-vbr", "off"],
            &["--audio-compression-level", "5"],
            &["--audio-channels", "1"],
        ] {
            let args = [&["sort-files", "-s", "s", "--otherwise", "o"][..], extra].concat();
            assert!(
                err_of(&args).contains("Les options --audio-* nécessitent --compress"),
                "{extra:?}"
            );
        }
    }

    #[test]
    fn undo_parsing() {
        let a = |v: &[&str]| -> Vec<String> {
            std::iter::once("sort-files")
                .chain(v.iter().copied())
                .map(String::from)
                .collect()
        };
        let c = parse_undo(&a(&[])).unwrap();
        assert!(c.journal.is_none() && !c.dry_run && c.format == Format::Text);
        let c = parse_undo(&a(&["j.jsonl", "-n", "--format", "json"])).unwrap();
        assert_eq!(c.journal.as_deref(), Some("j.jsonl"));
        assert!(c.dry_run && c.format == Format::Json);
        assert!(parse_undo(&a(&["a", "b"])).is_err());
        assert!(parse_undo(&a(&["--bogus"])).is_err());
    }

    #[test]
    fn clean_parsing() {
        let a = |v: &[&str]| -> Vec<String> {
            std::iter::once("sort-files")
                .chain(v.iter().copied())
                .map(String::from)
                .collect()
        };
        let c = parse_clean(&a(&["j.jsonl", "-n"])).unwrap();
        assert_eq!(c.journal.as_deref(), Some("j.jsonl"));
        assert!(c.dry_run);
        assert!(parse_clean(&a(&[])).unwrap().journal.is_none());
        assert!(parse_clean(&a(&["a", "b"])).is_err());
    }

    #[test]
    fn keep_originals_requires_compress() {
        let base = ["-s", "s", "--otherwise", "o"];
        assert!(!cfg(&[&base[..], &["-c"]].concat()).keep_originals);
        assert!(cfg(&[&base[..], &["-c", "--keep-originals"]].concat()).keep_originals);
        assert!(p(&[&base[..], &["--keep-originals"]].concat()).is_err());
    }

    #[test]
    fn build_config_keep_originals_requires_compress() {
        let raw = |compress, keep_originals| RawOptions {
            source: Some("s".into()),
            otherwise: Some("o".into()),
            compress,
            keep_originals,
            ..RawOptions::default()
        };
        assert_eq!(
            build_config(raw(false, true)).unwrap_err(),
            "--keep-originals nécessite --compress."
        );
        assert!(build_config(raw(true, true)).unwrap().keep_originals);
        assert!(build_config(raw(true, false)).is_ok());
    }

    #[test]
    fn build_config_verbose_and_quiet_are_exclusive() {
        let raw = |verbose, quiet| RawOptions {
            source: Some("s".into()),
            otherwise: Some("o".into()),
            verbose,
            quiet,
            ..RawOptions::default()
        };
        assert_eq!(
            build_config(raw(1, true)).unwrap_err(),
            "--verbose et --quiet sont incompatibles."
        );
        assert!(build_config(raw(2, false)).is_ok());
        assert!(build_config(raw(0, true)).is_ok());
    }

    #[test]
    fn journal_option() {
        let base = ["-s", "s", "--otherwise", "o"];
        assert_eq!(cfg(&base).journal, None);
        let c = cfg(&[&base[..], &["--journal", "j.jsonl"]].concat());
        assert_eq!(c.journal.as_deref(), Some("j.jsonl"));
    }

    #[test]
    fn verbosity_and_format_options() {
        let base = ["-s", "s", "--otherwise", "o"];
        let with = |extra: &[&str]| p(&[&base[..], extra].concat());
        let c = cfg(&base);
        assert_eq!((c.verbose, c.quiet, c.format), (0, false, Format::Text));
        let c = cfg(&[&base[..], &["-vv"]].concat());
        assert_eq!(c.verbose, 2);
        assert!(cfg(&[&base[..], &["--quiet"]].concat()).quiet);
        assert_eq!(
            cfg(&[&base[..], &["--format", "json"]].concat()).format,
            Format::Json
        );
        assert!(with(&["--quiet", "-v"]).is_err());
        assert!(with(&["--format", "xml"]).is_err());
        assert!(with(&["--format", "json", "-p"]).is_err());
        assert!(with(&["--format", "text", "-p"]).is_ok());
        // -q reste --hide-unmatched
        assert!(cfg(&[&base[..], &["-q"]].concat()).hide_unmatched);
    }

    fn all_set() -> RawOptions {
        RawOptions {
            source: Some("cli-s".into()),
            destination: Some("cli-d".into()),
            otherwise: Some("cli-o".into()),
            report: Some("cli-r".into()),
            journal: Some("cli-j".into()),
            dry_run: true,
            ignore_case: true,
            hide_unmatched: true,
            dashboard: true,
            name_only: true,
            content_only: true,
            flat: true,
            compress: true,
            keep_originals: true,
            audio_bitrate: Some("64k".into()),
            audio_vbr: Some(Vbr::Off),
            audio_compression_level: Some(10),
            audio_channels: Some(2),
            quiet: true,
            verbose: 2,
            format: Format::Json,
            on_conflict: OnConflict::Rename,
            ..RawOptions::default()
        }
    }

    #[test]
    fn overlay_applies_only_explicit_options() {
        let base = RawOptions {
            source: Some("json-s".into()),
            ..RawOptions::default()
        };
        // Rien d'explicite : le fichier est conservé, y compris face aux défauts clap.
        let kept = overlay(base.clone(), all_set(), &|_| false);
        assert_eq!(format!("{kept:?}"), format!("{base:?}"));
        // Chaque option listée surcharge, et elle seule.
        for id in OVERRIDE_IDS {
            let out = overlay(base.clone(), all_set(), &|x| x == id);
            assert_ne!(
                format!("{out:?}"),
                format!("{base:?}"),
                "« {id} » explicite sans effet sur overlay"
            );
        }
        let out = overlay(base, all_set(), &|x| x == "source");
        assert_eq!(out.source.as_deref(), Some("cli-s"));
        assert!(!out.dry_run && out.format == Format::Text);
    }

    #[test]
    fn overlay_flags_only_activate_and_keep_lists() {
        let rule = Rule {
            pattern: "a".into(),
            folder: "A".into(),
            kind: Kind::Yes,
        };
        let base = RawOptions {
            dry_run: true,
            verbose: 1,
            rules: vec![rule],
            exclude: vec!["x".into()],
            ..RawOptions::default()
        };
        let cli = RawOptions {
            rules: vec![],
            exclude: vec!["y".into()],
            ..RawOptions::default()
        };
        // Drapeau absent de la CLI : un `true` du fichier reste actif.
        let out = overlay(base.clone(), cli.clone(), &|_| false);
        assert!(out.dry_run && out.verbose == 1);
        // `verbose` explicite remplace ; les listes du fichier ne sont pas touchées.
        let out = overlay(base, all_set(), &|x| x == "verbose");
        assert_eq!(out.verbose, 2);
        assert_eq!(out.rules.len(), 1);
        assert_eq!(out.exclude, ["x"]);
    }

    #[test]
    fn overlay_puts_cli_rules_before_file_rules_and_accumulates_excludes() {
        let r = |p: &str, k: Kind| Rule {
            pattern: p.into(),
            folder: p.to_uppercase(),
            kind: k,
        };
        let base = RawOptions {
            rules: vec![r("f", Kind::Yes)],
            exclude: vec!["x".into()],
            ..RawOptions::default()
        };
        let cli = RawOptions {
            rules: vec![r("n", Kind::Not), r("y", Kind::Yes)],
            exclude: vec!["y".into()],
            ..RawOptions::default()
        };
        let pats = |o: &RawOptions| {
            o.rules
                .iter()
                .map(|x| x.pattern.clone())
                .collect::<Vec<_>>()
        };
        for id in ["rule", "rule_not"] {
            let out = overlay(base.clone(), cli.clone(), &|x| x == id);
            assert_eq!(pats(&out), ["n", "y", "f"], "ordre CLI puis fichier ({id})");
            assert_eq!(out.exclude, ["x"]);
        }
        let out = overlay(base.clone(), cli.clone(), &|x| x == "exclude");
        assert_eq!(pats(&out), ["f"]);
        assert_eq!(out.exclude, ["x", "y"]);
        let out = overlay(base, cli, &|_| false);
        assert_eq!(pats(&out), ["f"]);
        assert_eq!(out.exclude, ["x"]);
    }

    #[test]
    fn overlay_journal_command_applies_only_explicit_options() {
        let base = UndoConfig {
            journal: Some("file.jsonl".into()),
            dry_run: false,
            format: Format::Json,
            quiet: true,
        };
        let cli = RawOptions {
            journal: Some("cli.jsonl".into()),
            dry_run: true,
            format: Format::Text,
            quiet: false,
            ..RawOptions::default()
        };
        let out = overlay_journal_command(base.clone(), &cli, &|_| false);
        assert_eq!(format!("{out:?}"), format!("{base:?}"));
        let out = overlay_journal_command(base.clone(), &cli, &|x| x == "journal");
        assert_eq!(out.journal.as_deref(), Some("cli.jsonl"));
        assert!(!out.dry_run && out.format == Format::Json);
        let out = overlay_journal_command(base.clone(), &cli, &|x| x == "format");
        assert!(out.format == Format::Text && out.quiet);
        let out = overlay_journal_command(base, &cli, &|x| x == "dry_run" || x == "quiet");
        assert!(out.dry_run && out.quiet);
    }

    #[test]
    fn journal_ids_exist_in_every_command() {
        for id in JOURNAL_IDS {
            assert!(OVERRIDE_IDS.contains(&id), "{id} absent de OVERRIDE_IDS");
            for cmd in [undo_command(), clean_command()] {
                assert!(
                    cmd.get_arguments().any(|a| a.get_id() == id),
                    "{id} absent de {}",
                    cmd.get_name()
                );
            }
        }
    }

    /// (id clap, clés JSON supplémentaires du fichier de base, arguments CLI qui doivent surcharger).
    const OVERRIDE_CASES: [(&str, &str, &[&str]); 25] = [
        ("source", "", &["-s", "cli-src"]),
        ("destination", "", &["-d", "cli-dst"]),
        ("otherwise", "", &["--otherwise", "Cli"]),
        ("dry_run", "", &["-n"]),
        ("ignore_case", "", &["-i"]),
        ("hide_unmatched", "", &["-q"]),
        ("dashboard", "", &["-p"]),
        ("name_only", "", &["--name-only"]),
        ("content_only", "", &["--content-only"]),
        ("flat", "", &["--flat"]),
        ("compress", "", &["-c"]),
        (
            "keep_originals",
            r#","compress":true"#,
            &["--keep-originals"],
        ),
        (
            "audio_bitrate",
            r#","compress":true"#,
            &["--audio-bitrate", "64k"],
        ),
        (
            "audio_vbr",
            r#","compress":true"#,
            &["--audio-vbr", "constrained"],
        ),
        (
            "audio_compression_level",
            r#","compress":true"#,
            &["--audio-compression-level", "5"],
        ),
        (
            "audio_channels",
            r#","compress":true"#,
            &["--audio-channels", "1"],
        ),
        ("report", "", &["--report", "cli.json"]),
        ("verbose", "", &["-v"]),
        ("quiet", "", &["--quiet"]),
        ("format", "", &["--format", "json"]),
        ("journal", "", &["--journal", "cli.jsonl"]),
        ("on_conflict", "", &["--on-conflict", "rename"]),
        ("rule", "", &["--rule", "cli", "Cli"]),
        ("rule_not", "", &["--rule-not", "cli", "Cli"]),
        ("exclude", "", &["--exclude", "cli"]),
    ];

    /// Options surchargeables sans test de surcharge de bout en bout, avec la raison (vide : aucune).
    const OVERRIDE_EXEMPT: [(&str, &str); 0] = [];

    fn parse_with_file(json: &str, args: &[&str]) -> Result<Parsed, clap::Error> {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("conf.json");
        std::fs::write(&file, json).unwrap();
        let mut v = vec!["--config", file.to_str().unwrap()];
        v.extend_from_slice(args);
        p(&v)
    }

    fn debug_of(parsed: Result<Parsed, clap::Error>) -> String {
        match parsed {
            Ok(Parsed::Run(c)) => format!("{c:?}"),
            Ok(Parsed::Undo(u)) | Ok(Parsed::Clean(u)) => format!("{u:?}"),
            Ok(Parsed::Completions(_)) => "completions".into(),
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn every_overridable_option_overrides_the_file_through_parse() {
        for id in OVERRIDE_IDS.iter().chain(MERGE_IDS.iter()) {
            assert!(
                OVERRIDE_CASES.iter().any(|(c, _, _)| c == id)
                    || OVERRIDE_EXEMPT.iter().any(|(c, _)| c == id),
                "option --{id} sans test de surcharge : ajouter une ligne à OVERRIDE_CASES ou l'exempter avec raison"
            );
        }
        for (id, extra, args) in OVERRIDE_CASES {
            let json = format!(
                r#"{{"source":"file-src","destination":"file-dst","otherwise":"File","rules":[{{"pattern":"f","folder":"F"}}]{extra}}}"#
            );
            let from_file = debug_of(parse_with_file(&json, &[]));
            let merged = debug_of(parse_with_file(&json, args));
            assert_ne!(
                merged, from_file,
                "--{id} donné en CLI ne surcharge pas le fichier"
            );
        }
    }

    #[test]
    fn every_journal_option_overrides_undo_and_clean_files_through_parse() {
        for command in ["undo", "clean"] {
            let json = format!(r#"{{"command":"{command}"}}"#);
            let from_file = debug_of(parse_with_file(&json, &[]));
            for (id, args) in [
                ("journal", &["--journal", "cli.jsonl"][..]),
                ("dry_run", &["-n"][..]),
                ("format", &["--format", "json"][..]),
                ("quiet", &["--quiet"][..]),
            ] {
                assert!(JOURNAL_IDS.contains(&id));
                assert_ne!(
                    debug_of(parse_with_file(&json, args)),
                    from_file,
                    "--{id} ne surcharge pas le fichier {command}"
                );
            }
        }
    }

    #[test]
    fn readme_section_documents_every_overridable_option() {
        let readme = include_str!("../README.md");
        let start = readme.find("### 4.1 ").expect("section 4.1 du README");
        let end = readme[start..]
            .find("\n---")
            .map_or(readme.len(), |e| start + e);
        let section = &readme[start..end];
        let cmd = Cli::command();
        for id in OVERRIDE_IDS.iter().chain(MERGE_IDS.iter()) {
            let arg = cmd.get_arguments().find(|a| a.get_id() == *id).unwrap();
            let forms: Vec<String> = arg
                .get_long()
                .map(|l| format!("--{l}"))
                .into_iter()
                .chain(arg.get_short().map(|c| format!("-{c}")))
                .collect();
            assert!(
                forms.iter().any(|f| section.contains(f.as_str())),
                "option {forms:?} non documentée dans README §4.1"
            );
        }
    }

    #[test]
    fn config_help_describes_override_and_never_exclusivity() {
        let help = Cli::command().render_long_help().to_string();
        assert!(help.contains("surchargent"), "aide sans la surcharge");
        for text in [help.as_str(), include_str!("../README.md")] {
            let lower = text.to_lowercase();
            for banned in ["exclusif", "exclusivité", "aucune autre option"] {
                assert!(
                    !lower.contains(banned),
                    "« {banned} » ne doit plus apparaître (--config se combine avec la CLI)"
                );
            }
        }
    }

    #[test]
    fn every_cli_option_is_classified_for_config() {
        for arg in Cli::command().get_arguments() {
            let id = arg.get_id().as_str();
            let known = id == "help"
                || id == "config"
                || OVERRIDE_IDS.contains(&id)
                || MERGE_IDS.contains(&id)
                || REFUSED_IDS.contains(&id);
            assert!(
                known,
                "option --{id} non classée pour --config : l'ajouter à OVERRIDE_IDS, MERGE_IDS ou REFUSED_IDS"
            );
        }
    }

    #[test]
    fn keep_originals_without_compress_is_still_refused_by_parse() {
        let err = p(&["-s", "s", "--otherwise", "o", "--keep-originals"]).err();
        assert!(err.is_some_and(|e| {
            e.to_string()
                .contains("--keep-originals nécessite --compress")
        }));
    }
}
