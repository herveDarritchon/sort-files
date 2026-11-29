//! `sort-files undo` : rejoue un journal à l'envers sans jamais écraser ni
//! toucher un fichier absent ou modifié.

use crate::cli::{Format, UndoConfig};
use crate::journal::{self, Entry};
use crate::paths::move_no_clobber;
use serde_json::json;
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Restore,
    Missing,
    Modified,
    Conflict,
    NotUndoable,
}

/// Décision pure. `target_hash` vaut `None` si la cible est absente ou n'est
/// pas un fichier ordinaire.
pub fn classify(
    converted: bool,
    target_hash: Option<&str>,
    expected_hash: &str,
    source_exists: bool,
) -> Verdict {
    if converted {
        return Verdict::NotUndoable;
    }
    match target_hash {
        None => Verdict::Missing,
        Some(h) if h != expected_hash => Verdict::Modified,
        Some(_) if source_exists => Verdict::Conflict,
        Some(_) => Verdict::Restore,
    }
}

#[derive(Default)]
struct Totals {
    restored: usize,
    missing: usize,
    modified: usize,
    conflicts: usize,
    not_undoable: usize,
    errors: usize,
    dirs_created: usize,
}

fn regular_hash(path: &Path) -> io::Result<Option<String>> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => journal::hash_file(path).map(Some),
        Ok(_) => Ok(None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

struct Reporter {
    json: bool,
    quiet: bool,
}

impl Reporter {
    fn line(
        &self,
        action: &str,
        tag: &str,
        source: &Path,
        target: &Path,
        problem: bool,
        note: &str,
    ) {
        if self.json {
            println!(
                "{}",
                json!({
                    "action": action,
                    "source": source.display().to_string(),
                    "cible": target.display().to_string(),
                    "detail": note,
                })
            );
            return;
        }
        let text = if note.is_empty() {
            format!("[{tag}] {} -> {}", target.display(), source.display())
        } else {
            format!(
                "[{tag}] {} -> {} ({note})",
                target.display(),
                source.display()
            )
        };
        if problem {
            eprintln!("{text}");
        } else if !self.quiet {
            println!("{text}");
        }
    }
}

fn resolve_journal(cfg: &UndoConfig) -> Result<PathBuf, String> {
    if let Some(j) = &cfg.journal {
        let p = PathBuf::from(j);
        return if p.is_file() {
            Ok(p)
        } else {
            Err(format!("Journal introuvable : {j}"))
        };
    }
    let dir = journal::env_default_dir()
        .ok_or("Emplacement des journaux introuvable (HOME absent) : indiquer JOURNAL.")?;
    journal::latest_in(&dir).ok_or_else(|| format!("Aucun journal dans {}.", dir.display()))
}

pub fn run(cfg: &UndoConfig) -> i32 {
    let path = match resolve_journal(cfg) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Erreur : {e}");
            return 2;
        }
    };
    let entries = match fs::read_to_string(&path)
        .map_err(|e| format!("Lecture du journal impossible ({}) : {e}", path.display()))
        .and_then(|t| journal::parse(&t))
    {
        Ok(e) => e,
        Err(e) => {
            eprintln!("Erreur : {e}");
            return 2;
        }
    };
    let json = cfg.format == Format::Json;
    if !json && !cfg.quiet {
        println!("Journal : {}", path.display());
    }
    let totals = undo_entries(
        &entries,
        cfg.dry_run,
        &Reporter {
            json,
            quiet: cfg.quiet,
        },
    );
    if !json {
        let label = if cfg.dry_run {
            "restaurations prévues"
        } else {
            "restaurés"
        };
        println!(
            "\nBilan undo : {} {label}, {} absents, {} modifiés, {} conflits, {} non annulables, {} erreurs, {} dossiers {}.",
            totals.restored,
            totals.missing,
            totals.modified,
            totals.conflicts,
            totals.not_undoable,
            totals.errors,
            totals.dirs_created,
            if cfg.dry_run {
                "à recréer"
            } else {
                "recréés"
            },
        );
    }
    let clean =
        totals.missing + totals.modified + totals.conflicts + totals.not_undoable + totals.errors
            == 0;
    if clean { 0 } else { 1 }
}

