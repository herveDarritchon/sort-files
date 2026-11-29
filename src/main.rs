mod cli;
mod engine;
mod matcher;
mod paths;
mod scan;
mod ui;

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
    let cfg: Config = match cli::parse_from(&args) {
        Ok(Parsed::Run(c)) => *c,
        Ok(Parsed::Completions(shell)) => {
            let mut cmd = cli::command();
            clap_complete::generate(shell, &mut cmd, "sort-files", &mut std::io::stdout());
            return;
        }
        Err(e) => e.exit(),
    };

    let src = match std::fs::canonicalize(&cfg.source) {
        Ok(p) if p.is_dir() => p,
        _ => fail("SOURCE inaccessible."),
    };
    if src == Path::new("/") {
        fail("SOURCE ne peut pas être la racine /.");
    }
    let cwd = std::fs::canonicalize(".").unwrap_or_else(|_| fail("Répertoire courant inaccessible."));

    let root = match &cfg.root {
        Some(r) => paths::resolve_directory(Path::new(r), &cwd)
            .unwrap_or_else(|| fail(&format!("Racine de destination invalide : {r}"))),
        None => cwd.clone(),
    };
    let resolve_target = |raw: &str| -> Option<PathBuf> {
        let p = Path::new(raw);
        let full = if p.is_absolute() { p.to_path_buf() } else { root.join(p) };
        let dest = paths::resolve_directory(&full, &cwd)?;
        paths::validate_destination(&dest, &src).then_some(dest)
    };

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
        })
        .collect();
    let otherwise = cfg.otherwise.as_ref().map(|o| {
        resolve_target(o).unwrap_or_else(|| {
            fail(&format!(
                "Destination de repli invalide ou imbriquée avec SOURCE : {o}"
            ))
        })
    });

    exit(engine::run(&cfg, src, rules, otherwise, &root));
}
