//! Rendu terminal : choix entre dashboard ratatui (TTY) et repli texte.

mod plain;
mod tui;

use crate::engine::{Dest, Stats};
use std::io::{IsTerminal, stdout};
use std::path::Path;
use std::time::Duration;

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
    (st.processed * 100).checked_div(st.total).unwrap_or(100)
}

pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", thousands(n), if n > 1 { many } else { one })
}

/// 12 345 678 -> "11,8 Mo".
pub fn human_bytes(n: u64) -> String {
    const UNITS: [&str; 4] = ["o", "Ko", "Mo", "Go"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} o")
    } else {
        format!("{v:.1} {}", UNITS[u]).replace('.', ",")
    }
}

/// 64 s -> "1 min 04 s" ; < 1 min -> "12,3 s".
pub fn fmt_duration(d: Duration) -> String {
    let secs = d.as_secs();
    if secs >= 3600 {
        format!("{} h {:02} min", secs / 3600, secs % 3600 / 60)
    } else if secs >= 60 {
        format!("{} min {:02} s", secs / 60, secs % 60)
    } else {
        format!("{:.1} s", d.as_secs_f64()).replace('.', ",")
    }
}

/// Fichiers analysés par seconde.
pub fn rate(st: &Stats) -> f64 {
    let s = st.elapsed_now().as_secs_f64();
    if s > 0.0 {
        st.processed as f64 / s
    } else {
        0.0
    }
}

pub fn rate_txt(st: &Stats) -> String {
    format!("{:.1}", rate(st)).replace('.', ",") + " fich./s"
}

/// Gain de compression : (octets économisés, % de la taille source convertie).
pub fn gain(st: &Stats) -> Option<(u64, f64)> {
    (st.compress && !st.dry_run && st.converted > 0 && st.converted_in > 0).then(|| {
        (
            st.saved_bytes,
            st.saved_bytes as f64 * 100.0 / st.converted_in as f64,
        )
    })
}

pub fn gain_txt(st: &Stats) -> String {
    if st.compress && st.keep_originals && !st.dry_run && st.converted > 0 {
        return "aucun (originaux conservés)".to_string();
    }
    match gain(st) {
        Some((b, p)) => format!("−{p:.0} % · {}", human_bytes(b)),
        None => "—".to_string(),
    }
}

/// Ligne de détail d'une destination : volume, convertis, conservés.
pub fn dest_detail(d: &Dest, st: &Stats) -> String {
    let mut s = human_bytes(d.bytes_in);
    if st.compress {
        if st.dry_run {
            s.push_str(&format!(" · {} à convertir", d.converted));
        } else {
            s.push_str(&format!(
                " → {} · {} convertis · {} conservés",
                human_bytes(d.bytes_out),
                d.converted,
                d.kept_original
            ));
        }
    }
    s
}

/// Bilan de la compression audio ; `None` si aucun fichier audio n'a été traité.
pub fn audio_section(st: &Stats) -> Option<Vec<String>> {
    let a = &st.audio;
    if !st.compress || a.detected == 0 {
        return None;
    }
    let o = &st.audio_opts;
    let row = |label: &str, value: String| format!("{label:<29}: {value}");
    let mut l = vec![
        row("Fichiers audio détectés", thousands(a.detected)),
        row("Fichiers réencodés", thousands(a.reencoded)),
        row("Fichiers remuxés", thousands(a.remuxed)),
        row("Déjà optimisés", thousands(a.optimal)),
        row("Déplacés tels quels", thousands(a.moved)),
        row("Ignorés (conflits)", thousands(a.skipped)),
        row("Erreurs", thousands(a.errors)),
    ];
    if st.dry_run {
        l.push(row("Tailles", "non mesurées en simulation".to_string()));
    } else {
        let (label_in, label_out) = if st.keep_originals {
            ("Taille des originaux", "Taille des fichiers produits")
        } else {
            ("Taille initiale", "Taille finale")
        };
        l.push(row(label_in, human_bytes(a.bytes_in)));
        l.push(row(label_out, human_bytes(a.bytes_out)));
        l.push(row(
            "Réduction",
            format!(
                "{} ({} %)",
                human_bytes(a.saved()),
                format!("{:.2}", a.reduction_pct()).replace('.', ",")
            ),
        ));
        if st.keep_originals {
            l.push(row(
                "Espace disque économisé",
                "0 o (originaux conservés ; voir `sort-files clean`)".to_string(),
            ));
        }
    }
    l.push(row("Codec · conteneur", "Opus · Ogg".to_string()));
    l.push(row(
        "Débit cible",
        format!("{} kbit/s", o.bitrate_bps / 1000),
    ));
    l.push(row(
        "Mode VBR",
        o.vbr.map_or("défaut libopus", |v| v.as_str()).to_string(),
    ));
    l.push(row(
        "Niveau de compression",
        o.compression_level
            .map_or("défaut libopus".to_string(), |v| v.to_string()),
    ));
    l.push(row(
        "Canaux",
        o.channels.map_or("source".to_string(), |v| v.to_string()),
    ));
    Some(l)
}

