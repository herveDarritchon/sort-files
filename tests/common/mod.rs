//! Helpers partagés des tests d'intégration : sandbox, exécution du binaire, snapshot d'arbre.
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

/// Arborescence temporaire avec `src/` et `dest/` non imbriqués.
pub struct Sandbox {
    pub tmp: TempDir,
    pub src: PathBuf,
    pub dest: PathBuf,
}

pub fn sandbox() -> Sandbox {
    let tmp = tempfile::Builder::new()
        .prefix("sortfiles-it-")
        .tempdir()
        .expect("tmpdir");
    // Chemin canonique : évite les écarts /var vs /private/var (macOS).
    let base = fs::canonicalize(tmp.path()).expect("canonicalize");
    let src = base.join("src");
    let dest = base.join("dest");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dest).unwrap();
    Sandbox { tmp, src, dest }
}

impl Sandbox {
    /// Écrit un fichier (dossiers parents créés) relatif à `src/`.
    pub fn file(&self, rel: &str, content: &str) -> &Self {
        write(&self.src.join(rel), content.as_bytes());
        self
    }

    /// Lance le binaire avec `-s src --destination dest` puis `args`.
    pub fn run(&self, args: &[&str]) -> Output {
        run_in(
            self.tmp.path(),
            &[
                &[
                    "-s",
                    self.src.to_str().unwrap(),
                    "-d",
                    self.dest.to_str().unwrap(),
                ],
                args,
            ]
            .concat(),
        )
    }

    pub fn src_tree(&self) -> BTreeSet<String> {
        tree(&self.src)
    }

    pub fn dest_tree(&self) -> BTreeSet<String> {
        tree(&self.dest)
    }
}

pub fn write(path: &Path, content: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// Exécute le binaire (stdin nul, `PATH` hérité) dans `cwd`.
pub fn run_in(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sort-files"))
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .env("NO_COLOR", "1")
        // Journal par défaut isolé : jamais dans le vrai $HOME.
        .env("XDG_STATE_HOME", state_home(cwd))
        .output()
        .expect("lancement du binaire")
}

/// Dossier d'état (journaux par défaut) utilisé par `run_in` pour `cwd`.
pub fn state_home(cwd: &Path) -> PathBuf {
    cwd.join(".sortfiles-state")
}

pub fn code(out: &Output) -> i32 {
    out.status.code().expect("terminé par signal")
}

pub fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Chemins relatifs triés ; dossiers suffixés par `/`.
pub fn tree(root: &Path) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                set.insert(format!("{rel}/"));
                stack.push(p);
            } else {
                set.insert(rel);
            }
        }
    }
    set
}

pub fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Outil externe disponible dans le `PATH` (même sonde que `convert::has_tool`).
pub fn tool_available(name: &str, flag: &str) -> bool {
    Command::new(name)
        .arg(flag)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}
