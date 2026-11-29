//! Rendu terminal : choix entre dashboard ratatui (TTY) et repli texte.

mod plain;
mod tui;

use crate::engine::Stats;
use std::io::{IsTerminal, stdout};
use std::path::Path;

/// Couleurs activées seulement sur un vrai terminal (hors `NO_COLOR`/`TERM=dumb`).
#[derive(Clone, Copy)]
pub struct Style {
    pub on: bool,
}

impl Style {
    pub fn detect() -> Self {
        let on = stdout().is_terminal()
            && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
            && std::env::var("TERM").map(|t| t != "dumb").unwrap_or(true);
        Self { on }
    }
}

/// Reçoit l'avancement du traitement ; `finish` affiche l'écran final.
pub trait Reporter {
    fn update(&mut self, st: &Stats);
    fn finish(&mut self, st: &Stats);
}

struct NullReporter;

impl Reporter for NullReporter {
    fn update(&mut self, _: &Stats) {}
    fn finish(&mut self, _: &Stats) {}
}

pub fn make_reporter(
    dashboard: bool,
    dry_run: bool,
    root: &Path,
    n_dests: usize,
) -> Box<dyn Reporter> {
    if !dashboard {
        return Box::new(NullReporter);
    }
    let style = Style::detect();
    if style.on
        && let Some(t) = tui::TuiReporter::new(dry_run, root, n_dests)
    {
        return Box::new(t);
    }
    Box::new(plain::PlainReporter::new(style, dry_run, root))
}

/// 1248 -> "1 248".
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// Chemin de destination relatif à la racine quand c'est possible.
pub fn dest_label(dir: &Path, root: &Path) -> String {
    match dir.strip_prefix(root) {
        Ok(rel) if !rel.as_os_str().is_empty() => rel.display().to_string(),
        Ok(_) => ".".to_string(),
        Err(_) => dir.display().to_string(),
    }
}

pub fn percent(st: &Stats) -> usize {
    if st.total == 0 { 100 } else { st.processed * 100 / st.total }
}

pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", thousands(n), if n > 1 { many } else { one })
}
