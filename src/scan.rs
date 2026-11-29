//! Inventaire récursif des fichiers ordinaires (liens non suivis, cachés ignorés).

use std::fs;
use std::path::{Path, PathBuf};

/// Retourne (fichiers triés, inventaire complet ?).
pub fn inventory(src: &Path) -> (Vec<PathBuf>, bool) {
    let mut files = Vec::new();
    let mut ok = true;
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
            match entry.file_type() {
                Ok(t) if t.is_dir() => stack.push(entry.path()),
                Ok(t) if t.is_file() => files.push(entry.path()),
                Ok(_) => {}
                Err(_) => ok = false,
            }
        }
    }
    files.sort();
    (files, ok)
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
        let (files, ok) = inventory(&root);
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
}
