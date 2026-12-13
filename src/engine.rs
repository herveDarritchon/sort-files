//! Classement et déplacement des fichiers (port de `process_file`).

use crate::cli::{Config, Format, Kind, OnConflict};
use crate::convert::{self, AudioPlan, Media, Spec};
use crate::journal::{self, Backup, Journal, Operation};
use crate::matcher::FileMatch;
use crate::output::{Action, Applied, Event, Output};
use crate::paths::{check_directory_path, move_no_clobber};
use crate::scan;
use crate::ui;
use regex::bytes::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

pub struct ResolvedRule {
    pub pattern: String,
    pub folder: PathBuf,
    pub kind: Kind,
    pub re: Regex,
}

#[derive(Default)]
pub struct Dest {
    pub dir: PathBuf,
    pub moved: usize,
    pub skipped: usize,
    pub errors: usize,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub converted: usize,
    pub kept_original: usize,
}

/// Conflit ou erreur détaillé (source, cible éventuelle, cause).
pub struct Diag {
    pub source: String,
    pub target: Option<String>,
    pub cause: String,
}

impl fmt::Display for Diag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "  Source : {}", self.source)?;
        if let Some(t) = &self.target {
            writeln!(f, "  Cible  : {t}")?;
        }
        writeln!(f, "  Cause  : {}", self.cause)
    }
}

/// Bilan de la compression audio (tailles mesurées ; rien d'estimé en simulation).
#[derive(Default, Clone, Copy)]
pub struct AudioStats {
    /// Fichiers audio classés par une règle (réencodés, remuxés, déplacés, ignorés ou en erreur).
    pub detected: usize,
    pub reencoded: usize,
    pub remuxed: usize,
    /// Déjà Ogg/Opus conformes : déplacés sans toucher au flux.
    pub optimal: usize,
    /// Déplacés tels quels faute de gain (résultat plus gros).
    pub moved: usize,
    /// Cible déjà existante (conflit) : source conservée.
    pub skipped: usize,
    pub errors: usize,
    /// Tailles avant / après des fichiers traités avec succès (hors simulation).
    pub bytes_in: u64,
    pub bytes_out: u64,
}

impl AudioStats {
    pub fn saved(&self) -> u64 {
        self.bytes_in.saturating_sub(self.bytes_out)
    }

    /// Réduction des fichiers produits, en % de la taille initiale.
    pub fn reduction_pct(&self) -> f64 {
        if self.bytes_in == 0 {
            0.0
        } else {
            self.saved() as f64 * 100.0 / self.bytes_in as f64
        }
    }
}

/// Issue d'un fichier audio, pour le bilan.
#[derive(Clone, Copy)]
enum AudioDone {
    Reencoded,
    Remuxed,
    Optimal,
    Moved,
}

#[derive(Default, Clone, Copy)]
pub struct ExtStat {
    pub count: usize,
    pub bytes: u64,
}

pub struct Saving {
    pub path: PathBuf,
    pub before: u64,
    pub after: u64,
}

const TOP_SAVINGS: usize = 5;

#[derive(Default)]
pub struct Stats {
    pub moved: usize,
    pub skipped: usize,
    pub errors: usize,
    pub unmatched: usize,
    /// Éléments écartés par `--exclude` / `.sortignore`.
    pub excluded: usize,
    /// Fichiers déplacés sous un nom suffixé (`--on-conflict rename`).
    pub renamed: usize,
    pub read_errors: usize,
    pub converted: usize,
    pub kept_original: usize,
    pub saved_bytes: u64,
    pub dirs_removed: usize,
    /// Taille source des seuls fichiers convertis (base du % de gain).
    pub converted_in: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub compress: bool,
    /// `--keep-originals` : conversions sans suppression, donc sans économie.
    pub keep_originals: bool,
    pub dry_run: bool,
    pub started: Option<Instant>,
    pub elapsed: Duration,
    pub by_ext: BTreeMap<String, ExtStat>,
    pub unmatched_ext: BTreeMap<String, usize>,
    pub top_savings: Vec<Saving>,
    pub processed: usize,
    pub total: usize,
    pub dests: Vec<Dest>,
    pub conflict_details: Vec<Diag>,
    pub error_details: Vec<Diag>,
    pub renamed_details: Vec<Diag>,
    /// Cibles plus anciennes remplacées (`overwrite-older`) ; `cause` = sauvegarde.
    pub replaced: usize,
    pub replaced_details: Vec<Diag>,
    pub audio: AudioStats,
    /// Paramètres d'encodage audio demandés (rappelés dans le bilan).
    pub audio_opts: convert::AudioOptions,
    /// Avertissements (ex. `.opus` conservé faute de conversion satisfaisante).
    pub warning_details: Vec<Diag>,
}

impl Stats {
    fn audio_done(&mut self, kind: AudioDone, before: u64, after: u64) {
        let a = &mut self.audio;
        match kind {
            AudioDone::Reencoded => a.reencoded += 1,
            AudioDone::Remuxed => a.remuxed += 1,
            AudioDone::Optimal => a.optimal += 1,
            AudioDone::Moved => a.moved += 1,
        }
        a.bytes_in += before;
        a.bytes_out += after;
    }

    /// Durée écoulée (figée une fois le traitement terminé).
    pub fn elapsed_now(&self) -> Duration {
        if !self.elapsed.is_zero() {
            self.elapsed
        } else {
            self.started.map(|t| t.elapsed()).unwrap_or_default()
        }
    }

