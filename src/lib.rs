//! Read one stream of boot messages and retain only counts for known symptoms.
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
}

struct Rule {
    id: &'static str,
    topics: &'static [Topic],
    summary: &'static str,
    next: &'static str,
    matches: fn(&str) -> bool,
}

use Topic::*;
const RULES: &[Rule] = &[
    Rule {
        id: "regulatory_db",
        topics: &[Wifi, Firmware],
        summary: "Wireless regulatory database load failed",
        next: "Check wireless-regdb and iw reg get. If the driver loads early, check for regulatory.db in the initramfs.",
        matches: |s| {
            s.contains("failed to load regulatory.db")
                || s.contains("firmware load for regulatory.db failed")
        },
    },
    Rule {
        id: "firmware_load",
        topics: &[Firmware],
        summary: "A device firmware request failed",
        next: "Check the kernel journal for a successful fallback before changing firmware packages.",
        matches: |s| {
            s.contains("direct firmware load for ")
                && s.contains(" failed with error ")
                && !s.contains("firmware load for regulatory.db failed")
        },
    },
    Rule {
        id: "unit_failed",
        topics: &[Services],
        summary: "Systemd reported a failed start",
        next: "Check systemctl --failed for current failures and the selected boot journal for earlier attempts.",
        matches: |s| s.starts_with("failed to start "),
    },
    Rule {
        id: "dependency_failed",
        topics: &[Services],
        summary: "A systemd dependency failed",
        next: "Look for an earlier failed unit or device timeout in the same boot.",
        matches: |s| s.starts_with("dependency failed for "),
    },
    Rule {
        id: "mount_failed",
        topics: &[Storage, Services],
        summary: "A filesystem mount failed",
        next: "Compare /etc/fstab with available devices and inspect the mount unit journal.",
        matches: |s| s.starts_with("failed to mount "),
    },
    Rule {
        id: "io_error",
        topics: &[Storage],
        summary: "Block device I/O error detected",
        next: "Check the kernel journal for device resets and review drive health and backups.",
        matches: |s| s.contains("i/o error, dev ") || s.contains("buffer i/o error on dev "),
    },
    Rule {
        id: "oom_kill",
        topics: &[Memory],
        summary: "The kernel killed a process under memory pressure",
        next: "Check the affected cgroup's memory limit and system memory and swap usage.",
        matches: |s| s.contains("out of memory: killed process "),
    },
];

#[derive(Debug)]
pub struct Scan {
    pub lines: usize,
    counts: [usize; RULES.len()],
}

pub fn scan(mut input: impl BufRead) -> io::Result<Scan> {
    let mut scan = Scan {
        lines: 0,
        counts: [0; RULES.len()],
    };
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
        for (count, rule) in scan.counts.iter_mut().zip(RULES) {
            if (rule.matches)(line.trim_start()) {
                *count += 1;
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
    pub summary: &'static str,
    pub next: &'static str,
    pub matches: usize,
    pub previous: Option<usize>,
}

impl Scan {
    pub fn findings(&self, topic: Option<Topic>, previous: Option<&Scan>) -> Vec<Finding> {
        RULES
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
                    summary: rule.summary,
                    next: rule.next,
                    matches,
                    previous,
                })
            })
            .collect()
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
