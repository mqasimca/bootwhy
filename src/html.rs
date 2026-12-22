//! Standalone reports. Only fixed labels and aggregate measurements enter the document.
use crate::{Report, history::Sample};
use bootwhy::timing::Timing;
use std::io::{self, Write};

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn start(out: &mut impl Write, title: &str) -> io::Result<()> {
    write!(out, "{}", include_str!("report.html"))?;
    writeln!(out, "<h1>{}</h1>", escape(title))
}

fn finish(out: &mut impl Write) -> io::Result<()> {
    writeln!(
        out,
        "<footer>Bootwhy {} · Local analysis · No raw journal entries included</footer></main></body></html>",
        env!("CARGO_PKG_VERSION")
    )
}

pub fn findings(r: &Report, mut out: impl Write) -> io::Result<()> {
    start(&mut out, "Boot diagnostics")?;
    write!(
        out,
        "<p class=meta>{} · {} nonempty lines · {} findings",
        escape(r.source),
        r.lines,
        r.findings.len()
    )?;
    if let Some(topic) = r.topic {
        write!(out, " · {topic:?}")?;
    }
    if let Some(n) = r.previous_lines {
        write!(out, " · Previous boot {n} lines")?;
    }
    writeln!(out, "</p>")?;
    if let Some(listed) = r.regulatory_db_listed {
        writeln!(
            out,
            "<p>Supplied image · regulatory.db {}</p>",
            if listed { "listed" } else { "not listed" }
        )?;
    }
    if r.findings.is_empty() {
        writeln!(
            out,
            "<p>No known symptoms matched in the available messages.</p>"
        )?;
    }
    for f in &r.findings {
        let level = f.severity.label();
        write!(
            out,
            "<article class={level}><b>{level}</b><h2>{}</h2><p class=meta>Matches {} · {} confidence",
            escape(f.summary),
            f.matches,
            f.confidence
        )?;
        if let Some(n) = f.previous {
            write!(out, " · Previous boot {n}")?;
        }
        writeln!(out, "</p>")?;
        for hint in &f.correlations {
            writeln!(out, "<p class=hint>Possible link · {}</p>", escape(hint))?;
        }
        if f.matches > 0 {
            writeln!(out, "<p>{}</p>", escape(f.next))?;
        } else {
            writeln!(out, "<p>Only observed in the previous boot.</p>")?;
        }
        writeln!(out, "</article>")?;
    }
    writeln!(
        out,
        "<p class=meta>Confidence applies to the symptom. Related messages within 20 lines may concern different devices.</p>"
    )?;
    finish(&mut out)
}

fn bar(out: &mut impl Write, label: &str, value: u64, peak: u64) -> io::Result<()> {
    let width = (100.0 * value as f64 / peak.max(1) as f64).min(100.);
    writeln!(
        out,
        "<div class=row><span>{}</span><div aria-hidden=true><i style=\"width:{width:.2}%\"></i></div><strong>{value} ms</strong></div>",
        escape(label)
    )
}

pub fn timing(t: &Timing, mut out: impl Write) -> io::Result<()> {
    start(&mut out, "Startup timing")?;
    writeln!(
        out,
        "<p class=total>{} ms</p><h2>Startup phases</h2>",
        t.total_ms
    )?;
    for (name, ms) in t.phases() {
        bar(&mut out, name, ms, t.total_ms)?;
    }
    writeln!(
        out,
        "<h2>Service activations of at least one second</h2><p class=meta>Rows refer to systemd-analyze blame. Services can run in parallel or start later.</p>"
    )?;
    let peak = t
        .slow_services
        .iter()
        .map(|s| s.duration_ms)
        .max()
        .unwrap_or_default();
    if t.slow_services.is_empty() {
        writeln!(out, "<p>No matching services.</p>")?;
    }
    for s in &t.slow_services {
        bar(
            &mut out,
            &format!("Row {}", s.blame_row),
            s.duration_ms,
            peak,
        )?;
    }
    writeln!(out, "<h2>Critical chain</h2>")?;
    if let Some(chain) = &t.critical_chain {
        for (i, node) in chain.tree.iter().enumerate() {
            let duration = node
                .duration_ms
                .map_or_else(String::new, |ms| format!(" +{ms} ms"));
            writeln!(
                out,
                "<div class=node style=\"margin-left:{}em\">{} · {}{duration}</div>",
                node.depth.min(10),
                i + 1,
                escape(node.kind)
            )?;
        }
    } else {
        writeln!(out, "<p>Unavailable</p>")?;
    }
    finish(&mut out)
}

pub fn history(samples: &[Sample], mut out: impl Write) -> io::Result<()> {
    start(&mut out, "Boot history")?;
    let peak = samples.iter().map(|s| s.total_ms).max().unwrap_or_default();
    writeln!(
        out,
        "<p class=meta>Oldest first · {} samples · Peak {peak} ms</p>",
        samples.len()
    )?;
    for (i, s) in samples.iter().enumerate() {
        bar(&mut out, &format!("Sample {}", i + 1), s.total_ms, peak)?;
    }
    finish(&mut out)
}
