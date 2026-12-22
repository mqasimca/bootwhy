use crate::{hardware, history, source};
use ratatui::{
    crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    layout::{Constraint, Layout},
    style::{Color, Stylize},
    widgets::{Block, Paragraph, Tabs, Wrap},
};
use std::io::{self, IsTerminal, Write};

const TABS: [&str; 4] = ["Findings", "Timing", "Hardware", "History"];

fn page(index: usize) -> Result<String, &'static str> {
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
        1 => source::timing()?.render(&mut buf),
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
    let mut content = page(index).unwrap_or_else(String::from);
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
            let text = Paragraph::new(content.as_str()).wrap(Wrap { trim: false });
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
            KeyCode::Char('r') => {}
            _ => continue,
        }
        scroll = 0;
        content = page(index).unwrap_or_else(String::from);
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
