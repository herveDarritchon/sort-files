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
    /// Conversion dont l'original est intact : la cible convertie peut être retirée.
    RemoveConverted,
    OriginalMissing,
    OriginalModified,
}

/// Décision pure pour une conversion qui a conservé l'original. Chaque argument
/// `*_hash` vaut `None` si le fichier est absent ou n'est pas ordinaire.
pub fn classify_converted(
    target_hash: Option<&str>,
    expected_target: &str,
    source_hash: Option<&str>,
    expected_source: &str,
) -> Verdict {
    match (target_hash, source_hash) {
        (None, _) => Verdict::Missing,
        (Some(t), _) if t != expected_target => Verdict::Modified,
        (_, None) => Verdict::OriginalMissing,
        (_, Some(s)) if s != expected_source => Verdict::OriginalModified,
        _ => Verdict::RemoveConverted,
    }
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
    removed: usize,
}

pub(crate) fn regular_hash(path: &Path) -> io::Result<Option<String>> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => journal::hash_file(path).map(Some),
        Ok(_) => Ok(None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub(crate) struct Reporter {
    pub json: bool,
    pub quiet: bool,
}

impl Reporter {
    pub(crate) fn line(
        &self,
        action: &str,
        tag: &str,
        source: &Path,
        target: &Path,
        problem: bool,
        note: &str,
    ) {
        let text = if note.is_empty() {
            format!("[{tag}] {} -> {}", target.display(), source.display())
        } else {
            format!(
                "[{tag}] {} -> {} ({note})",
                target.display(),
                source.display()
            )
        };
        self.emit(action, text, source, target, problem, note);
    }

    /// Sortie commune : JSON sur stdout, sinon texte (problèmes sur stderr).
    pub(crate) fn emit(
        &self,
        action: &str,
        text: String,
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
        if problem {
            eprintln!("{text}");
        } else if !self.quiet {
            println!("{text}");
        }
    }
}

pub(crate) fn resolve_journal(journal: Option<&str>) -> Result<PathBuf, String> {
    if let Some(j) = journal {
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
    let path = match resolve_journal(cfg.journal.as_deref()) {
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
        let removed = if totals.removed > 0 {
            format!(
                ", {} convertis {}",
                totals.removed,
                if cfg.dry_run {
                    "à retirer"
                } else {
                    "retirés"
                }
            )
        } else {
            String::new()
        };
        println!(
            "\nBilan undo : {} {label}, {} absents, {} modifiés, {} conflits, {} non annulables, {} erreurs, {} dossiers {}{removed}.",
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
        if e.converted && e.original_kept {
            undo_converted(e, dry_run, &mut t, out);
            continue;
        }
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
            Verdict::NotUndoable
            | Verdict::RemoveConverted
            | Verdict::OriginalMissing
            | Verdict::OriginalModified => unreachable!("conversions traitées plus haut"),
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

/// Retire le fichier converti si, et seulement si, l'original est intact et la
/// cible n'a pas changé depuis le tri.
fn undo_converted(e: &Entry, dry_run: bool, t: &mut Totals, out: &Reporter) {
    let (src, dst) = (e.source.as_path(), e.target.as_path());
    let (th, sh) = match (regular_hash(dst), regular_hash(src)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(err), _) | (_, Err(err)) => {
            t.errors += 1;
            out.line(
                "erreur",
                "ERREUR",
                src,
                dst,
                true,
                &format!("lecture : {err}"),
            );
            return;
        }
    };
    match classify_converted(th.as_deref(), &e.hash_target, sh.as_deref(), &e.hash_source) {
        Verdict::Missing => {
            t.missing += 1;
            out.line(
                "absent",
                "ABSENT",
                src,
                dst,
                true,
                "fichier converti absent",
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
                "fichier converti modifié, non touché",
            );
        }
        Verdict::OriginalMissing => {
            t.missing += 1;
            out.line(
                "original_absent",
                "ORIGINAL ABSENT",
                src,
                dst,
                true,
                "original absent, converti conservé",
            );
        }
        Verdict::OriginalModified => {
            t.modified += 1;
            out.line(
                "original_modifie",
                "ORIGINAL MODIFIE",
                src,
                dst,
                true,
                "original modifié, converti conservé",
            );
        }
        Verdict::RemoveConverted if dry_run => {
            t.removed += 1;
            out.line(
                "simule",
                "DRY-RUN",
                src,
                dst,
                false,
                "retirerait le fichier converti",
            );
        }
        Verdict::RemoveConverted => match fs::remove_file(dst) {
            Ok(()) => {
                t.removed += 1;
                out.line(
                    "retire",
                    "RETIRE",
                    src,
                    dst,
                    false,
                    "fichier converti supprimé, original intact",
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
                    &format!("suppression : {err}"),
                );
            }
        },
        Verdict::Restore | Verdict::Conflict | Verdict::NotUndoable => {
            unreachable!("verdicts de déplacement")
        }
    }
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
    fn classify_converted_cases() {
        let c = classify_converted;
        assert_eq!(c(Some("t"), "t", Some("s"), "s"), Verdict::RemoveConverted);
        assert_eq!(c(None, "t", Some("s"), "s"), Verdict::Missing);
        assert_eq!(c(Some("x"), "t", Some("s"), "s"), Verdict::Modified);
        assert_eq!(c(Some("t"), "t", None, "s"), Verdict::OriginalMissing);
        assert_eq!(c(Some("t"), "t", Some("x"), "s"), Verdict::OriginalModified);
    }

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
