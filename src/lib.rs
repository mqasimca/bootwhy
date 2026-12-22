//! Read one stream of boot messages and retain only aggregate evidence for known symptoms.
use serde::Serialize;
use std::io::{self, BufRead, Read};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Topic {
    Wifi,
    Firmware,
    Services,
    Storage,
    Memory,
    Kernel,
    Drivers,
    Gpu,
    Sleep,
    Pcie,
    Nvme,
    Crash,
}

mod rules;
pub use rules::Severity;
use rules::{LINKS, RULES, init_time, severity};

#[derive(Debug)]
pub struct Scan {
    pub lines: usize,
    pub initcall_timings: usize,
    counts: [usize; RULES.len()],
    linked: [bool; LINKS.len()],
}

pub fn scan(mut input: impl BufRead) -> io::Result<Scan> {
    let mut scan = Scan {
        lines: 0,
        initcall_timings: 0,
        counts: [0; RULES.len()],
        linked: [false; LINKS.len()],
    };
    let mut last_seen = [0usize; LINKS.len()];
    let mut buf = Vec::new();
    const LIMIT: u64 = 1024 * 1024;
    loop {
        buf.clear();
        let n = input.by_ref().take(LIMIT + 1).read_until(b'\n', &mut buf)?;
        if n == 0 {
            break;
        }
        if n as u64 > LIMIT {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if buf.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        scan.lines += 1;
        buf.make_ascii_lowercase();
        let line = String::from_utf8_lossy(&buf);
        if init_time(line.trim()).is_some() {
            scan.initcall_timings += 1;
        }
        for (count, rule) in scan.counts.iter_mut().zip(RULES) {
            if (rule.matches)(line.trim()) {
                *count += 1;
                for (i, &(earlier, later, _)) in LINKS.iter().enumerate() {
                    if rule.id == earlier {
                        last_seen[i] = scan.lines;
                    }
                    if rule.id == later
                        && last_seen[i] > 0
                        && (1..=20).contains(&(scan.lines - last_seen[i]))
                    {
                        scan.linked[i] = true;
                    }
                }
            }
        }
    }
    if scan.lines == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(scan)
}

#[derive(Serialize, Debug)]
pub struct Finding {
    pub id: &'static str,
    pub severity: Severity,
    pub correlations: Vec<&'static str>,
    pub confidence: &'static str,
    pub summary: &'static str,
    pub next: &'static str,
    pub matches: usize,
    pub previous: Option<usize>,
}

impl Scan {
    pub fn findings(&self, topic: Option<Topic>, previous: Option<&Scan>) -> Vec<Finding> {
        let mut findings: Vec<_> = RULES
            .iter()
            .enumerate()
            .filter_map(|(i, rule)| {
                let matches = self.counts[i];
                let previous = previous.map(|s| s.counts[i]);
                if topic.is_some_and(|t| !rule.topics.contains(&t))
                    || (matches == 0 && previous.unwrap_or_default() == 0)
                {
                    return None;
                }
                Some(Finding {
                    id: rule.id,
                    severity: severity(rule.id),
                    correlations: LINKS
                        .iter()
                        .zip(self.linked)
                        .filter_map(|(&(_, later, hint), seen)| {
                            (seen && later == rule.id).then_some(hint)
                        })
                        .collect(),
                    confidence: match rule.id {
                        "probe_timeout" | "suspend_failed" | "amd_timeout" => "medium",
                        _ => "high",
                    },
                    summary: rule.summary,
                    next: rule.next,
                    matches,
                    previous,
                })
            })
            .collect();
        findings.sort_by_key(|finding| finding.severity);
        findings
    }
}
pub mod timing;

/// Match only conventional firmware locations in a plain lsinitcpio listing.
pub fn has_regulatory_db(listing: &[u8]) -> bool {
    String::from_utf8_lossy(listing).lines().any(|line| {
        let path = line.trim_start_matches("./").trim_start_matches('/');
        let path = path.strip_prefix("usr/").unwrap_or(path);
        matches!(
            path,
            "lib/firmware/regulatory.db"
                | "lib/firmware/regulatory.db.zst"
                | "lib/firmware/regulatory.db.xz"
        )
    })
}

impl Finding {
    pub fn apply_image_evidence(&mut self, listed: bool) {
        if self.id != "regulatory_db" || self.matches == 0 {
            return;
        }
        self.next = if listed {
            "The supplied image lists regulatory.db. Verify the booted image, database signature and kernel messages for a later successful load."
        } else {
            "The supplied image lacks a standard regulatory.db entry. Check that this image booted and the driver loaded before the root filesystem was mounted."
        };
    }
}
