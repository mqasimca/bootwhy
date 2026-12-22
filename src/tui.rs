use crate::{hardware, history, source};
use bootwhy::timing::Timing;
use ratatui::{
    crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    layout::{Constraint, Layout},
    style::{Color, Stylize},
    text::Line,
    widgets::{Block, Paragraph, Tabs, Wrap},
};
use std::io::{self, IsTerminal, Write};

const TABS: [&str; 4] = ["Findings", "Timing", "Hardware", "History"];

fn timeline(t: &Timing, selected: usize) -> String {
    let mut text = format!("Startup finished in {} ms\n\n", t.total_ms);
    let phases: Vec<_> = t.phases().collect();
    let active = selected % phases.len().max(1);
    let mut offset = 0u64;
    let mut detail = String::new();
    let scale = |ms: u64| (u128::from(ms) * 36 / u128::from(t.total_ms.max(1))).min(36) as usize;
    for (i, (name, ms)) in phases.into_iter().enumerate() {
        let end = offset.saturating_add(ms);
        let left = scale(offset);
        let width = scale(end).saturating_sub(left).max(usize::from(ms > 0));
        let cursor = if i == active { "▶" } else { " " };
        let bar = format!("{}{}", " ".repeat(left), "█".repeat(width));
        text.push_str(&format!("{cursor} {name:<10} {bar:<37} {ms:>8} ms\n"));
        if i == active {
            let share = ms as f64 * 100.0 / t.total_ms.max(1) as f64;
            detail = format!(
                "\n[ ] select phase    {name} | {offset}–{end} ms | {share:.1}% of startup\n"
            );
        }
        offset = end;
    }
    text.push_str(&detail);
    text
}

fn page(index: usize, timing: &mut Option<Timing>) -> Result<String, &'static str> {
    let mut buf = Vec::new();
    match index {
        0 => {
            let scan = source::read(None, false)?;
            let findings = scan.findings(None, None);
            let report = crate::Report {
                source: "current boot",
                topic: None,
                lines: scan.lines,
                initcall_timings: scan.initcall_timings,
                previous_lines: None,
                findings,
                regulatory_db_listed: None,
            };
            crate::render(&report, false, &mut buf)
        }
        1 => {
            let t = source::timing()?;
            t.render_details(&mut buf)
                .map_err(|_| "cannot render timing")?;
            *timing = Some(t);
            Ok(())
        }
        2 => hardware::local()?.render(&mut buf),
        _ => {
            let samples = history::load().map_err(
                |_| "History unavailable. Run bootwhy --timing --record after each boot.",
            )?;
            if let Ok(timing) = source::timing()
                && let Some(c) = history::compare(&samples, timing.total_ms)
            {
                c.render(&mut buf).map_err(|_| "cannot format comparison")?;
                let _ = writeln!(buf);
            }
            history::render(&samples, &mut buf)
        }
    }
    .map_err(|_| "cannot render report")?;
    String::from_utf8(buf).map_err(|_| "invalid report")
}

fn browse(terminal: &mut ratatui::DefaultTerminal) -> io::Result<()> {
    let mut index = 0;
    let mut scroll = 0u16;
    let mut timing = None;
    let mut selected = 0usize;
    let mut content = page(index, &mut timing).unwrap_or_else(String::from);
    loop {
        terminal.draw(|frame| {
            let [header, tabs, body, footer] = Layout::vertical([
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Min(1),
                Constraint::Length(1),
            ])
            .areas(frame.area());
            frame.render_widget(
                Paragraph::new(" BOOTWHY   /   Local boot diagnostics")
                    .bold()
                    .cyan(),
                header,
            );
            frame.render_widget(
                Tabs::new(TABS)
                    .select(index)
                    .highlight_style(ratatui::style::Style::new().black().on_cyan().bold()),
                tabs,
            );
            let block = Block::bordered().border_style(Color::DarkGray);
            let inner = block.inner(body);
            let combined;
            let body_text = if let Some(t) = &timing {
                combined = timeline(t, selected) + &content;
                combined.as_str()
            } else {
                content.as_str()
            };
            let rows: Vec<_> = body_text
                .lines()
                .map(|line| {
                    let row = Line::from(line);
                    if line.starts_with("[critical]") {
                        row.light_red().bold()
                    } else if line.starts_with("[high]") || line.starts_with("[warning]") {
                        row.yellow()
                    } else if line.starts_with('▶')
                        || line.starts_with("Bootwhy |")
                        || line.starts_with("Startup finished")
                    {
                        row.cyan().bold()
                    } else if line.starts_with("  Possible link") || line.starts_with("[ ]") {
                        row.light_blue()
                    } else {
                        row
                    }
                })
                .collect();
            let text = Paragraph::new(rows).wrap(Wrap { trim: false });
            if inner.width > 0 {
                let max = text
                    .line_count(inner.width)
                    .saturating_sub(inner.height as usize);
                scroll = scroll.min(max.min(u16::MAX as usize) as u16);
            }
            frame.render_widget(text.block(block).scroll((scroll, 0)), body);
            frame.render_widget(
                Paragraph::new(" ← → tabs   ↑ ↓ scroll   r refresh   q quit").cyan(),
                footer,
            );
        })?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => break,
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break,
            KeyCode::Right | KeyCode::Tab => index = (index + 1) % TABS.len(),
            KeyCode::Left | KeyCode::BackTab => index = (index + TABS.len() - 1) % TABS.len(),
            KeyCode::Down | KeyCode::Char('j') => {
                scroll = scroll.saturating_add(1);
                continue;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                scroll = scroll.saturating_sub(1);
                continue;
            }
            KeyCode::Char(c @ ('[' | ']')) if timing.is_some() => {
                let n = timing.as_ref().map_or(1, |t| t.phases().count().max(1));
                selected = (selected + if c == ']' { 1 } else { n - 1 }) % n;
                scroll = 0;
                continue;
            }
            KeyCode::Char('r') => {}
            _ => continue,
        }
        scroll = 0;
        selected = 0;
        timing = None;
        content = page(index, &mut timing).unwrap_or_else(String::from);
    }
    Ok(())
}

pub fn run() -> Result<(), &'static str> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("--tui requires an interactive terminal");
    }
    let mut terminal = ratatui::try_init().map_err(|_| "terminal unavailable")?;
    let result = browse(&mut terminal);
    ratatui::restore();
    result.map_err(|_| "terminal error")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn phase_selection_wraps() -> Result<(), &'static str> {
        let t = bootwhy::timing::parse(
            b"Startup finished in 2s (kernel) + 6s (userspace) = 8s",
            b"[]",
        )
        .ok_or("timing parse failed")?;
        let first = timeline(&t, 0);
        assert!(first.contains("▶ kernel") && first.contains("25.0%"));
        assert!(timeline(&t, 1).contains("2000–8000 ms"));
        assert_eq!(timeline(&t, 2), first);
        Ok(())
    }
}
