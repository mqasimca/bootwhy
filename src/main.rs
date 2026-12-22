mod source;
use bootwhy::{Finding, Topic};
use clap::Parser;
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
    /// Check a supplied image for regulatory.db using lsinitcpio
    #[arg(long, value_name = "IMAGE")]
    initramfs: Option<PathBuf>,
    /// Emit JSON
    #[arg(long)]
    json: bool,
}

#[derive(Serialize)]
struct Report {
    source: &'static str,
    topic: Option<Topic>,
    lines: usize,
    previous_lines: Option<usize>,
    findings: Vec<Finding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    regulatory_db_listed: Option<bool>,
}

fn lines(n: usize) -> String {
    format!("{n} nonempty line{}", if n == 1 { "" } else { "s" })
}

fn render(report: &Report, json: bool, mut out: impl Write) -> io::Result<()> {
    if json {
        serde_json::to_writer_pretty(&mut out, report)?;
        return writeln!(out);
    }
    writeln!(out, "Bootwhy | {} | {}", report.source, lines(report.lines))?;
    if let Some(n) = report.previous_lines {
        writeln!(out, "Previous boot | {}", lines(n))?;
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
        write!(out, "\n{} (matches {}", f.summary, f.matches)?;
        if let Some(n) = f.previous {
            write!(out, ", previous boot {n}")?;
        }
        writeln!(out, ")")?;
        if f.matches > 0 {
            writeln!(out, "  {}", f.next)?;
        }
    }
    Ok(())
}

fn run(cli: Cli) -> Result<(), &'static str> {
    if cli.timing {
        let timing = source::timing()?;
        let mut out = io::stdout().lock();
        return written(if cli.json {
            serde_json::to_writer_pretty(&mut out, &timing)
                .map_err(io::Error::from)
                .and_then(|_| writeln!(out))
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
        previous_lines: previous.as_ref().map(|s| s.lines),
        findings,
    };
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
