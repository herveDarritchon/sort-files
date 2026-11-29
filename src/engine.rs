//! Classement et déplacement des fichiers (port de `process_file`).

use crate::cli::{Config, Kind};
use crate::matcher::FileMatch;
use crate::paths::check_directory_path;
use crate::scan;
use crate::ui;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

pub struct ResolvedRule {
    pub pattern: String,
    pub folder: PathBuf,
    pub kind: Kind,
}

pub struct Dest {
    pub dir: PathBuf,
    pub moved: usize,
    pub skipped: usize,
    pub errors: usize,
}

#[derive(Default)]
pub struct Stats {
    pub moved: usize,
    pub skipped: usize,
    pub errors: usize,
    pub unmatched: usize,
    pub read_errors: usize,
    pub processed: usize,
    pub total: usize,
    pub dests: Vec<Dest>,
    pub conflict_details: Vec<String>,
    pub error_details: Vec<String>,
}

impl Stats {
    fn register(&mut self, dir: &Path) {
        if !self.dests.iter().any(|d| d.dir == dir) {
            self.dests.push(Dest {
                dir: dir.to_path_buf(),
                moved: 0,
                skipped: 0,
                errors: 0,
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
}

impl<'a> Engine<'a> {
    pub fn new(
        cfg: &'a Config,
        src: PathBuf,
        rules: Vec<ResolvedRule>,
        otherwise: Option<PathBuf>,
    ) -> Self {
        let mut stats = Stats::default();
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
        }
    }

    fn diagnostic(&mut self, conflict: bool, source: &Path, target: Option<&Path>, reason: &str) {
        let mut msg = format!("  Source : {}\n", source.display());
        if let Some(t) = target {
            msg.push_str(&format!("  Cible  : {}\n", t.display()));
        }
        msg.push_str(&format!("  Cause  : {reason}\n"));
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

    fn dest_index(&self, folder: &Path) -> Option<usize> {
        self.stats.dests.iter().position(|d| d.dir == folder)
    }

    fn classify(&mut self, path: &Path) -> Result<Option<PathBuf>, String> {
        let mut fm = FileMatch::new(path, self.cfg.mode, self.cfg.ignore_case);
        for rule in &self.rules {
            let found = fm.contains(&rule.pattern).map_err(|detail| {
                format!(
                    "Lecture impossible avant classement — règle {} ; {detail}",
                    rule.pattern
                )
            })?;
            if (rule.kind == Kind::Yes && found) || (rule.kind == Kind::Not && !found) {
                return Ok(Some(rule.folder.clone()));
            }
        }
        Ok(self.otherwise.clone())
    }

    pub fn process_file(&mut self, path: &Path) {
        let dashboard = self.cfg.dashboard;
        let target_folder = match self.classify(path) {
            Ok(t) => t,
            Err(reason) => {
                self.diagnostic(false, path, None, &reason);
                self.record(Outcome::Error, None);
                self.stats.read_errors += 1;
                return;
            }
        };
        let Some(base_folder) = target_folder else {
            if !self.cfg.hide_unmatched && !dashboard {
                println!("[NON CLASSE] {}", path.display());
            }
            self.stats.unmatched += 1;
            return;
        };
        let idx = self.dest_index(&base_folder);
        let relative = path.strip_prefix(&self.src).unwrap_or(path);
        let mut target_dir = base_folder;
        if !self.cfg.flat
            && let Some(parent) = relative.parent()
        {
            target_dir = target_dir.join(parent);
        }
        let name = path.file_name().unwrap_or_default();
        let target = target_dir.join(name);

        if let Err(blocked) = check_directory_path(&target_dir) {
            let reason = format!(
                "Dossier cible bloqué (fichier ou lien symbolique) : {}",
                blocked.display()
            );
            self.diagnostic(false, path, Some(&target), &reason);
            self.record(Outcome::Error, idx);
            return;
        }
        if fs::symlink_metadata(&target).is_ok() {
            self.diagnostic(
                true,
                path,
                Some(&target),
                "La cible existe déjà (fichier, dossier ou lien) ; source conservée.",
            );
            self.record(Outcome::Conflict, idx);
            return;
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
                self.record(Outcome::Conflict, idx);
                return;
            }
            self.planned.push((target.clone(), path.to_path_buf()));
            if !dashboard {
                println!("[DRY-RUN] {} -> {}", path.display(), target.display());
            }
            self.record(Outcome::Moved, idx);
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
        match move_no_clobber(path, &target) {
            Ok(()) => {
                if !dashboard {
                    println!("[DEPLACE] {} -> {}", path.display(), target.display());
                }
                self.record(Outcome::Moved, idx);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                self.diagnostic(
                    true,
                    path,
                    Some(&target),
                    "La cible est apparue pendant le traitement ; source conservée.",
                );
                self.record(Outcome::Conflict, idx);
            }
            Err(e) => {
                self.diagnostic(false, path, Some(&target), &format!("déplacement : {e}"));
                self.record(Outcome::Error, idx);
            }
        }
    }
}

/// Déplace sans jamais écraser : réserve la cible (`create_new`), puis
/// renomme dessus ; copie + suppression si les volumes diffèrent (EXDEV).
fn move_no_clobber(from: &Path, to: &Path) -> io::Result<()> {
    OpenOptions::new().write(true).create_new(true).open(to)?;
    let result = match fs::rename(from, to) {
        Err(e) if e.raw_os_error() == Some(18) => fs::copy(from, to).and_then(|_| fs::remove_file(from)),
        other => other,
    };
    if result.is_err() {
        // N'efface que le marqueur vide créé ci-dessus.
        if fs::metadata(to).map(|m| m.len() == 0).unwrap_or(false) && from.exists() {
            let _ = fs::remove_file(to);
        }
    }
    result
}

/// Exécute tout le traitement et retourne le code de sortie.
pub fn run(
    cfg: &Config,
    src: PathBuf,
    rules: Vec<ResolvedRule>,
    otherwise: Option<PathBuf>,
    root: &Path,
) -> i32 {
    let dashboard = cfg.dashboard;
    let label = if cfg.dry_run {
        "déplacements prévus"
    } else {
        "fichiers déplacés"
    };
    let n_dests = rules_len_distinct(&rules, otherwise.as_deref());
    let mut engine = Engine::new(cfg, src.clone(), rules, otherwise);

    if dashboard {
        println!("Inventaire des fichiers...");
    }
    let (files, inventory_ok) = scan::inventory(&src);
    if dashboard && !inventory_ok {
        eprintln!("[ERREUR] Inventaire incomplet ; aucun déplacement effectué.");
        return 1;
    }
    engine.stats.total = files.len();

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
    reporter.finish(&engine.stats);

    if !dashboard && !inventory_ok {
        eprintln!("[ERREUR] Parcours de la source incomplet.");
        engine.stats.errors += 1;
    }
    let st = &engine.stats;
    println!(
        "\nBilan : {} {label}, {} non classés, {} conflits, {} erreurs.",
        st.moved, st.unmatched, st.skipped, st.errors
    );
    if dashboard {
        print_details(st);
    }
    if st.errors == 0 && st.skipped == 0 { 0 } else { 1 }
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
    println!("\n=== DETAILS DES CONFLITS ({}) ===", st.skipped);
    if st.conflict_details.is_empty() {
        println!("Aucun conflit.");
    }
    for (i, d) in st.conflict_details.iter().enumerate() {
        print!("\n[CONFLIT {}]\n{d}", i + 1);
    }
    println!("\n=== DETAILS DES ERREURS ({}) ===", st.errors);
    if st.error_details.is_empty() {
        println!("Aucune erreur.");
    }
    for (i, d) in st.error_details.iter().enumerate() {
        print!("\n[ERREUR {}]\n{d}", i + 1);
    }
}
