//! Dashboard ratatui en viewport inline (reste dans le scrollback).

use super::{
    Reporter, Style as TextStyle, dest_detail, dest_label, fmt_duration, gain_txt, human_bytes,
    percent, plural, print_sections, rate_txt, thousands,
};
use crate::engine::Stats;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Padding, Paragraph};
use ratatui::{Frame, Terminal, TerminalOptions, Viewport};
use std::io::{Stdout, stdout};
use std::path::{Path, PathBuf};
use std::time::Instant;

const GREEN: Color = Color::Rgb(80, 200, 140);
const YELLOW: Color = Color::Rgb(230, 190, 80);
const RED: Color = Color::Rgb(230, 100, 100);
const GREY: Color = Color::Rgb(170, 170, 180);
const DIM: Color = Color::Rgb(90, 95, 105);

/// Hauteur fixe du dashboard + 3 lignes par destination.
fn needed_height(n_dests: usize) -> u16 {
    (20 + 4 * n_dests) as u16
}

fn fg(c: Color) -> Style {
    Style::default().fg(c)
}

/// Barre pleine largeur (`━` plein, `─` vide), sans libellé.
fn bar(ratio: f64, color: Color, width: u16) -> Paragraph<'static> {
    let w = width as usize;
    let filled = ((ratio.clamp(0.0, 1.0) * w as f64).round() as usize).min(w);
    Paragraph::new(Line::from(vec![
        Span::styled("━".repeat(filled), fg(color)),
        Span::styled("─".repeat(w - filled), fg(DIM)),
    ]))
}

fn card(f: &mut Frame, area: Rect, number: String, color: Color, label: &str) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(fg(DIM))
        .padding(Padding::horizontal(1));
    let lines = vec![
        Line::from(Span::styled(number, fg(color).add_modifier(Modifier::BOLD))),
        Line::from(Span::styled(label.to_string(), fg(GREY))),
    ];
    f.render_widget(Paragraph::new(lines).block(block), area);
}

/// Dessine tout le tableau de bord dans `area`.
pub fn draw(f: &mut Frame, area: Rect, st: &Stats, dry_run: bool, root: &Path) {
    let n = st.dests.len();
    let mut rows = vec![
        Constraint::Length(1), // bannière
        Constraint::Length(1), // jauge
        Constraint::Length(1), // compteur
        Constraint::Length(1),
        Constraint::Length(4), // cartes 1
        Constraint::Length(4), // cartes 2
        Constraint::Length(4), // cartes 3 (volume, durée, gain)
        Constraint::Length(1),
        Constraint::Length(1), // titre
    ];
    rows.extend(std::iter::repeat_n(Constraint::Length(4), n));
    rows.extend([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
    ]);
    let r = Layout::vertical(rows).split(area);

    let banner = if dry_run {
        "MODE SIMULATION — aucun déplacement réel"
    } else {
        "MODE DÉPLACEMENT"
    };
    f.render_widget(Paragraph::new(banner).style(fg(YELLOW)), r[0]);

    let pct = percent(st);
    let line = Layout::horizontal([Constraint::Min(10), Constraint::Length(7)]).split(r[1]);
    f.render_widget(bar(pct as f64 / 100.0, GREEN, line[0].width), line[0]);
    f.render_widget(
        Paragraph::new(format!("{pct} %"))
            .style(fg(GREEN))
            .alignment(Alignment::Right),
        line[1],
    );
    f.render_widget(
        Paragraph::new(format!(
            "{} / {} fichiers analysés",
            thousands(st.processed),
            thousands(st.total)
        ))
        .style(fg(GREY)),
        r[2],
    );

    let moved_label = if dry_run {
        "Déplacements prévus"
    } else {
        "Fichiers déplacés"
    };
    let alert = |n: usize, c: Color| if n > 0 { c } else { GREY };
    let top = Layout::horizontal([Constraint::Ratio(1, 2); 2]).split(r[4]);
    let bottom = Layout::horizontal([Constraint::Ratio(1, 2); 2]).split(r[5]);
    card(f, top[0], thousands(st.moved), GREEN, moved_label);
    card(f, top[1], thousands(st.unmatched), GREY, "Non classés");
    card(
        f,
        bottom[0],
        thousands(st.skipped),
        alert(st.skipped, YELLOW),
        "Conflits",
    );
    card(
        f,
        bottom[1],
        thousands(st.errors),
        alert(st.errors, RED),
        "Erreurs",
    );
    let n3 = if st.compress { 3 } else { 2 };
    let third = Layout::horizontal(vec![Constraint::Ratio(1, n3); n3 as usize]).split(r[6]);
    card(f, third[0], human_bytes(st.bytes_in), GREY, "Volume traité");
    let dur = format!("{} · {}", fmt_duration(st.elapsed_now()), rate_txt(st));
    card(f, third[1], dur, GREY, "Durée · débit");
    if st.compress {
        let g = if st.dry_run {
            "—".to_string()
        } else {
            gain_txt(st)
        };
        card(f, third[2], g, GREEN, "Gain de compression");
    }

    f.render_widget(
        Paragraph::new("BILAN PAR DESTINATION")
            .style(Style::default().add_modifier(Modifier::BOLD)),
        r[8],
    );
    let max = st.dests.iter().map(|d| d.moved).max().unwrap_or(0).max(1);
    for (i, d) in st.dests.iter().enumerate() {
        let cell = r[9 + i];
        let parts = Layout::vertical([Constraint::Length(1); 4]).split(cell);
        let head =
            Layout::horizontal([Constraint::Min(10), Constraint::Length(22)]).split(parts[0]);
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled("📁 ", fg(YELLOW)),
                Span::raw(dest_label(&d.dir, root)),
            ])),
            head[0],
        );
        f.render_widget(
            Paragraph::new(plural(d.moved, "fichier", "fichiers"))
                .style(fg(GREEN))
                .alignment(Alignment::Right),
            head[1],
        );
        f.render_widget(
            bar(d.moved as f64 / max as f64, GREEN, parts[1].width),
            parts[1],
        );
        f.render_widget(
            Paragraph::new(format!(
                "{} conflit(s) · {} erreur{}",
                d.skipped,
                d.errors,
                if d.errors > 1 { "s" } else { "" }
            ))
            .style(fg(GREY)),
            parts[2],
        );
        f.render_widget(Paragraph::new(dest_detail(d, st)).style(fg(GREY)), parts[3]);
    }

    let sep = r[9 + n];
    f.render_widget(
        Paragraph::new("─".repeat(sep.width as usize)).style(fg(DIM)),
        sep,
    );
    let done = st.processed >= st.total;
    let (text, color) = match (done, dry_run, st.errors > 0) {
        (false, _, _) => ("Analyse en cours…", YELLOW),
        (true, _, true) => ("Terminé avec des erreurs.", RED),
        (true, true, false) => ("Simulation terminée. Aucun fichier modifié.", GREEN),
        (true, false, false) => ("Déplacement terminé.", GREEN),
    };
    f.render_widget(Paragraph::new(text).style(fg(color)), r[10 + n]);
}

