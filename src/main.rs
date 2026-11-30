mod clean;
mod cli;
mod config_file;
mod convert;
mod engine;
mod journal;
mod matcher;
mod output;
mod paths;
mod report;
mod scan;
mod ui;
mod undo;

use cli::{Config, Parsed};
use engine::ResolvedRule;
use std::path::{Path, PathBuf};
use std::process::exit;

fn fail(msg: &str) -> ! {
    eprintln!("Erreur : {msg}");
    exit(2);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("clean") {
        let rest: Vec<String> = std::iter::once(args[0].clone())
            .chain(args[2..].iter().cloned())
            .collect();
        match cli::parse_clean(&rest) {
            Ok(c) => exit(clean::run(&c)),
            Err(e) => e.exit(),
        }
    }
    if args.get(1).map(String::as_str) == Some("undo") {
        let rest: Vec<String> = std::iter::once(args[0].clone())
            .chain(args[2..].iter().cloned())
            .collect();
        match cli::parse_undo(&rest) {
            Ok(c) => exit(undo::run(&c)),
            Err(e) => e.exit(),
        }
    }
    let cfg: Config = match cli::parse_from(&args) {
        Ok(Parsed::Run(c)) => *c,
        Ok(Parsed::Completions(shell)) => {
            let mut cmd = cli::command();
            clap_complete::generate(shell, &mut cmd, "sort-files", &mut std::io::stdout());
            return;
        }
        Ok(Parsed::Undo(c)) => exit(undo::run(&c)),
        Ok(Parsed::Clean(c)) => exit(clean::run(&c)),
        Err(e) => e.exit(),
    };

    if cfg.compress
        && !cfg.dry_run
        && let Err(e) = convert::check_tools()
    {
        fail(&e);
    }

    let src = match std::fs::canonicalize(&cfg.source) {
        Ok(p) if p.is_dir() => p,
        _ => fail("SOURCE inaccessible."),
    };
    if src == Path::new("/") {
        fail("SOURCE ne peut pas être la racine /.");
    }
    let cwd =
        std::fs::canonicalize(".").unwrap_or_else(|_| fail("Répertoire courant inaccessible."));

    let root = match &cfg.root {
        Some(r) => paths::resolve_directory(Path::new(r), &cwd)
            .unwrap_or_else(|| fail(&format!("Racine de destination invalide : {r}"))),
        None => cwd.clone(),
    };
    let resolve_target = |raw: &str| -> Option<PathBuf> {
        let p = Path::new(raw);
        let full = if p.is_absolute() {
            p.to_path_buf()
        } else {
            root.join(p)
        };
        let dest = paths::resolve_directory(&full, &cwd)?;
        paths::validate_destination(&dest, &src).then_some(dest)
    };

    let report_path = cfg.report.as_ref().map(|r| {
        let p = Path::new(r);
        let full = if p.is_absolute() {
            p.to_path_buf()
        } else {
            cwd.join(p)
        };
        let parent = full.parent().and_then(|d| std::fs::canonicalize(d).ok());
        let Some(parent) = parent.filter(|d| d.is_dir()) else {
            fail(&format!("Dossier du rapport inexistant : {r}"));
        };
        let file = parent.join(full.file_name().unwrap_or_default());
        if std::fs::symlink_metadata(&file).is_ok() {
            fail(&format!("Le fichier de rapport existe déjà : {r}"));
        }
        if file.starts_with(&src) {
            fail("Le fichier de rapport ne doit pas être dans SOURCE.");
        }
        file
    });

    // Journal : uniquement en exécution réelle ; chemin validé avant tout traitement.
    let journal_path = (!cfg.dry_run).then(|| {
        let (full, explicit) = match &cfg.journal {
            Some(j) => {
                let p = Path::new(j);
                (if p.is_absolute() { p.to_path_buf() } else { cwd.join(p) }, true)
            }
            None => (
                journal::default_path(journal::now_secs(), std::process::id()).unwrap_or_else(
                    || fail("Emplacement du journal introuvable (HOME absent) : utiliser --journal."),
                ),
                false,
            ),
        };
        if explicit {
            let parent = full.parent().and_then(|d| std::fs::canonicalize(d).ok());
            let Some(parent) = parent.filter(|d| d.is_dir()) else {
                fail(&format!("Dossier du journal inexistant : {}", full.display()));
            };
            let file = parent.join(full.file_name().unwrap_or_default());
            if file.starts_with(&src) {
                fail("Le fichier de journal ne doit pas être dans SOURCE.");
            }
            file
        } else {
            if full.starts_with(&src) {
                fail("Le dossier de journal par défaut est dans SOURCE : utiliser --journal.");
            }
            if let Err(e) = journal::ensure_parent(&full) {
                fail(&format!("Dossier du journal inaccessible : {e}"));
            }
            full
        }
    });
    if let Some(j) = &journal_path
        && std::fs::symlink_metadata(j).is_ok()
    {
        fail(&format!(
            "Le fichier de journal existe déjà : {}",
            j.display()
        ));
    }

    // Valider toutes les cibles avant de déplacer le moindre fichier.
    let rules: Vec<ResolvedRule> = cfg
        .rules
        .iter()
        .map(|r| ResolvedRule {
            pattern: r.pattern.clone(),
            folder: resolve_target(&r.folder).unwrap_or_else(|| {
                fail(&format!(
                    "Destination invalide ou imbriquée avec SOURCE : {}",
                    r.folder
                ))
            }),
            kind: r.kind,
            re: regex::bytes::RegexBuilder::new(&r.pattern)
                .case_insensitive(cfg.ignore_case)
                .build()
                .unwrap_or_else(|e| {
                    fail(&format!(
                        "Expression régulière invalide « {} » : {e}",
                        r.pattern
                    ))
                }),
        })
        .collect();
    let otherwise = cfg.otherwise.as_ref().map(|o| {
        resolve_target(o).unwrap_or_else(|| {
            fail(&format!(
                "Destination de repli invalide ou imbriquée avec SOURCE : {o}"
            ))
        })
    });

    // Exclusions (CLI + .sortignore) validées avant tout déplacement.
    let mut patterns = cfg.exclude.clone();
    patterns.extend(scan::read_sortignore(&src).unwrap_or_else(|e| fail(&e)));
    let excludes = scan::Excludes::new(&patterns, cfg.ignore_case).unwrap_or_else(|e| fail(&e));

    exit(engine::run(
        &cfg,
        src,
        rules,
        otherwise,
        &excludes,
        &root,
        engine::OutputFiles {
            report: report_path.as_deref(),
            journal: journal_path.as_deref(),
        },
    ));
}
