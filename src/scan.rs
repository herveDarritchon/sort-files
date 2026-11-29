//! Inventaire récursif des fichiers ordinaires (liens non suivis, cachés ignorés).

use regex::{Regex, RegexBuilder};
use std::fs;
use std::path::{Path, PathBuf};

/// Nom du fichier d'exclusions, lu à la racine de SOURCE.
pub const SORTIGNORE: &str = ".sortignore";

/// Motifs d'exclusion appliqués au chemin relatif à SOURCE (séparateur `/`).
#[derive(Default)]
pub struct Excludes {
    patterns: Vec<Regex>,
}

impl Excludes {
    /// Compile les motifs ; l'erreur nomme le motif fautif.
    pub fn new<S: AsRef<str>>(patterns: &[S], ignore_case: bool) -> Result<Self, String> {
        let patterns = patterns
            .iter()
            .map(|p| {
                RegexBuilder::new(p.as_ref())
                    .case_insensitive(ignore_case)
                    .build()
                    .map_err(|e| {
                        format!(
                            "Expression régulière d'exclusion invalide « {} » : {e}",
                            p.as_ref()
                        )
                    })
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { patterns })
    }

    pub fn is_excluded(&self, rel: &str) -> bool {
        self.patterns.iter().any(|re| re.is_match(rel))
    }
}

/// Motifs d'un `.sortignore` : un par ligne, vides et `# commentaires` ignorés.
pub fn parse_sortignore(content: &str) -> Vec<String> {
    content
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect()
}

/// Lit `SOURCE/.sortignore` s'il existe. Contenu non UTF-8 : erreur explicite.
pub fn read_sortignore(src: &Path) -> Result<Vec<String>, String> {
    let path = src.join(SORTIGNORE);
    match fs::read(&path) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(|s| parse_sortignore(&s))
            .map_err(|_| format!("{} n'est pas en UTF-8.", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("Lecture de {} impossible : {e}", path.display())),
    }
}

pub struct Inventory {
    /// Fichiers triés.
    pub files: Vec<PathBuf>,
    /// Parcours sans erreur de lecture ?
    pub complete: bool,
    /// Entrées écartées (un dossier exclu compte pour 1, son contenu n'est pas lu).
    pub excluded: usize,
}

pub fn inventory(src: &Path, excludes: &Excludes) -> Inventory {
    let mut files = Vec::new();
    let mut ok = true;
    let mut excluded = 0;
    let mut stack = vec![src.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => {
                ok = false;
                continue;
            }
        };
        for entry in entries {
            let Ok(entry) = entry else {
                ok = false;
                continue;
            };
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let t = match entry.file_type() {
                Ok(t) if t.is_dir() || t.is_file() => t,
                Ok(_) => continue,
                Err(_) => {
                    ok = false;
                    continue;
                }
            };
            let path = entry.path();
            if !excludes.patterns.is_empty() && excludes.is_excluded(&relative(src, &path)) {
                excluded += 1;
                continue;
            }
            if t.is_dir() {
                stack.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    Inventory {
        files,
        complete: ok,
        excluded,
    }
}

/// Chemin relatif à `src`, séparateur `/`, sans `./` initial.
fn relative(src: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(src).unwrap_or(path);
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_hidden_and_symlinks() {
        let root = std::env::temp_dir().join(format!("sortfiles-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("d/.cache")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::create_dir_all(root.join("real")).unwrap();
        fs::write(root.join("d/ok.txt"), "x").unwrap();
        fs::write(root.join("d/.cache/x"), "x").unwrap();
        fs::write(root.join(".git/config"), "x").unwrap();
        fs::write(root.join(".DS_Store"), "x").unwrap();
        fs::write(root.join("real/f.txt"), "x").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("real/f.txt"), root.join("lnk_file")).unwrap();
            std::os::unix::fs::symlink(root.join("real"), root.join("lnk_dir")).unwrap();
        }
        let inv = inventory(&root, &Excludes::default());
        let (files, ok) = (inv.files, inv.complete);
        let names: Vec<_> = files
            .iter()
            .map(|p| {
                p.strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert!(ok);
        assert_eq!(names, ["d/ok.txt", "real/f.txt"]);
        let _ = fs::remove_dir_all(&root);
    }

    fn names(root: &Path, inv: &Inventory) -> Vec<String> {
        inv.files.iter().map(|p| relative(root, p)).collect()
    }

    #[test]
    fn excludes_prune_dirs_and_count() {
        let root = std::env::temp_dir().join(format!("sortfiles-excl-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("node_modules/pkg/x.js"), "x").unwrap();
        fs::write(root.join("a/keep.txt"), "x").unwrap();
        fs::write(root.join("a/b/Tmp.TMP"), "x").unwrap();
        fs::write(root.join("a/b/ok.txt"), "x").unwrap();
        let ex = Excludes::new(&["^node_modules$", r"\.tmp$"], true).unwrap();
        let inv = inventory(&root, &ex);
        assert_eq!(names(&root, &inv), ["a/b/ok.txt", "a/keep.txt"]);
        assert_eq!(inv.excluded, 2);
        // Sensible à la casse sans -i ; ancrage sur le chemin relatif complet.
        let ex = Excludes::new(&[r"\.tmp$", "^b$"], false).unwrap();
        let inv = inventory(&root, &ex);
        assert_eq!(inv.excluded, 0);
        let ex = Excludes::new(&["^a/b$"], false).unwrap();
        let inv = inventory(&root, &ex);
        assert_eq!(names(&root, &inv), ["a/keep.txt", "node_modules/pkg/x.js"]);
        assert_eq!(inv.excluded, 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sortignore_parsing_and_invalid_pattern() {
        assert_eq!(
            parse_sortignore("# c\n\n^a$\r\n  \n\\.log$\n"),
            ["^a$", "\\.log$"]
        );
        assert!(Excludes::new(&["("], false).is_err());
    }
}