    /// Enregistre un fichier traité avec succès. `after` = None en simulation.
    #[allow(clippy::too_many_arguments)]
    fn add_done(
        &mut self,
        idx: Option<usize>,
        ext: &str,
        path: &Path,
        before: u64,
        after: Option<u64>,
        converted: bool,
        kept: bool,
    ) {
        self.bytes_in += before;
        self.bytes_out += after.unwrap_or(0);
        let e = self.by_ext.entry(ext.to_string()).or_default();
        e.count += 1;
        e.bytes += before;
        if converted {
            self.converted += 1;
            if let Some(a) = after
                && !self.keep_originals
            {
                self.converted_in += before;
                self.saved_bytes += before.saturating_sub(a);
                self.top_savings.push(Saving {
                    path: path.to_path_buf(),
                    before,
                    after: a,
                });
                self.top_savings
                    .sort_by_key(|s| std::cmp::Reverse(s.before.saturating_sub(s.after)));
                self.top_savings.truncate(TOP_SAVINGS);
            }
        }
        if kept {
            self.kept_original += 1;
        }
        if let Some(i) = idx {
            let d = &mut self.dests[i];
            d.bytes_in += before;
            d.bytes_out += after.unwrap_or(0);
            d.converted += converted as usize;
            d.kept_original += kept as usize;
        }
    }

