//! Inventaire récursif des fichiers ordinaires (liens non suivis).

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