/// Sections de fin : audio, avertissements, par type, non classés par type, meilleurs gains.
pub fn sections(st: &Stats) -> Vec<(String, Vec<String>)> {
    const TOP: usize = 5;
    let mut out = Vec::new();
    if let Some(lines) = audio_section(st) {
        out.push(("COMPRESSION AUDIO".to_string(), lines));
    }
    if !st.warning_details.is_empty() {
        let lines = st
            .warning_details
            .iter()
            .map(|d| format!("{} — {}", d.source, d.cause))
            .collect();
        out.push(("AVERTISSEMENTS".to_string(), lines));
    }
    let mut exts: Vec<_> = st.by_ext.iter().collect();
    exts.sort_by(|a, b| b.1.count.cmp(&a.1.count).then(a.0.cmp(b.0)));
    if !exts.is_empty() {
        let mut lines: Vec<String> = exts
            .iter()
            .take(TOP)
            .map(|(e, x)| {
                format!(
                    "{:<10} {:>8}  {:>10}",
                    e,
                    thousands(x.count),
                    human_bytes(x.bytes)
                )
            })
            .collect();
        if exts.len() > TOP {
            let (c, b) = exts[TOP..]
                .iter()
                .fold((0, 0), |(c, b), (_, x)| (c + x.count, b + x.bytes));
            lines.push(format!(
                "{:<10} {:>8}  {:>10}",
                "autres",
                thousands(c),
                human_bytes(b)
            ));
        }
        out.push(("PAR TYPE".to_string(), lines));
    }
    let mut un: Vec<_> = st.unmatched_ext.iter().collect();
    un.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    if !un.is_empty() {
        let mut lines: Vec<String> = un
            .iter()
            .take(TOP)
            .map(|(e, n)| format!("{:<10} {:>8}", e, thousands(**n)))
            .collect();
        if un.len() > TOP {
            let n: usize = un[TOP..].iter().map(|(_, n)| **n).sum();
            lines.push(format!("{:<10} {:>8}", "autres", thousands(n)));
        }
        out.push(("NON CLASSÉS PAR TYPE".to_string(), lines));
    }
    if !st.top_savings.is_empty() {
        let lines = st
            .top_savings
            .iter()
            .map(|s| {
                let name = s.path.file_name().unwrap_or_default().to_string_lossy();
                let name: String = if name.chars().count() > 32 {
                    name.chars().take(31).chain(['…']).collect()
                } else {
                    name.into_owned()
                };
                let pct = 100.0 - s.after as f64 * 100.0 / s.before.max(1) as f64;
                format!(
                    "{name:<32} {} → {} (−{pct:.0} %)",
                    human_bytes(s.before),
                    human_bytes(s.after)
                )
            })
            .collect();
        out.push(("MEILLEURS GAINS".to_string(), lines));
    }
    out
}

/// Affiche les sections sous forme de texte (dashboard et bilan texte).
pub fn print_sections(st: &Stats, style: Style) {
    if st.dirs_removed > 0 {
        println!(
            "\n{}",
            style.grey(&format!(
                "Dossiers vides supprimés : {}",
                thousands(st.dirs_removed)
            ))
        );
    }
    for (title, lines) in sections(st) {
        println!("\n{}", style.bold(&title));
        for l in lines {
            println!("{}", style.grey(&l));
        }
    }
}

/// Bilan texte hors dashboard : durée, volume, compression.
pub fn print_text_summary(st: &Stats) {
    let mut line = format!(
        "Durée : {} ({}) · Volume : {}",
        fmt_duration(st.elapsed_now()),
        rate_txt(st),
        human_bytes(st.bytes_in)
    );
    if st.compress {
        line.push_str(&format!(
            "\nCompression : {} convertis, {} conservés tels quels, gain {}",
            st.converted,
            st.kept_original,
            gain_txt(st)
        ));
    }
    println!("{line}");
    print_sections(st, Style::detect());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(human_bytes(512), "512 o");
        assert_eq!(human_bytes(1536), "1,5 Ko");
        assert_eq!(human_bytes(5 * 1024 * 1024), "5,0 Mo");
        assert_eq!(fmt_duration(Duration::from_secs(64)), "1 min 04 s");
        assert_eq!(fmt_duration(Duration::from_millis(2500)), "2,5 s");
    }
}
