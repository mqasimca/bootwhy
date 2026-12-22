//! Explicit local snapshots. Never persist unit names, boot IDs or raw messages.
use bootwhy::timing::Timing;
use serde::{Deserialize, Serialize};
use std::{
    env,
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::PathBuf,
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    total_ms: u64,
    firmware_ms: Option<u64>,
    loader_ms: Option<u64>,
    kernel_ms: Option<u64>,
    initrd_ms: Option<u64>,
    userspace_ms: Option<u64>,
    slow_services: usize,
    longest_chain_activation_ms: Option<u64>,
}

fn directory() -> io::Result<PathBuf> {
    let base = env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".local/state"))
        })
        .ok_or(io::ErrorKind::NotFound)?;
    Ok(base.join("bootwhy"))
}

fn files() -> io::Result<Vec<(u32, PathBuf)>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(directory()?)? {
        let entry = entry?;
        let file = entry.file_name();
        let Some(n) = file
            .to_str()
            .and_then(|s| s.strip_prefix("timing-"))
            .and_then(|s| s.strip_suffix(".json"))
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        if !entry.file_type()?.is_file() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        paths.push((n, entry.path()));
    }
    paths.sort_unstable();
    Ok(paths)
}

pub fn record(t: &Timing) -> io::Result<()> {
    let dir = directory()?;
    DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    let number = files()?
        .last()
        .map_or(0, |p| p.0)
        .checked_add(1)
        .ok_or(io::ErrorKind::InvalidData)?;
    let phase = |key: &str| t.phases_ms.get(key).copied();
    let sample = Sample {
        total_ms: t.total_ms,
        firmware_ms: phase("firmware"),
        loader_ms: phase("loader"),
        kernel_ms: phase("kernel"),
        initrd_ms: phase("initrd"),
        userspace_ms: phase("userspace"),
        slow_services: t.slow_services.len(),
        longest_chain_activation_ms: t
            .critical_chain
            .as_ref()
            .and_then(|c| c.activations.first())
            .map(|a| a.duration_ms),
    };
    let bytes = serde_json::to_vec(&sample)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(dir.join(format!("timing-{number}.json")))?;
    file.write_all(&bytes)?;
    file.sync_all()
}

pub fn load() -> io::Result<Vec<Sample>> {
    let paths = files()?;
    if paths.is_empty() {
        return Err(io::ErrorKind::NotFound.into());
    }
    paths
        .iter()
        .skip(paths.len().saturating_sub(30))
        .map(|(_, path)| {
            let mut data = Vec::new();
            fs::File::open(path)?.take(4097).read_to_end(&mut data)?;
            if data.len() > 4096 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(serde_json::from_slice(&data)?)
        })
        .collect()
}

pub fn render(samples: &[Sample], mut out: impl Write) -> io::Result<()> {
    writeln!(out, "Recorded samples (oldest first) | milliseconds")?;
    writeln!(
        out,
        "    Total     Change     Kernel     Initrd  Userspace   Slow services"
    )?;
    let mut previous = None;
    let show = |v: Option<u64>| v.map_or_else(|| "-".to_string(), |n| n.to_string());
    for s in samples {
        let change = previous.map_or_else(
            || "-".to_string(),
            |p: u64| format!("{:+}", i128::from(s.total_ms) - i128::from(p)),
        );
        writeln!(
            out,
            "{:>9} {:>10} {:>10} {:>10} {:>10} {:>15}",
            s.total_ms,
            change,
            show(s.kernel_ms),
            show(s.initrd_ms),
            show(s.userspace_ms),
            s.slow_services
        )?;
        previous = Some(s.total_ms);
    }
    Ok(())
}
