//! Résolution et validation des chemins (sans jamais créer de dossier).

use std::fs::{self, OpenOptions};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

/// Résout physiquement les composants existants ; accepte plusieurs niveaux
/// manquants. `..` après un dossier inexistant est refusé (ambigu).
pub fn resolve_directory(raw: &Path, cwd: &Path) -> Option<PathBuf> {
    let full = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        cwd.join(raw)
    };
    let mut current = PathBuf::from("/");
    for comp in full.components() {
        match comp {
            Component::RootDir | Component::Prefix(_) | Component::CurDir => {}
            Component::ParentDir => {
                if !current.is_dir() {
                    return None;
                }
                current = fs::canonicalize(current.join("..")).ok()?;
            }
            Component::Normal(part) => {
                let next = current.join(part);
                if next.is_dir() {
                    current = fs::canonicalize(&next).ok()?;
                } else if fs::symlink_metadata(&next).is_ok() {
                    return None; // fichier ou lien cassé
                } else {
                    current = next;
                }
            }
        }
    }
    Some(current)
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (fs::metadata(a), fs::metadata(b)) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}

/// Refuse `/`, l'imbrication dans les deux sens (aussi par identité de dossier,
/// pour les volumes insensibles à la casse).
pub fn validate_destination(dest: &Path, src: &Path) -> bool {
    if dest == Path::new("/") || dest.starts_with(src) || src.starts_with(dest) {
        return false;
    }
    if dest.ancestors().any(|p| same_dir(p, src)) {
        return false;
    }
    !src.ancestors().any(|p| same_dir(p, dest))
}

/// Refuse liens et fichiers ordinaires sur le chemin d'un dossier cible.
/// Retourne le composant bloquant.
pub fn check_directory_path(dir: &Path) -> Result<(), PathBuf> {
    let mut current = PathBuf::new();
    for comp in dir.components() {
        current.push(comp);
        if let Ok(meta) = fs::symlink_metadata(&current)
            && (meta.file_type().is_symlink() || !meta.is_dir())
        {
            return Err(current);
        }
    }
    Ok(())
}

/// Déplace sans jamais écraser : réserve la cible (`create_new`), puis
/// renomme dessus ; copie + suppression si les volumes diffèrent (EXDEV).
pub fn move_no_clobber(from: &Path, to: &Path) -> io::Result<()> {
    OpenOptions::new().write(true).create_new(true).open(to)?;
    let result = match fs::rename(from, to) {
        Err(e) if e.raw_os_error() == Some(18) => {
            fs::copy(from, to).and_then(|_| fs::remove_file(from))
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sortfiles-paths-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::canonicalize(&d).unwrap()
    }

    #[test]
    fn missing_levels_ok_and_dotdot_after_missing_refused() {
        let t = tmp("res");
        let r = resolve_directory(Path::new("a/b/c"), &t).unwrap();
        assert_eq!(r, t.join("a/b/c"));
        assert!(resolve_directory(Path::new("a/../b"), &t).is_none());
        fs::write(t.join("f"), "x").unwrap();
        assert!(resolve_directory(Path::new("f/x"), &t).is_none());
    }

    #[test]
    fn nesting_refused() {
        let t = tmp("nest");
        let src = t.join("src");
        fs::create_dir_all(&src).unwrap();
        assert!(!validate_destination(&src.join("in"), &src));
        assert!(!validate_destination(&t, &src));
        assert!(validate_destination(&t.join("other"), &src));
    }

    #[test]
    fn blocked_symlink() {
        let t = tmp("blk");
        std::os::unix::fs::symlink(&t, t.join("lnk")).unwrap();
        assert!(check_directory_path(&t.join("lnk/x")).is_err());
        assert!(check_directory_path(&t.join("new/x")).is_ok());
    }
}