pub struct TuiReporter {
    term: Terminal<CrosstermBackend<Stdout>>,
    dry_run: bool,
    root: PathBuf,
    last_percent: usize,
    last_tick: u64,
    started: Instant,
    drawn: bool,
}

impl TuiReporter {
    /// None si le terminal est trop petit ou ne répond pas : repli texte.
    pub fn new(dry_run: bool, root: &Path, n_dests: usize) -> Option<Self> {
        let height = needed_height(n_dests);
        let (_, rows) = ratatui::crossterm::terminal::size().ok()?;
        if height + 1 > rows {
            return None;
        }
        let term = Terminal::with_options(
            CrosstermBackend::new(stdout()),
            TerminalOptions {
                viewport: Viewport::Inline(height),
            },
        )
        .ok()?;
        Some(Self {
            term,
            dry_run,
            root: root.to_path_buf(),
            last_percent: usize::MAX,
            last_tick: u64::MAX,
            started: Instant::now(),
            drawn: false,
        })
    }

    fn render(&mut self, st: &Stats) {
        let (dry_run, root) = (self.dry_run, self.root.clone());
        let _ = self.term.draw(|f| draw(f, f.area(), st, dry_run, &root));
        self.drawn = true;
    }
}

impl Reporter for TuiReporter {
    fn update(&mut self, st: &Stats) {
        let pct = percent(st);
        let tick = self.started.elapsed().as_millis() as u64 / 100;
        if self.drawn && pct == self.last_percent && tick == self.last_tick {
            return;
        }
        self.last_percent = pct;
        self.last_tick = tick;
        self.render(st);
    }

    fn finish(&mut self, st: &Stats) {
        self.render(st);
        // Place le curseur sous le viewport pour que la suite s'imprime après.
        let area = self.term.get_frame().area();
        let _ = self
            .term
            .set_cursor_position((0, area.bottom().saturating_sub(1)));
        let _ = self.term.show_cursor();
        println!();
        print_sections(st, TextStyle::detect());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Dest;
    use ratatui::backend::TestBackend;

    fn stats() -> Stats {
        Stats {
            moved: 86,
            unmatched: 1158,
            skipped: 4,
            processed: 1248,
            total: 1248,
            dests: vec![
                Dest {
                    dir: "/r/COF2".into(),
                    moved: 54,
                    skipped: 3,
                    ..Dest::default()
                },
                Dest {
                    dir: "/r/The One Ring/Documents".into(),
                    moved: 32,
                    skipped: 1,
                    ..Dest::default()
                },
            ],
            ..Stats::default()
        }
    }

    #[test]
    fn renders_capture_content() {
        let st = stats();
        let mut term = Terminal::new(TestBackend::new(80, needed_height(2))).unwrap();
        term.draw(|f| draw(f, f.area(), &st, true, Path::new("/r")))
            .unwrap();
        let text: String = term
            .backend()
            .buffer()
            .content()
            .chunks(80)
            .map(|row| row.iter().map(|c| c.symbol()).collect::<String>() + "\n")
            .collect();
        for needle in [
            "MODE SIMULATION — aucun déplacement réel",
            "100 %",
            "1 248 / 1 248 fichiers analysés",
            "Déplacements prévus",
            "1 158",
            "BILAN PAR DESTINATION",
            "COF2",
            "54 fichiers",
            "The One Ring/Documents",
            "32 fichiers",
            "3 conflit(s) · 0 erreur",
            "Simulation terminée. Aucun fichier modifié.",
            "Volume traité",
            "Durée · débit",
        ] {
            assert!(text.contains(needle), "manque {needle:?}\n{text}");
        }
    }
}
