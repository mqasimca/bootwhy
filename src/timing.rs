use serde::{Deserialize, Serialize};
use std::io::Write;

#[derive(Serialize)]
pub struct Timing {
    pub critical_chain: Option<Chain>,
    pub total_ms: u64,
    pub phases_ms: std::collections::BTreeMap<&'static str, u64>,
    pub slow_services: Vec<SlowService>,
}

#[derive(Deserialize)]
struct Unit {
    unit: String,
    time: u64,
}

#[derive(Serialize)]
pub struct SlowService {
    pub blame_row: usize,
    pub duration_ms: u64,
}

fn millis(s: &str) -> Option<u64> {
    let mut sum = 0.0;
    let mut parts = s.split_whitespace().peekable();
    parts.peek()?;
    for part in parts {
        let (value, scale) = [
            ("min", 60000.),
            ("ms", 1.),
            ("us", 0.001),
            ("µs", 0.001),
            ("s", 1000.),
            ("h", 3600000.),
        ]
        .into_iter()
        .find_map(|(unit, scale)| part.strip_suffix(unit).map(|v| (v, scale)))?;
        let n: f64 = value.parse().ok()?;
        if !n.is_finite() || n < 0. {
            return None;
        }
        sum += n * scale;
    }
    (sum < u64::MAX as f64).then(|| sum.round() as u64)
}

// Older systemd versions have a plain two-column blame listing. Preserve
// non-service rows so the reported positions match the local command.
fn units(input: &[u8]) -> Option<Vec<Unit>> {
    let text = std::str::from_utf8(input).ok()?.trim();
    if text.starts_with('[') {
        return serde_json::from_slice(input).ok();
    }
    if text.is_empty() {
        return None;
    }
    text.lines()
        .map(|line| {
            let (duration, name) = line.trim().rsplit_once(char::is_whitespace)?;
            if !name.contains('.') {
                return None;
            }
            Some(Unit {
                unit: name.to_owned(),
                time: millis(duration)?.checked_mul(1000)?,
            })
        })
        .collect()
}

pub fn parse(time: &[u8], blame: &[u8]) -> Option<Timing> {
    let line = std::str::from_utf8(time)
        .ok()?
        .lines()
        .next()?
        .strip_prefix("Startup finished in ")?;
    let (phases, total) = line.split_once(" = ")?;
    let mut phases_ms = std::collections::BTreeMap::new();
    for phase in phases.split(" + ") {
        let (duration, label) = phase.strip_suffix(')')?.split_once(" (")?;
        let known = PHASES.into_iter().find(|name| *name == label)?;
        if phases_ms.insert(known, millis(duration)?).is_some() {
            return None;
        }
    }
    let units = units(blame)?;
    let slow_services = units
        .into_iter()
        .enumerate()
        .filter(|(_, u)| u.unit.ends_with(".service") && u.time >= 1_000_000)
        .map(|(index, u)| SlowService {
            blame_row: index + 1,
            duration_ms: u.time / 1000,
        })
        .collect();
    Some(Timing {
        critical_chain: None,
        total_ms: millis(total)?,
        phases_ms,
        slow_services,
    })
}

pub const PHASES: [&str; 5] = ["firmware", "loader", "kernel", "initrd", "userspace"];

impl Timing {
    pub fn phases(&self) -> impl Iterator<Item = (&'static str, u64)> + '_ {
        PHASES
            .into_iter()
            .filter_map(|name| self.phases_ms.get(name).map(|&ms| (name, ms)))
    }

    pub fn render(&self, mut out: impl Write) -> std::io::Result<()> {
        writeln!(out, "Startup finished in {} ms", self.total_ms)?;
        for (name, ms) in self.phases() {
            writeln!(out, "  {name:<10} {ms:>8} ms")?;
        }
        self.render_details(out)
    }

    pub fn render_details(&self, mut out: impl Write) -> std::io::Result<()> {
        writeln!(
            out,
            "\nServices taking at least 1 s to activate ({})",
            self.slow_services.len()
        )?;
        for service in &self.slow_services {
            writeln!(
                out,
                "  blame row {:<5} {:>8} ms",
                service.blame_row, service.duration_ms
            )?;
        }
        writeln!(
            out,
            "Check systemd-analyze blame locally for names. Activations can overlap or occur after startup."
        )?;
        match &self.critical_chain {
            None => writeln!(out, "\ncritical-chain unavailable"),
            Some(chain) => {
                writeln!(
                    out,
                    "\ncritical-chain | {} units (rows exclude legend)",
                    chain.units
                )?;
                if chain.activations.is_empty() {
                    writeln!(out, "  No explicit activation durations reported.")?;
                }
                for (index, node) in chain.tree.iter().enumerate() {
                    let branch = if node.depth == 0 {
                        String::new()
                    } else {
                        format!("{}└─ ", "  ".repeat((node.depth - 1).min(40)))
                    };
                    let duration = node
                        .duration_ms
                        .map_or_else(String::new, |ms| format!(" +{ms} ms"));
                    writeln!(out, "  {:>2}  {branch}{}{duration}", index + 1, node.kind)?;
                }
                writeln!(
                    out,
                    "Inspect systemd-analyze critical-chain for unit names. Durations exclude time waiting for dependencies."
                )
            }
        }
    }
}

#[derive(Serialize, Debug)]
pub struct Chain {
    pub units: usize,
    pub tree: Vec<Node>,
    pub activations: Vec<Activation>,
}

#[derive(Serialize, Debug)]
pub struct Activation {
    pub row: usize,
    pub duration_ms: u64,
}

#[derive(Serialize, Debug)]
pub struct Node {
    pub depth: usize,
    pub kind: &'static str,
    pub duration_ms: Option<u64>,
}

pub fn critical_chain(raw: &[u8]) -> Option<Chain> {
    let text = std::str::from_utf8(raw).ok()?;
    let mut tree = Vec::new();
    let mut activations = Vec::new();
    for line in text.lines() {
        let Some(name) = line.split_whitespace().next() else {
            continue;
        };
        let Some((_, suffix)) = name.rsplit_once('.') else {
            continue;
        };
        let Some(kind) = [
            "target",
            "service",
            "mount",
            "device",
            "socket",
            "timer",
            "slice",
            "scope",
            "path",
            "swap",
            "automount",
        ]
        .into_iter()
        .find(|v| *v == suffix) else {
            continue;
        };
        let depth = if tree.is_empty() {
            0
        } else {
            line.find(['`', '├', '└'])
                .map_or(1, |index| line[..index].chars().count() / 2 + 1)
        };
        let duration_ms = if let Some((_, elapsed)) = line.rsplit_once(" +") {
            let duration_ms = millis(elapsed)?;
            activations.push(Activation {
                row: tree.len() + 1,
                duration_ms,
            });
            Some(duration_ms)
        } else {
            None
        };
        tree.push(Node {
            depth,
            kind,
            duration_ms,
        });
    }
    let units = tree.len();
    activations.sort_by_key(|a| std::cmp::Reverse(a.duration_ms));
    (units > 0).then_some(Chain {
        units,
        activations,
        tree,
    })
}