fn undo_entries(entries: &[Entry], dry_run: bool, out: &Reporter) -> Totals {
    let mut t = Totals::default();
    let mut planned_dirs: BTreeSet<PathBuf> = BTreeSet::new();
    for e in entries.iter().rev() {
        let (src, dst) = (e.source.as_path(), e.target.as_path());
        if e.converted {
            t.not_undoable += 1;
            out.line(
                "non_annulable",
                "NON ANNULABLE",
                src,
                dst,
                true,
                "conversion : original supprimé, non restaurable",
            );
            continue;
        }
        let hash = match regular_hash(dst) {
            Ok(h) => h,
            Err(err) => {
                t.errors += 1;
                out.line(
                    "erreur",
                    "ERREUR",
                    src,
                    dst,
                    true,
                    &format!("lecture : {err}"),
                );
                continue;
            }
        };
        let source_exists = fs::symlink_metadata(src).is_ok();
        match classify(false, hash.as_deref(), &e.hash_target, source_exists) {
            Verdict::NotUndoable => unreachable!("conversions traitées plus haut"),
            Verdict::Missing => {
                t.missing += 1;
                out.line(
                    "absent",
                    "ABSENT",
                    src,
                    dst,
                    true,
                    "cible absente, rien restauré",
                );
            }
            Verdict::Modified => {
                t.modified += 1;
                out.line(
                    "modifie",
                    "MODIFIE",
                    src,
                    dst,
                    true,
                    "empreinte différente, fichier non touché",
                );
            }
            Verdict::Conflict => {
                t.conflicts += 1;
                out.line(
                    "conflit",
                    "CONFLIT",
                    src,
                    dst,
                    true,
                    "la source existe déjà, rien écrasé",
                );
            }
            Verdict::Restore => restore(e, dry_run, &mut planned_dirs, &mut t, out),
        }
    }
    t
}

fn restore(
    e: &Entry,
    dry_run: bool,
    planned: &mut BTreeSet<PathBuf>,
    t: &mut Totals,
    out: &Reporter,
) {
    let (src, dst) = (e.source.as_path(), e.target.as_path());
    let parent = src.parent().filter(|p| !p.as_os_str().is_empty());
    // Chaque ancêtre manquant (et pas déjà prévu) sera créé.
    let new_dirs: Vec<PathBuf> = parent
        .map(|p| {
            p.ancestors()
                .take_while(|a| !a.exists())
                .filter(|a| !a.as_os_str().is_empty() && !planned.contains(*a))
                .map(Path::to_path_buf)
                .collect()
        })
        .unwrap_or_default();
    if dry_run {
        t.dirs_created += new_dirs.len();
        planned.extend(new_dirs);
        t.restored += 1;
        out.line("simule", "DRY-RUN", src, dst, false, "");
        return;
    }
    if let Some(p) = parent
        && let Err(err) = fs::create_dir_all(p)
    {
        t.errors += 1;
        out.line(
            "erreur",
            "ERREUR",
            src,
            dst,
            true,
            &format!("mkdir : {err}"),
        );
        return;
    }
    match move_no_clobber(dst, src) {
        Ok(()) => {
            t.restored += 1;
            t.dirs_created += new_dirs.len();
            out.line("restaure", "RESTAURE", src, dst, false, "");
        }
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            t.conflicts += 1;
            out.line(
                "conflit",
                "CONFLIT",
                src,
                dst,
                true,
                "la source est apparue, rien écrasé",
            );
        }
        Err(err) => {
            t.errors += 1;
            out.line(
                "erreur",
                "ERREUR",
                src,
                dst,
                true,
                &format!("déplacement : {err}"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_all_cases() {
        assert_eq!(classify(true, Some("h"), "h", false), Verdict::NotUndoable);
        assert_eq!(classify(false, None, "h", false), Verdict::Missing);
        assert_eq!(classify(false, Some("x"), "h", false), Verdict::Modified);
        assert_eq!(classify(false, Some("h"), "h", true), Verdict::Conflict);
        assert_eq!(classify(false, Some("h"), "h", false), Verdict::Restore);
        // Modifié prime sur conflit : le fichier n'est de toute façon pas touché.
        assert_eq!(classify(false, Some("x"), "h", true), Verdict::Modified);
    }
}
