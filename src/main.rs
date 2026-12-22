mod hardware;
mod history;
mod html;
mod source;
mod tui;
use bootwhy::{Finding, Topic};
use clap::{CommandFactory, Parser};
use serde::Serialize;
use std::{
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

#[derive(Parser)]
#[command(
    version,
    about = "Explain symptoms in Linux kernel and systemd boot messages"
)]
struct Cli {
    /// Limit diagnostics to one topic
    #[arg(value_enum)]
    topic: Option<Topic>,
    /// Inspect the previous boot
    #[arg(long, conflicts_with_all = ["compare", "input"])]
    previous: bool,
    /// Compare current message counts with the previous boot
    #[arg(long, conflicts_with = "input")]
    compare: bool,
    /// Read journalctl -o cat messages from FILE or - for stdin
    #[arg(long, value_name = "FILE")]
    input: Option<PathBuf>,
    /// Show current startup phases and service activations of at least one second
    #[arg(long, conflicts_with_all = ["topic","previous","compare","input","initramfs"])]
    timing: bool,
    /// Save a local numeric snapshot of this timing report
    #[arg(long, requires = "timing")]
    record: bool,
    /// Read the last 30 saved timing samples
    #[arg(long, conflicts_with_all = ["timing","topic","previous","compare","input","initramfs","record"])]
    history: bool,
    /// Check a supplied image for regulatory.db using lsinitcpio
    #[arg(long, value_name = "IMAGE")]
    initramfs: Option<PathBuf>,
    /// Browse diagnostics interactively
    #[arg(long, exclusive = true)]
    tui: bool,
    /// Print the manual in roff format
    #[arg(long, exclusive = true)]
    man: bool,
    /// Print shell completions
    #[arg(long, exclusive = true, value_enum)]
    completions: Option<clap_complete::Shell>,
    /// Summarize local CPU and PCI hardware
    #[arg(long, conflicts_with_all=["timing","topic","previous","compare","input","initramfs","history","record","regression"])]
    hardware: bool,
    /// Check current startup against at least three saved samples
    #[arg(long, conflicts_with_all=["timing","topic","previous","compare","input","initramfs","history","record"])]
    regression: bool,
    /// Print a standalone HTML report for findings, timing or history
    #[arg(long,conflicts_with_all=["json","hardware","regression"])]
    html: bool,
    /// Emit JSON
    #[arg(long)]
    json: bool,
}

#[derive(Serialize)]
struct Report {
    source: &'static str,
    topic: Option<Topic>,
    lines: usize,
    initcall_timings: usize,
    previous_lines: Option<usize>,
    findings: Vec<Finding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    regulatory_db_listed: Option<bool>,
}

fn lines(n: usize) -> String {
    format!("{n} nonempty line{}", if n == 1 { "" } else { "s" })
}

fn json(value: &impl Serialize, mut out: impl Write) -> io::Result<()> {
    serde_json::to_writer_pretty(&mut out, value)?;
    writeln!(out)
}

fn render(report: &Report, json: bool, mut out: impl Write) -> io::Result<()> {
    if json {
        return self::json(report, out);
    }
    writeln!(out, "Bootwhy | {} | {}", report.source, lines(report.lines))?;
    if let Some(n) = report.previous_lines {
        writeln!(out, "Previous boot | {}", lines(n))?;
    }
    if matches!(report.topic, Some(Topic::Kernel | Topic::Drivers)) {
        writeln!(
            out,
            "Kernel initialization timings available | {}",
            report.initcall_timings
        )?;
    }
    if report.findings.is_empty() {
        writeln!(out, "No known symptoms matched in the available messages.")?;
    }
    if let Some(found) = report.regulatory_db_listed {
        writeln!(
            out,
            "Supplied initramfs | regulatory.db {}",
            if found { "listed" } else { "not listed" }
        )?;
    }
    for f in &report.findings {
        write!(
            out,
            "\n[{}] {} (matches {}",
            f.severity.label(),
            f.summary,
            f.matches
        )?;
        if let Some(n) = f.previous {
            write!(out, ", previous boot {n}")?;
        }
        writeln!(out, ") | {} confidence in symptom", f.confidence)?;
        if f.matches > 0 {
            for hint in &f.correlations {
                writeln!(out, "  Possible link | {hint}")?;
            }
            writeln!(out, "  {}", f.next)?;
        }
    }
    Ok(())
}

fn run(cli: Cli) -> Result<(), &'static str> {
    if cli.man {
        return written(clap_mangen::Man::new(Cli::command()).render(&mut io::stdout().lock()));
    }
    if let Some(shell) = cli.completions {
        let mut data = Vec::new();
        clap_complete::generate(shell, &mut Cli::command(), "bootwhy", &mut data);
        return written(io::stdout().lock().write_all(&data));
    }
    if cli.tui {
        return tui::run();
    }
    if cli.hardware {
        let h = hardware::local()?;
        let out = io::stdout().lock();
        return written(if cli.json {
            json(&h, out)
        } else {
            h.render(out)
        });
    }
    if cli.regression {
        let samples = history::load()
            .map_err(|_| "cannot read history, use --timing --record after each boot")?;
        let comparison = history::compare(&samples, source::timing()?.total_ms)
            .ok_or("need at least three recorded samples")?;
        let out = io::stdout().lock();
        return written(if cli.json {
            json(&comparison, out)
        } else {
            comparison.render(out)
        });
    }
    if cli.history {
        let samples = history::load().map_err(
            |_| "no readable timing history, check saved files or use --timing --record",
        )?;
        let out = io::stdout().lock();
        return written(if cli.json {
            json(&samples, out)
        } else if cli.html {
            html::history(&samples, out)
        } else {
            history::render(&samples, out)
        });
    }
    if cli.timing {
        let timing = source::timing()?;
        if cli.record {
            history::record(&timing).map_err(|_| "could not save timing history")?;
        }
        let out = io::stdout().lock();
        return written(if cli.json {
            json(&timing, out)
        } else if cli.html {
            html::timing(&timing, out)
        } else {
            timing.render(out)
        });
    }
    let current = source::read(cli.input.as_deref(), cli.previous)?;
    let previous = cli.compare.then(|| source::read(None, true)).transpose()?;
    let regulatory_db_listed = cli
        .initramfs
        .as_deref()
        .map(source::regulatory_db)
        .transpose()?;
    let mut findings = current.findings(cli.topic, previous.as_ref());
    if let Some(listed) = regulatory_db_listed {
        for finding in &mut findings {
            finding.apply_image_evidence(listed);
        }
    }
    let report = Report {
        regulatory_db_listed,
        source: if cli.input.is_some() {
            "input"
        } else if cli.previous {
            "previous boot"
        } else {
            "current boot"
        },
        topic: cli.topic,
        lines: current.lines,
        initcall_timings: current.initcall_timings,
        previous_lines: previous.as_ref().map(|s| s.lines),
        findings,
    };
    if cli.html {
        return written(html::findings(&report, io::stdout().lock()));
    }
    written(render(&report, cli.json, io::stdout().lock()))
}

fn written(result: io::Result<()>) -> Result<(), &'static str> {
    match result {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(_) => Err("could not write report"),
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("bootwhy: {message}");
            ExitCode::FAILURE
        }
    }
}
