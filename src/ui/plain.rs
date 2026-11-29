//! Rendu texte (ANSI manuel) : repli hors TTY, `NO_COLOR` ou terminal trop petit.

use super::{
    Reporter, Style, dest_detail, dest_label, fmt_duration, gain_txt, human_bytes, print_sections,
    rate_txt, thousands,
};
use crate::engine::Stats;
use std::io::{Write, stdout};
use std::path::{Path, PathBuf};
use std::time::Instant;

impl Style {
    pub(super) fn paint(&self, code: &str, s: &str) -> String {
        if self.on {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.to_string()
        }
    }
    pub(super) fn green(&self, s: &str) -> String {
        self.paint("38;2;80;200;140", s)
    }
    pub(super) fn yellow(&self, s: &str) -> String {
        self.paint("38;2;230;190;80", s)
    }
    pub(super) fn red(&self, s: &str) -> String {
        self.paint("38;2;230;100;100", s)
    }
    pub(super) fn grey(&self, s: &str) -> String {
        self.paint("38;2;170;170;180", s)
    }
    pub(super) fn dim(&self, s: &str) -> String {
        self.paint("38;2;90;95;105", s)
    }
    pub(super) fn bold(&self, s: &str) -> String {
        self.paint("1", s)
    }
}

fn term_width(style: Style) -> usize {
    if !style.on {
        return 80;
    }
    ratatui::crossterm::terminal::size()
        .map(|(w, _)| w as usize)
        .unwrap_or(80)
        .clamp(60, 110)
}

fn bar(style: Style, width: usize, fraction: f64, colorize: fn(&Style, &str) -> String) -> String {
    let filled = ((fraction.clamp(0.0, 1.0) * width as f64).round() as usize).min(width);
    format!(
        "{}{}",
        colorize(&style, &"━".repeat(filled)),
        style.dim(&"─".repeat(width - filled))
    )
}

/// Barre `[####----]` avec compteurs, rafraîchie sur une seule ligne en TTY,
/// par paliers de 10 % sinon.
pub struct Progress {
    enabled: bool,
    live: bool,
    style: Style,
    line_active: bool,
    last_percent: i64,
    last_tick: i64,
    last_bucket: i64,
    start: Instant,
}

impl Progress {
    pub fn new(enabled: bool, style: Style) -> Self {
        Self {
            enabled,
            live: enabled && style.on,
            style,
            line_active: false,
            last_percent: -1,
            last_tick: -1,
            last_bucket: -1,
            start: Instant::now(),
        }
    }

    pub fn update(&mut self, st: &Stats, action_label: &str) {
        if !self.enabled {
            return;
        }
        let done = st.processed >= st.total;
        let percent = if st.total == 0 {
            100
        } else {
            st.processed * 100 / st.total
        } as i64;
        let bucket = percent / 10;
        let tick = self.start.elapsed().as_secs() as i64;
        if self.live {
            if percent == self.last_percent && tick == self.last_tick && self.line_active && !done {
                return;
            }
        } else if bucket == self.last_bucket && !done {
            return;
        }
        self.last_percent = percent;
        self.last_tick = tick;
        self.last_bucket = bucket;
        let filled = (percent / 5) as usize;
        let bar_txt = format!("{}{}", "#".repeat(filled), "-".repeat(20 - filled));
        let tail = format!(
            "{:>3}% | {}/{} | {}:{} | NC:{} | C:{} | E:{} | {} | {}",
            percent,
            st.processed,
            st.total,
            action_label,
            st.moved,
            st.unmatched,
            st.skipped,
            st.errors,
            human_bytes(st.bytes_in),
            rate_txt(st)
        );
        let mut out = stdout().lock();
        if self.live {
            let _ = write!(out, "\r\x1b[K[{}] {}", self.style.green(&bar_txt), tail);
            self.line_active = true;
        } else {
            let _ = writeln!(out, "[{bar_txt}] {tail}");
        }
        let _ = out.flush();
    }

    pub fn finish(&mut self) {
        if self.line_active {
            println!();
            self.line_active = false;
        }
    }
}

fn visible_len(s: &str) -> usize {
    s.chars()
        .map(|c| if c as u32 >= 0x1F300 { 2 } else { 1 })
        .sum()
}

fn pad_right(s: &str, plain_len: usize, width: usize) -> String {
    format!("{s}{}", " ".repeat(width.saturating_sub(plain_len)))
}

fn card(style: Style, width: usize, number: &str, color: &str, label: &str) -> [String; 4] {
    let iw = width - 2;
    let line = |content: String, len: usize| {
        format!(
            "{}{}{}",
            style.dim("│"),
            pad_right(&format!(" {content}"), len + 1, iw),
            style.dim("│")
        )
    };
    let num = style.bold(&style.paint(color, number));
    [
        format!(
            "{}{}{}",
            style.dim("╭"),
            style.dim(&"─".repeat(iw)),
            style.dim("╮")
        ),
        line(num, number.chars().count()),
        line(style.grey(label), label.chars().count()),
        format!(
            "{}{}{}",
            style.dim("╰"),
            style.dim(&"─".repeat(iw)),
            style.dim("╯")
        ),
    ]
}