    fn register(&mut self, dir: &Path) {
        if !self.dests.iter().any(|d| d.dir == dir) {
            self.dests.push(Dest {
                dir: dir.to_path_buf(),
                ..Dest::default()
            });
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Outcome {
    Moved,
    Conflict,
    Error,
}

pub struct Engine<'a> {
    cfg: &'a Config,
    src: PathBuf,
    rules: Vec<ResolvedRule>,
    otherwise: Option<PathBuf>,
    pub stats: Stats,
    planned: Vec<(PathBuf, PathBuf)>,
    /// Taille et extension du fichier en cours de traitement.
    cur_size: u64,
    cur_ext: String,
    /// Dossiers d'origine d'où un fichier a été retiré (candidats à la suppression).
    emptied: BTreeSet<PathBuf>,
    out: Output,
    /// Règle ayant classé le fichier en cours de traitement.
    cur_rule: Option<Applied>,
    /// Journal d'exécution (`None` en simulation).
    journal: Option<Journal>,
    journal_failed: bool,
    /// Numéro de la prochaine sauvegarde dans `<journal>.backups/`.
    backup_seq: usize,
}

/// Pourquoi une conversion n'a pas produit de fichier converti : l'original est déplacé tel quel.
#[derive(Clone, Copy, PartialEq)]
enum Fallback {
    /// Le résultat n'était pas plus petit.
    Bigger,
    /// Déjà Ogg/Opus conforme aux paramètres demandés.
    Optimal,
}

/// Échec de la préparation d'un remplacement.
enum ReplaceErr {
    /// La cible n'est pas remplaçable : traiter comme un conflit.
    Conflict,
    Io(io::Error),
}

/// Précisions journalisées d'une opération réussie.
struct OpFlags {
    renamed: bool,
    original_kept: bool,
    backup: Option<Backup>,
}

impl<'a> Engine<'a> {
    pub fn new(
        cfg: &'a Config,
        src: PathBuf,
        rules: Vec<ResolvedRule>,
        otherwise: Option<PathBuf>,
    ) -> Self {
        let mut stats = Stats {
            compress: cfg.compress,
            keep_originals: cfg.keep_originals,
            audio_opts: cfg.audio,
            dry_run: cfg.dry_run,
            ..Stats::default()
        };
        for r in &rules {
            stats.register(&r.folder);
        }
        if let Some(o) = &otherwise {
            stats.register(o);
        }
        Self {
            cfg,
            src,
            rules,
            otherwise,
            stats,
            planned: Vec::new(),
            cur_size: 0,
            cur_ext: String::new(),
            emptied: BTreeSet::new(),
            out: Output::from_config(cfg),
            cur_rule: None,
            journal: None,
            journal_failed: false,
            backup_seq: 0,
        }
    }

    /// Journalise une opération réussie ; un échec d'écriture est signalé une fois
    /// (code de sortie 1) sans défaire ce qui a été fait.
    fn journal_op(
        &mut self,
        converted: bool,
        path: &Path,
        target: &Path,
        src_hash: Option<(String, u64)>,
        flags: OpFlags,
    ) {
        if self.journal.is_none() {
            return;
        }
        let size_target = fs::metadata(target).map(|m| m.len()).unwrap_or(0);
        let hash_target = journal::hash_file(target);
        let (hash_source, size_source) = match src_hash {
            Some(x) => x,
            None => (
                hash_target.as_ref().cloned().unwrap_or_default(),
                size_target,
            ),
        };
        let res = match hash_target {
            Ok(hash_target) => self.journal.as_mut().map(|j| {
                j.record(&Operation {
                    converted,
                    source: path,
                    target,
                    size_source,
                    size_target,
                    hash_source,
                    hash_target,
                    renamed: flags.renamed,
                    original_kept: flags.original_kept,
                    replaced: flags.backup.as_ref(),
                })
            }),
            Err(e) => Some(Err(e)),
        };
        if let Some(Err(e)) = res
            && !self.journal_failed
        {
            self.journal_failed = true;
            eprintln!("[ERREUR] Écriture du journal impossible : {e}");
        }
    }

    fn diagnostic(&mut self, conflict: bool, source: &Path, target: Option<&Path>, reason: &str) {
        let msg = Diag {
            source: source.display().to_string(),
            target: target.map(|t| t.display().to_string()),
            cause: reason.to_string(),
        };
        if self.cfg.dashboard {
            if conflict {
                self.stats.conflict_details.push(msg);
            } else {
                self.stats.error_details.push(msg);
            }
        } else {
            eprint!("[{}]\n{msg}", if conflict { "CONFLIT" } else { "ERREUR" });
        }
    }

    fn warning(&mut self, source: &Path, target: Option<&Path>, reason: &str) {
        let msg = Diag {
            source: source.display().to_string(),
            target: target.map(|t| t.display().to_string()),
            cause: reason.to_string(),
        };
        if self.cfg.dashboard {
            self.stats.warning_details.push(msg);
        } else {
            eprint!("[AVERTISSEMENT]\n{msg}");
        }
    }

    /// Compte un conflit sur un fichier audio (cible déjà existante).
    fn audio_conflict(&mut self, media: Option<Media>) {
        if media == Some(Media::Audio) {
            self.stats.audio.skipped += 1;
        }
    }

    fn record(&mut self, outcome: Outcome, idx: Option<usize>) {
        match outcome {
            Outcome::Moved => self.stats.moved += 1,
            Outcome::Conflict => self.stats.skipped += 1,
            Outcome::Error => self.stats.errors += 1,
        }
        if let Some(i) = idx {
            let d = &mut self.stats.dests[i];
            match outcome {
                Outcome::Moved => d.moved += 1,
                Outcome::Conflict => d.skipped += 1,
                Outcome::Error => d.errors += 1,
            }
        }
    }

    fn mark_emptied(&mut self, path: &Path) {
        if let Some(parent) = path.parent() {
            self.emptied.insert(parent.to_path_buf());
        }
    }

    /// Supprime les dossiers d'origine vidés par ce tri (jamais SOURCE).
    pub fn prune_dirs(&mut self) {
        self.stats.dirs_removed = prune_empty(&self.src, &self.emptied);
    }

    fn dest_index(&self, folder: &Path) -> Option<usize> {
        self.stats.dests.iter().position(|d| d.dir == folder)
    }

    fn classify(&mut self, path: &Path) -> Result<Option<(PathBuf, Applied)>, String> {
        let mut fm = FileMatch::new(path, &self.src, self.cfg.mode);
        for rule in &self.rules {
            let found = fm.contains(&rule.re).map_err(|detail| {
                format!(
                    "Lecture impossible avant classement — règle {} ; {detail}",
                    rule.pattern
                )
            })?;
            if (rule.kind == Kind::Yes && found) || (rule.kind == Kind::Not && !found) {
                let applied = Applied::Rule {
                    pattern: rule.pattern.clone(),
                    kind: rule.kind,
                };
                return Ok(Some((rule.folder.clone(), applied)));
            }
        }
        Ok(self.otherwise.clone().map(|o| (o, Applied::Otherwise)))
    }

    pub fn process_file(&mut self, path: &Path) {
        self.cur_size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        self.cur_ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_else(|| "(sans)".to_string());
        let target_folder = match self.classify(path) {
            Ok(t) => t,
            Err(reason) => {
                self.diagnostic(false, path, None, &reason);
                self.record(Outcome::Error, None);
                self.stats.read_errors += 1;
                return;
            }
        };
        let Some((base_folder, applied)) = target_folder else {
            self.out.emit(&Event {
                action: Action::Unmatched,
                source: path,
                target: None,
                rule: None,
                note: None,
                renamed: false,
                replaced: false,
            });
            self.stats.unmatched += 1;
            *self
                .stats
                .unmatched_ext
                .entry(self.cur_ext.clone())
                .or_default() += 1;
            return;
        };
        self.cur_rule = Some(applied);
        let idx = self.dest_index(&base_folder);
        let relative = path.strip_prefix(&self.src).unwrap_or(path);
        let mut target_dir = base_folder;
        if !self.cfg.flat
            && let Some(parent) = relative.parent()
        {
            target_dir = target_dir.join(parent);
        }
        let name = path.file_name().unwrap_or_default();
        let media = if self.cfg.compress {
            convert::classify_ext(path)
        } else {
            None
        };
        if media == Some(Media::Audio) {
            self.stats.audio.detected += 1;
        }
        let base_name: OsString = match media {
            Some(m) => convert::target_name(Path::new(name), m).into_os_string(),
            None => name.to_os_string(),
        };
        let mut target = target_dir.join(&base_name);
        let mut will_replace = false;

        if let Err(blocked) = check_directory_path(&target_dir) {
            let reason = format!(
                "Dossier cible bloqué (fichier ou lien symbolique) : {}",
                blocked.display()
            );
            self.diagnostic(false, path, Some(&target), &reason);
            self.record(Outcome::Error, idx);
            return;
        }
        if self.rename_on_conflict() {
            match self.free_target(&target_dir, &base_name) {
                Some(free) => target = free,
                None => {
                    self.diagnostic(
                        false,
                        path,
                        Some(&target),
                        "Aucun suffixe libre trouvé pour renommer la cible.",
                    );
                    self.record(Outcome::Error, idx);
                    return;
                }
            }
        } else if fs::symlink_metadata(&target).is_ok() {
            if self.overwrite_older() && self.target_is_older(path, &target) {
                will_replace = true;
            } else {
                self.diagnostic(true, path, Some(&target), &self.exists_reason());
                self.audio_conflict(media);
                self.record(Outcome::Conflict, idx);
                return;
            }
        }

        if self.cfg.dry_run {
            let clash = self
                .planned
                .iter()
                .find(|(prev, _)| target.starts_with(prev) || prev.starts_with(&target))
                .cloned();
            if let Some((prev, prev_src)) = clash {
                let reason = format!(
                    "Conflit simulé avec la cible {}, déjà prévue pour {} ; source conservée.",
                    prev.display(),
                    prev_src.display()
                );
                self.diagnostic(true, path, Some(&target), &reason);
                self.audio_conflict(media);
                self.record(Outcome::Conflict, idx);
                return;
            }
            self.planned.push((target.clone(), path.to_path_buf()));
            let renamed = self.note_renamed(path, &target, &base_name);
            if will_replace {
                self.push_replaced(path, &target, String::new());
            }
            self.out.emit(&Event {
                action: Action::DryRun,
                source: path,
                target: Some(&target),
                rule: self.cur_rule.as_ref(),
                note: media.is_some().then(|| {
                    if self.cfg.keep_originals {
                        "(converti, original conservé)".to_string()
                    } else {
                        "(converti)".to_string()
                    }
                }),
                renamed,
                replaced: will_replace,
            });
            self.record(Outcome::Moved, idx);
            let (ext, size) = (self.cur_ext.clone(), self.cur_size);
            self.stats
                .add_done(idx, &ext, path, size, None, media.is_some(), false);
            return;
        }

        if let Err(e) = fs::create_dir_all(&target_dir) {
            self.diagnostic(false, path, Some(&target), &format!("mkdir : {e}"));
            self.record(Outcome::Error, idx);
            return;
        }
        if let Err(blocked) = check_directory_path(&target_dir) {
            let reason = format!(
                "Dossier cible bloqué après création : {}",
                blocked.display()
            );
            self.diagnostic(false, path, Some(&target), &reason);
            self.record(Outcome::Error, idx);
            return;
        }
        if let Some(m) = media {
            let Err(fallback) = self.convert_and_commit(path, &target, &base_name, m, idx) else {
                return;
            };
            // Pas de gain (ou déjà conforme) : repli sur déplacement normal.
            let mut orig = target_dir.join(name);
            if self.rename_on_conflict() {
                match self.free_target(&target_dir, name) {
                    Some(free) => orig = free,
                    None => {
                        self.diagnostic(
                            false,
                            path,
                            Some(&orig),
                            "Aucun suffixe libre trouvé pour renommer la cible.",
                        );
                        self.record(Outcome::Error, idx);
                        return;
                    }
                }
            } else if fs::symlink_metadata(&orig).is_ok()
                && !(self.overwrite_older() && self.target_is_older(path, &orig))
            {
                self.diagnostic(true, path, Some(&orig), &self.exists_reason());
                self.audio_conflict(media);
                self.record(Outcome::Conflict, idx);
                return;
            }
            if m == Media::Audio && fallback == Fallback::Bigger && base_name != name {
                self.warning(
                    path,
                    Some(&orig),
                    "Aucune conversion satisfaisante vers .ogg (résultat plus volumineux) : \
                     original conservé avec son extension d'origine.",
                );
            }
            let moved = self.finish_move(path, &orig, name, idx, true);
            if moved && m == Media::Audio {
                let size = self.cur_size;
                let kind = match fallback {
                    Fallback::Optimal => AudioDone::Optimal,
                    Fallback::Bigger => AudioDone::Moved,
                };
                self.stats.audio_done(kind, size, size);
            }
            return;
        }
        self.finish_move(path, &target, name, idx, false);
    }

    /// Compte une erreur sur un fichier audio.
    fn audio_error(&mut self, media: Media) {
        if media == Media::Audio {
            self.stats.audio.errors += 1;
        }
    }

    /// Sonde un fichier audio et choisit la stratégie (réencodage, remuxage, déjà conforme).
    fn audio_spec(&self, path: &Path) -> Result<(Spec, convert::AudioInfo), String> {
        let info = convert::probe(path)?;
        let src_is_ogg = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("ogg"));
        let plan = convert::plan_audio(&info, src_is_ogg, &self.cfg.audio);
        Ok((Spec::Audio(plan, self.cfg.audio), info))
    }

    /// `Ok(())` = traité (converti ou erreur) ; `Err(_)` = pas de fichier converti, l'original
    /// est à déplacer tel quel.
    fn convert_and_commit(
        &mut self,
        path: &Path,
        target: &Path,
        base_name: &OsStr,
        media: Media,
        idx: Option<usize>,
    ) -> Result<(), Fallback> {
        let tmp_name = format!(
            ".{}.sortfiles-tmp.{}",
            path.file_name().unwrap_or_default().to_string_lossy(),
            target.extension().and_then(|e| e.to_str()).unwrap_or("tmp")
        );
        let target_dir = target.parent().unwrap_or(Path::new("."));
        let tmp = target_dir.join(tmp_name);
        let mut remux_ok = false;
        let mut spec = match media {
            Media::Image => Spec::Image,
            Media::Audio => match self.audio_spec(path) {
                Ok((Spec::Audio(AudioPlan::AlreadyOptimal, _), _)) => {
                    return Err(Fallback::Optimal);
                }
                Ok((spec, info)) => {
                    // Source Opus dans un conteneur Ogg : repli possible vers un remuxage sans perte.
                    remux_ok = info.codec == "opus"
                        && info.container.split(',').any(|c| c == "ogg")
                        && self
                            .cfg
                            .audio
                            .channels
                            .is_none_or(|want| info.channels == Some(want));
                    spec
                }
                Err(e) => {
                    self.diagnostic(false, path, Some(target), &e);
                    self.audio_error(media);
                    self.record(Outcome::Error, idx);
                    return Ok(());
                }
            },
        };
        let _ = fs::remove_file(&tmp);
        if let Err(e) = convert::convert(path, &tmp, spec) {
            let _ = fs::remove_file(&tmp);
            self.diagnostic(false, path, Some(target), &e);
            self.audio_error(media);
            self.record(Outcome::Error, idx);
            return Ok(());
        }
        let measured = |tmp: &Path| match (fs::metadata(path), fs::metadata(tmp)) {
            (Ok(a), Ok(b)) if b.len() > 0 => Some((a.len(), b.len())),
            _ => None,
        };
        let Some((src_len, mut tmp_len)) = measured(&tmp) else {
            let _ = fs::remove_file(&tmp);
            self.diagnostic(
                false,
                path,
                Some(target),
                "Conversion : sortie vide ou illisible.",
            );
            self.audio_error(media);
            self.record(Outcome::Error, idx);
            return Ok(());
        };
        // Un remuxage change le conteneur sans gain attendu : il est accepté à 1 % près.
        let is_remux = |spec: Spec| matches!(spec, Spec::Audio(AudioPlan::Remux, _));
        let acceptable = |spec: Spec, len: u64| {
            if is_remux(spec) {
                len * 100 <= src_len * 101
            } else {
                len < src_len
            }
        };
        if !acceptable(spec, tmp_len) {
            let _ = fs::remove_file(&tmp);
            // Réencodage plus gros mais flux déjà Opus : tenter la copie sans perte vers .ogg.
            let retry = media == Media::Audio
                && !is_remux(spec)
                && remux_ok
                && base_name != path.file_name().unwrap_or_default();
            let remuxed = retry && {
                spec = Spec::Audio(AudioPlan::Remux, self.cfg.audio);
                convert::convert(path, &tmp, spec).is_ok()
                    && measured(&tmp).is_some_and(|(_, len)| {
                        tmp_len = len;
                        acceptable(spec, len)
                    })
            };
            if !remuxed {
                let _ = fs::remove_file(&tmp);
                return Err(Fallback::Bigger);
            }
        }
        let backup = match self.backup_existing(path, target) {
            Ok(b) => b,
            Err(err) => {
                let _ = fs::remove_file(&tmp);
                let outcome = self.report_replace_failure(err, path, target);
                if outcome == Outcome::Conflict {
                    self.audio_conflict(Some(media));
                } else {
                    self.audio_error(media);
                }
                self.record(outcome, idx);
                return Ok(());
            }
        };
        match self.move_resolving(&tmp, target, base_name) {
            Ok(target) => {
                let target = target.as_path();
                let replaced = self.note_replaced(path, target, backup.as_ref());
                let src_hash = self
                    .journal
                    .is_some()
                    .then(|| journal::hash_file(path).ok().map(|h| (h, src_len)))
                    .flatten();
                if self.journal.is_some() && src_hash.is_none() && !self.journal_failed {
                    self.journal_failed = true;
                    eprintln!(
                        "[ERREUR] Écriture du journal impossible : empreinte de la source illisible"
                    );
                }
                if !self.cfg.keep_originals
                    && let Err(e) = fs::remove_file(path)
                {
                    self.diagnostic(
                        false,
                        path,
                        Some(target),
                        &format!("suppression source : {e}"),
                    );
                    self.audio_error(media);
                    self.record(Outcome::Error, idx);
                    return Ok(());
                }
                let pct = 100u64.saturating_sub(tmp_len * 100 / src_len.max(1));
                let renamed = self.note_renamed(path, target, base_name);
                if src_hash.is_some() {
                    let flags = OpFlags {
                        renamed,
                        original_kept: self.cfg.keep_originals,
                        backup: backup.clone(),
                    };
                    self.journal_op(true, path, target, src_hash, flags);
                }
                self.out.emit(&Event {
                    action: Action::Converted,
                    source: path,
                    target: Some(target),
                    rule: self.cur_rule.as_ref(),
                    note: Some({
                        let what = if is_remux(spec) {
                            "remux sans perte".to_string()
                        } else {
                            format!("-{pct}%")
                        };
                        if self.cfg.keep_originals {
                            format!("({what}, original conservé)")
                        } else {
                            format!("({what})")
                        }
                    }),
                    renamed,
                    replaced,
                });
                self.record(Outcome::Moved, idx);
                if !self.cfg.keep_originals {
                    self.mark_emptied(path);
                }
                let ext = self.cur_ext.clone();
                self.stats
                    .add_done(idx, &ext, path, src_len, Some(tmp_len), true, false);
                if media == Media::Audio {
                    let kind = if is_remux(spec) {
                        AudioDone::Remuxed
                    } else {
                        AudioDone::Reencoded
                    };
                    self.stats.audio_done(kind, src_len, tmp_len);
                }
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                if let Some(b) = &backup {
                    self.restore_backup(b, target);
                }
                if e.kind() == io::ErrorKind::AlreadyExists {
                    self.diagnostic(
                        true,
                        path,
                        Some(target),
                        "La cible est apparue pendant le traitement ; source conservée.",
                    );
                    self.audio_conflict(Some(media));
                    self.record(Outcome::Conflict, idx);
                } else {
                    self.diagnostic(false, path, Some(target), &format!("déplacement : {e}"));
                    self.audio_error(media);
                    self.record(Outcome::Error, idx);
                }
            }
        }
        Ok(())
    }

    fn finish_move(
        &mut self,
        path: &Path,
        target: &Path,
        base_name: &OsStr,
        idx: Option<usize>,
        kept: bool,
    ) -> bool {
        let backup = match self.backup_existing(path, target) {
            Ok(b) => b,
            Err(err) => {
                let outcome = self.report_replace_failure(err, path, target);
                self.record(outcome, idx);
                return false;
            }
        };
        match self.move_resolving(path, target, base_name) {
            Ok(target) => {
                let target = target.as_path();
                let renamed = self.note_renamed(path, target, base_name);
                let replaced = self.note_replaced(path, target, backup.as_ref());
                let flags = OpFlags {
                    renamed,
                    original_kept: false,
                    backup: backup.clone(),
                };
                self.journal_op(false, path, target, None, flags);
                self.out.emit(&Event {
                    action: Action::Moved,
                    source: path,
                    target: Some(target),
                    rule: self.cur_rule.as_ref(),
                    note: None,
                    renamed,
                    replaced,
                });
                self.record(Outcome::Moved, idx);
                self.mark_emptied(path);
                let (ext, size) = (self.cur_ext.clone(), self.cur_size);
                self.stats
                    .add_done(idx, &ext, path, size, Some(size), false, kept);
                true
            }
            Err(e) => {
                if let Some(b) = &backup {
                    self.restore_backup(b, target);
                }
                if e.kind() == io::ErrorKind::AlreadyExists {
                    self.diagnostic(
                        true,
                        path,
                        Some(target),
                        "La cible est apparue pendant le traitement ; source conservée.",
                    );
                    self.record(Outcome::Conflict, idx);
                } else {
                    self.diagnostic(false, path, Some(target), &format!("déplacement : {e}"));
                    self.record(Outcome::Error, idx);
                }
                false
            }
        }
    }

    fn overwrite_older(&self) -> bool {
        self.cfg.on_conflict == OnConflict::OverwriteOlder
    }

    fn exists_reason(&self) -> String {
        if self.overwrite_older() {
            "La cible existe déjà et n'est pas un fichier plus ancien que la source ; source conservée."
                .to_string()
        } else {
            "La cible existe déjà (fichier, dossier ou lien) ; source conservée.".to_string()
        }
    }

    /// Cible ordinaire (ni lien ni dossier) strictement plus ancienne que la source.
    fn target_is_older(&self, src: &Path, target: &Path) -> bool {
        let (Ok(t), Ok(s)) = (fs::symlink_metadata(target), fs::metadata(src)) else {
            return false;
        };
        t.file_type().is_file()
            && matches!((t.modified(), s.modified()), (Ok(tm), Ok(sm)) if is_older(tm, sm))
    }

    /// `overwrite-older` : déplace l'ancienne cible vers `<journal>.backups/` pour
    /// libérer le chemin. `Ok(None)` si rien à sauvegarder (cible absente ou autre mode).
    fn backup_existing(&mut self, src: &Path, target: &Path) -> Result<Option<Backup>, ReplaceErr> {
        if !self.overwrite_older() || fs::symlink_metadata(target).is_err() {
            return Ok(None);
        }
        let Some(journal_path) = self.journal.as_ref().map(|j| j.path.clone()) else {
            return Err(ReplaceErr::Conflict);
        };
        if !self.target_is_older(src, target) {
            return Err(ReplaceErr::Conflict);
        }
        let io_err = ReplaceErr::Io;
        let hash = journal::hash_file(target).map_err(io_err)?;
        let size = fs::metadata(target).map(|m| m.len()).map_err(io_err)?;
        let mut dir = journal_path.into_os_string();
        dir.push(".backups");
        let dir = PathBuf::from(dir);
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&dir)
                .map_err(io_err)?;
        }
        let name = target.file_name().unwrap_or_default().to_string_lossy();
        loop {
            self.backup_seq += 1;
            let dest = dir.join(format!("{:06}-{name}", self.backup_seq));
            match move_no_clobber(target, &dest) {
                Ok(()) => {
                    return Ok(Some(Backup {
                        path: dest,
                        size,
                        hash,
                    }));
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(ReplaceErr::Io(e)),
            }
        }
    }

