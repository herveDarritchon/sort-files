//! `sort-files clean` : supprime les originaux conservés par
//! `--compress --keep-originals`, après double contrôle d'empreinte.

use crate::cli::{CleanConfig, Format};
use crate::engine::prune_empty;
use crate::journal::{self, Entry};
use crate::undo::{Reporter, regular_hash, resolve_journal};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Converti et original intacts : l'original peut être supprimé.
    Delete,
    ConvertedMissing,
    ConvertedModified,
    /// Original déjà supprimé alors que le converti est intact.
    AlreadyClean,
    OriginalModified,
}

/// Décision pure. Chaque `*_hash` vaut `None` si le fichier est absent ou n'est
/// pas ordinaire. Le converti est vérifié en premier : sans lui, l'original est
/// la seule copie et n'est jamais supprimé.
pub fn classify(
    converted_hash: Option<&str>,
    expected_converted: &str,
    original_hash: Option<&str>,
    expected_original: &str,
) -> Verdict {
    match (converted_hash, original_hash) {
        (None, _) => Verdict::ConvertedMissing,
        (Some(c), _) if c != expected_converted => Verdict::ConvertedModified,
        (_, None) => Verdict::AlreadyClean,
        (_, Some(o)) if o != expected_original => Verdict::OriginalModified,
        _ => Verdict::Delete,
    }
}

#[derive(Default)]
struct Totals {
    deleted: usize,
    already: usize,
    kept: usize,
    ignored: usize,
    errors: usize,
    dirs_removed: usize,
}

pub fn run(cfg: &CleanConfig) -> i32 {
    let path = match resolve_journal(cfg.journal.as_deref()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Erreur : {e}");
            return 2;
        }
    };
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!(
                "Erreur : Lecture du journal impossible ({}) : {e}",
                path.display()
            );
            return 2;
        }
    };
    let entries = match journal::parse(&text) {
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
    let out = Reporter {
        json,
        quiet: cfg.quiet,
    };
    let root = journal::parse_source(&text);
    let mut t = Totals::default();
    let mut emptied: BTreeSet<PathBuf> = BTreeSet::new();
    for e in entries.iter().rev() {
        clean_entry(e, cfg.dry_run, &mut t, &mut emptied, &out);
    }
    if !cfg.dry_run
        && let Some(root) = root
    {
        t.dirs_removed = prune_empty(&root, &emptied);
    }
    if !json {
        println!(
            "\nBilan clean : {} originaux {}, {} déjà nettoyés, {} conservés (anomalie), {} ignorés, {} erreurs, {} dossiers supprimés.",
            t.deleted,
            if cfg.dry_run {
                "à supprimer"
            } else {
                "supprimés"
            },
            t.already,
            t.kept,
            t.ignored,
            t.errors,
            t.dirs_removed
        );
    }
    if t.kept + t.errors == 0 { 0 } else { 1 }
}

fn say(out: &Reporter, action: &str, tag: &str, e: &Entry, problem: bool, note: &str) {
    let (src, dst) = (e.source.as_path(), e.target.as_path());
    let text = format!(
        "[{tag}] {} (converti : {}) — {note}",
        src.display(),
        dst.display()
    );
    out.emit(action, text, src, dst, problem, note);
}

fn clean_entry(
    e: &Entry,
    dry_run: bool,
    t: &mut Totals,
    emptied: &mut BTreeSet<PathBuf>,
    out: &Reporter,
) {
    if !(e.converted && e.original_kept) {
        t.ignored += 1;
        return;
    }
    let (src, dst) = (e.source.as_path(), e.target.as_path());
    let (ch, oh) = match (regular_hash(dst), regular_hash(src)) {
        (Ok(c), Ok(o)) => (c, o),
        (Err(err), _) | (_, Err(err)) => {
            t.errors += 1;
            say(
                out,
                "erreur",
                "ERREUR",
                e,
                true,
                &format!("lecture : {err}"),
            );
            return;
        }
    };
    match classify(ch.as_deref(), &e.hash_target, oh.as_deref(), &e.hash_source) {
        Verdict::ConvertedMissing => {
            t.kept += 1;
            say(
                out,
                "converti_absent",
                "CONVERTI ABSENT",
                e,
                true,
                "original conservé",
            );
        }
        Verdict::ConvertedModified => {
            t.kept += 1;
            say(
                out,
                "converti_modifie",
                "CONVERTI MODIFIE",
                e,
                true,
                "original conservé",
            );
        }
        Verdict::OriginalModified => {
            t.kept += 1;
            say(
                out,
                "original_modifie",
                "ORIGINAL MODIFIE",
                e,
                true,
                "empreinte différente, original conservé",
            );
        }
        Verdict::AlreadyClean => {
            t.already += 1;
            say(
                out,
                "deja_nettoye",
                "DEJA NETTOYE",
                e,
                false,
                "original déjà supprimé",
            );
        }
        Verdict::Delete if dry_run => {
            t.deleted += 1;
            say(
                out,
                "simule",
                "DRY-RUN",
                e,
                false,
                "supprimerait l'original",
            );
        }
        Verdict::Delete => match fs::remove_file(src) {
            Ok(()) => {
                t.deleted += 1;
                if let Some(p) = Path::new(src).parent() {
                    emptied.insert(p.to_path_buf());
                }
                say(out, "supprime", "SUPPRIME", e, false, "original supprimé");
            }
            Err(err) => {
                t.errors += 1;
                say(
                    out,
                    "erreur",
                    "ERREUR",
                    e,
                    true,
                    &format!("suppression : {err}"),
                );
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_cases() {
        let c = classify;
        assert_eq!(c(Some("c"), "c", Some("o"), "o"), Verdict::Delete);
        assert_eq!(c(None, "c", Some("o"), "o"), Verdict::ConvertedMissing);
        assert_eq!(
            c(Some("x"), "c", Some("o"), "o"),
            Verdict::ConvertedModified
        );
        assert_eq!(c(Some("c"), "c", None, "o"), Verdict::AlreadyClean);
        assert_eq!(c(Some("c"), "c", Some("x"), "o"), Verdict::OriginalModified);
        // Sans converti, l'original n'est jamais touché même s'il est absent.
        assert_eq!(c(None, "c", None, "o"), Verdict::ConvertedMissing);
    }
}