/// Écran final façon tableau de bord.
fn render_dashboard(st: &Stats, dry_run: bool, root: &Path, style: Style) {
    let width = term_width(style);
    let mut o = String::new();
    let banner = if dry_run {
        "MODE SIMULATION — aucun déplacement réel"
    } else {
        "MODE DÉPLACEMENT"
    };
    o.push_str(&format!("\n{}\n\n", style.yellow(banner)));

    let percent = if st.total == 0 {
        100
    } else {
        st.processed * 100 / st.total
    };
    let pct_txt = format!("{percent} %");
    let track = width.saturating_sub(pct_txt.len() + 2);
    let frac = percent as f64 / 100.0;
    o.push_str(&format!(
        "{}  {}\n",
        bar(style, track, frac, |s, t| s.green(t)),
        style.green(&pct_txt)
    ));
    o.push_str(&format!(
        "{}\n\n",
        style.grey(&format!(
            "{} / {} fichiers analysés",
            thousands(st.processed),
            thousands(st.total)
        ))
    ));

    let cw = (width - 1) / 2;
    let cw3 = (width - 2) / 3;
    let moved_label = if dry_run {
        "Déplacements prévus"
    } else {
        "Fichiers déplacés"
    };
    let nc_color = "38;2;170;170;180";
    let c_color = if st.skipped > 0 {
        "38;2;230;190;80"
    } else {
        nc_color
    };
    let e_color = if st.errors > 0 {
        "38;2;230;100;100"
    } else {
        nc_color
    };
    let row = |cards: Vec<[String; 4]>| -> String {
        (0..4)
            .map(|i| {
                let l: Vec<&str> = cards.iter().map(|c| c[i].as_str()).collect();
                l.join(" ") + "\n"
            })
            .collect::<String>()
    };
    o.push_str(&row(vec![
        card(
            style,
            cw,
            &thousands(st.moved),
            "38;2;80;200;140",
            moved_label,
        ),
        card(style, cw, &thousands(st.unmatched), nc_color, "Non classés"),
    ]));
    o.push_str(&row(vec![
        card(style, cw, &thousands(st.skipped), c_color, "Conflits"),
        card(style, cw, &thousands(st.errors), e_color, "Erreurs"),
    ]));
    let dur = format!("{} · {}", fmt_duration(st.elapsed_now()), rate_txt(st));
    let mut third = vec![
        card(
            style,
            cw3,
            &human_bytes(st.bytes_in),
            nc_color,
            "Volume traité",
        ),
        card(style, cw3, &dur, nc_color, "Durée · débit"),
    ];
    if st.compress {
        let g = if st.dry_run {
            "—".to_string()
        } else {
            gain_txt(st)
        };
        third.push(card(
            style,
            cw3,
            &g,
            "38;2;80;200;140",
            "Gain de compression",
        ));
    }
    o.push_str(&row(third));

    o.push_str(&format!("\n{}\n", style.bold("BILAN PAR DESTINATION")));
    let max = st.dests.iter().map(|d| d.moved).max().unwrap_or(0).max(1);
    for d in &st.dests {
        let label = dest_label(&d.dir, root);
        let count = format!(
            "{} fichier{}",
            thousands(d.moved),
            if d.moved > 1 { "s" } else { "" }
        );
        let left = format!("📁 {label}");
        let gap = width
            .saturating_sub(visible_len(&left) + count.chars().count())
            .max(1);
        o.push_str(&format!(
            "{}{}{}\n",
            style.yellow("📁").to_string() + &format!(" {label}"),
            " ".repeat(gap),
            style.green(&count)
        ));
        o.push_str(&format!(
            "{}\n",
            bar(style, width, d.moved as f64 / max as f64, |s, t| s.green(t))
        ));
        o.push_str(&format!(
            "{}\n",
            style.grey(&format!(
                "{} conflit(s) · {} erreur{}",
                d.skipped,
                d.errors,
                if d.errors > 1 { "s" } else { "" }
            ))
        ));
        o.push_str(&format!("{}\n", style.grey(&dest_detail(d, st))));
    }
    if st.read_errors > 0 {
        o.push_str(&format!(
            "\n{}\n",
            style.red(&format!(
                "Erreurs de lecture avant classement : {}",
                st.read_errors
            ))
        ));
    }
    print!("{o}");
    print_sections(st, style);
    let mut o = String::new();
    o.push_str(&format!("\n{}\n", style.dim(&"─".repeat(width))));
    let footer = match (dry_run, st.errors > 0) {
        (_, true) => style.red("Terminé avec des erreurs."),
        (true, false) => style.green("Simulation terminée. Aucun fichier modifié."),
        (false, false) => style.green("Déplacement terminé."),
    };
    o.push_str(&format!("{footer}\n"));
    print!("{o}");
    let _ = stdout().flush();
}

pub struct PlainReporter {
    progress: Progress,
    style: Style,
    dry_run: bool,
    root: PathBuf,
    action_label: &'static str,
}

impl PlainReporter {
    pub fn new(style: Style, dry_run: bool, root: &Path) -> Self {
        Self {
            progress: Progress::new(true, style),
            style,
            dry_run,
            root: root.to_path_buf(),
            action_label: if dry_run { "Prevu" } else { "Deplace" },
        }
    }
}

impl Reporter for PlainReporter {
    fn update(&mut self, st: &Stats) {
        self.progress.update(st, self.action_label);
    }

    fn finish(&mut self, st: &Stats) {
        self.progress.finish();
        render_dashboard(st, self.dry_run, &self.root, self.style);
    }
}