    /// Remet l'ancienne cible en place après un échec du remplacement.
    fn restore_backup(&self, b: &Backup, target: &Path) {
        if let Err(e) = move_no_clobber(&b.path, target) {
            eprintln!(
                "[ERREUR] Restauration de la cible impossible ({e}) ; sauvegarde conservée : {}",
                b.path.display()
            );
        }
    }

    fn report_replace_failure(&mut self, err: ReplaceErr, src: &Path, target: &Path) -> Outcome {
        match err {
            ReplaceErr::Conflict => {
                let reason = self.exists_reason();
                self.diagnostic(true, src, Some(target), &reason);
                Outcome::Conflict
            }
            ReplaceErr::Io(e) => {
                self.diagnostic(
                    false,
                    src,
                    Some(target),
                    &format!("sauvegarde de la cible : {e}"),
                );
                Outcome::Error
            }
        }
    }

    fn rename_on_conflict(&self) -> bool {
        self.cfg.on_conflict == OnConflict::Rename
    }

    /// Premier candidat libre : `name`, puis `name-1`, `name-2`… (extension conservée).
    /// En simulation, écarte aussi les cibles déjà prévues.
    fn free_target(&self, dir: &Path, name: &OsStr) -> Option<PathBuf> {
        (0..=MAX_SUFFIX)
            .map(|n| dir.join(suffixed(name, n)))
            .find(|cand| {
                fs::symlink_metadata(cand).is_err()
                    && !(self.cfg.dry_run
                        && self
                            .planned
                            .iter()
                            .any(|(p, _)| cand.starts_with(p) || p.starts_with(cand)))
            })
    }

    /// Déplace sans écraser ; en `rename`, une cible apparue entre-temps
    /// fait passer au suffixe suivant. Retourne la cible réellement écrite.
    fn move_resolving(&self, from: &Path, target: &Path, base_name: &OsStr) -> io::Result<PathBuf> {
        let exists = |e: &io::Error| e.kind() == io::ErrorKind::AlreadyExists;
        match move_no_clobber(from, target) {
            Ok(()) => Ok(target.to_path_buf()),
            Err(e) if exists(&e) && self.rename_on_conflict() => {
                let dir = target.parent().unwrap_or(Path::new("."));
                for n in 1..=MAX_SUFFIX {
                    let cand = dir.join(suffixed(base_name, n));
                    match move_no_clobber(from, &cand) {
                        Ok(()) => return Ok(cand),
                        Err(e) if exists(&e) => continue,
                        Err(e) => return Err(e),
                    }
                }
                Err(e)
            }
            Err(e) => Err(e),
        }
    }

    /// Compte un remplacement effectif (`backup` présent) ; `true` si compté.
    fn note_replaced(&mut self, path: &Path, target: &Path, backup: Option<&Backup>) -> bool {
        let Some(b) = backup else {
            return false;
        };
        self.push_replaced(path, target, b.path.display().to_string());
        true
    }

    fn push_replaced(&mut self, path: &Path, target: &Path, backup: String) {
        self.stats.replaced += 1;
        self.stats.replaced_details.push(Diag {
            source: path.display().to_string(),
            target: Some(target.display().to_string()),
            cause: backup,
        });
    }

    /// Compte le fichier comme renommé si le nom final diffère du nom visé.
    fn note_renamed(&mut self, path: &Path, target: &Path, base_name: &OsStr) -> bool {
        if target.file_name() == Some(base_name) {
            return false;
        }
        self.stats.renamed += 1;
        self.stats.renamed_details.push(Diag {
            source: path.display().to_string(),
            target: Some(target.display().to_string()),
            cause: "renommé (la cible existait déjà)".to_string(),
        });
        true
    }
}

/// Vrai si la cible est strictement plus ancienne que la source (égalité = non).
fn is_older(target: SystemTime, source: SystemTime) -> bool {
    target < source
}

/// Suffixe maximal essayé avant d'abandonner.
const MAX_SUFFIX: usize = 10_000;

/// `suffixed("a.txt", 2)` = `a-2.txt` ; `n == 0` rend le nom inchangé.
fn suffixed(name: &OsStr, n: usize) -> OsString {
    if n == 0 {
        return name.to_os_string();
    }
    let p = Path::new(name);
    let mut out = p.file_stem().unwrap_or(name).to_os_string();
    out.push(format!("-{n}"));
    if let Some(ext) = p.extension() {
        out.push(".");
        out.push(ext);
    }
    out
}

/// Supprime avec `remove_dir` (refuse les dossiers non vides) les dossiers
/// candidats puis leurs parents, sans jamais remonter jusqu'à `src` inclus.
pub(crate) fn prune_empty(src: &Path, dirs: &BTreeSet<PathBuf>) -> usize {
    let mut removed = 0;
    for dir in dirs.iter().rev() {
        let mut cur = dir.as_path();
        while cur != src && cur.starts_with(src) {
            if fs::remove_dir(cur).is_err() {
                break;
            }
            removed += 1;
            match cur.parent() {
                Some(p) => cur = p,
                None => break,
            }
        }
    }
    removed
}

/// Exécute tout le traitement et retourne le code de sortie.
/// Fichiers de sortie optionnels de l'exécution (chemins déjà validés).
#[derive(Clone, Copy)]
pub struct OutputFiles<'a> {
    pub report: Option<&'a Path>,
    pub journal: Option<&'a Path>,
}

pub fn run(
    cfg: &Config,
    src: PathBuf,
    rules: Vec<ResolvedRule>,
    otherwise: Option<PathBuf>,
    excludes: &scan::Excludes,
    root: &Path,
    files: OutputFiles<'_>,
) -> i32 {
    let OutputFiles {
        report,
        journal: journal_path,
    } = files;
    let dashboard = cfg.dashboard;
    let label = if cfg.dry_run {
        "déplacements prévus"
    } else {
        "fichiers déplacés"
    };
    let n_dests = rules_len_distinct(&rules, otherwise.as_deref());
    let mut engine = Engine::new(cfg, src.clone(), rules, otherwise);
    if let Some(jp) = journal_path {
        let opened = Journal::create(jp).and_then(|mut j| {
            j.header(cfg, &src, root)?;
            Ok(j)
        });
        match opened {
            Ok(j) => engine.journal = Some(j),
            Err(e) => {
                let _ = fs::remove_file(jp);
                eprintln!(
                    "Erreur : création du journal impossible ({}) : {e}",
                    jp.display()
                );
                return 2;
            }
        }
    }

    if dashboard {
        println!("Inventaire des fichiers...");
    }
    let scan::Inventory {
        files,
        complete: inventory_ok,
        excluded,
    } = scan::inventory(&src, excludes);
    engine.stats.excluded = excluded;
    if dashboard && !inventory_ok {
        eprintln!("[ERREUR] Inventaire incomplet ; aucun déplacement effectué.");
        return 1;
    }
    engine.stats.total = files.len();
    engine.stats.started = Some(Instant::now());

    let mut reporter = ui::make_reporter(dashboard, cfg.dry_run, root, n_dests);
    if dashboard {
        println!();
        reporter.update(&engine.stats);
    }
    for path in &files {
        engine.process_file(path);
        engine.stats.processed += 1;
        reporter.update(&engine.stats);
    }
    if !cfg.dry_run {
        engine.prune_dirs();
    }
    engine.stats.elapsed = engine
        .stats
        .started
        .map(|t| t.elapsed())
        .unwrap_or_default()
        .max(Duration::from_millis(1));
    reporter.finish(&engine.stats);

    if !dashboard && !inventory_ok {
        eprintln!("[ERREUR] Parcours de la source incomplet.");
        engine.stats.errors += 1;
    }
    let st = &engine.stats;
    let json = cfg.format == Format::Json;
    if !json {
        let excluded = if st.excluded > 0 {
            format!(", {} exclus", st.excluded)
        } else {
            String::new()
        };
        let renamed = if st.renamed > 0 {
            format!(", {} renommés", st.renamed)
        } else {
            String::new()
        };
        let replaced = if st.replaced > 0 {
            format!(", {} remplacés", st.replaced)
        } else {
            String::new()
        };
        println!(
            "\nBilan : {} {label}, {} non classés, {} conflits, {} erreurs{excluded}{renamed}{replaced}.",
            st.moved, st.unmatched, st.skipped, st.errors
        );
        if st.renamed > 0 {
            println!("Fichiers renommés ({}) :", st.renamed);
            for d in &st.renamed_details {
                println!("  {} -> {}", d.source, d.target.as_deref().unwrap_or("?"));
            }
        }
        if st.replaced > 0 {
            println!("Fichiers remplacés ({}) :", st.replaced);
            for d in &st.replaced_details {
                let backup = if d.cause.is_empty() {
                    String::new()
                } else {
                    format!(" (sauvegarde : {})", d.cause)
                };
                println!(
                    "  {} -> {}{backup}",
                    d.source,
                    d.target.as_deref().unwrap_or("?")
                );
            }
        }
        if !dashboard {
            ui::print_text_summary(st);
        }
    }
    if dashboard {
        print_details(st);
    }
    let mut code = if st.errors == 0 && st.skipped == 0 && !engine.journal_failed {
        0
    } else {
        1
    };
    if let Some(j) = engine.journal.as_mut() {
        let totals = serde_json::json!({
            "deplaces": st.moved, "renommes": st.renamed, "remplaces": st.replaced, "convertis": st.converted,
            "conflits": st.skipped, "erreurs": st.errors, "non_classes": st.unmatched,
        });
        match j.finish(totals) {
            Ok(()) if json => eprintln!("Journal écrit : {}", j.path.display()),
            Ok(()) => {
                println!("Journal écrit : {}", j.path.display());
                if cfg.keep_originals && st.converted > 0 {
                    println!(
                        "Originaux conservés. Pour les supprimer : sort-files clean {}",
                        j.path.display()
                    );
                }
            }
            Err(e) => {
                eprintln!("[ERREUR] Écriture du journal impossible : {e}");
                code = code.max(1);
            }
        }
    }
    if let Some(path) = report {
        let value = crate::report::build(st, cfg, &src, root);
        match crate::report::write(path, &value) {
            // En json, stdout ne porte que les lignes d'action.
            Ok(()) if json => eprintln!("Rapport écrit : {}", path.display()),
            Ok(()) => println!("Rapport écrit : {}", path.display()),
            Err(e) => {
                eprintln!(
                    "[ERREUR] Écriture du rapport impossible ({}) : {e}",
                    path.display()
                );
                code = code.max(1);
            }
        }
    }
    code
}

/// Nombre de destinations distinctes (règles partageant un dossier fusionnées).
fn rules_len_distinct(rules: &[ResolvedRule], otherwise: Option<&Path>) -> usize {
    let mut dirs: Vec<&Path> = rules.iter().map(|r| r.folder.as_path()).collect();
    dirs.extend(otherwise);
    dirs.sort();
    dirs.dedup();
    dirs.len()
}

fn print_details(st: &Stats) {
    eprintln!("\n=== DETAILS DES CONFLITS ({}) ===", st.skipped);
    if st.conflict_details.is_empty() {
        eprintln!("Aucun conflit.");
    }
    for (i, d) in st.conflict_details.iter().enumerate() {
        eprint!("\n[CONFLIT {}]\n{d}", i + 1);
    }
    eprintln!("\n=== DETAILS DES ERREURS ({}) ===", st.errors);
    if st.error_details.is_empty() {
        eprintln!("Aucune erreur.");
    }
    for (i, d) in st.error_details.iter().enumerate() {
        eprint!("\n[ERREUR {}]\n{d}", i + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suffixed_names() {
        let s = |n: &str, k| suffixed(OsStr::new(n), k).to_string_lossy().into_owned();
        assert_eq!(s("a.txt", 0), "a.txt");
        assert_eq!(s("a.txt", 2), "a-2.txt");
        assert_eq!(s("a", 1), "a-1");
        assert_eq!(s(".env", 1), ".env-1");
        assert_eq!(s("a.tar.gz", 1), "a.tar-1.gz");
    }

    #[test]
    fn prune_only_emptied_chain() {
        let root = std::env::temp_dir().join(format!("sortfiles-prune-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for d in ["a/b/c", "vide", "garde"] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        fs::write(root.join("garde/.DS_Store"), "x").unwrap();
        fs::create_dir_all(root.join("mixte/sous")).unwrap();
        fs::write(root.join("mixte/reste.txt"), "x").unwrap();
        let mut set = BTreeSet::new();
        for d in ["a/b/c", "garde", "mixte/sous"] {
            set.insert(root.join(d));
        }
        let n = prune_empty(&root, &set);
        assert_eq!(n, 4); // c, b, a, mixte/sous
        assert!(!root.join("a").exists());
        assert!(root.join("vide").exists());
        assert!(root.join("garde").exists());
        assert!(root.join("mixte/reste.txt").exists());
        assert!(!root.join("mixte/sous").exists());
        assert!(root.exists());
        let _ = fs::remove_dir_all(&root);
    }
}
