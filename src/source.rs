use bootwhy::{Scan, scan};
use std::{
    fs::File,
    io::{self, BufReader},
    path::Path,
    process::{Command, Stdio},
};

type Result<T> = std::result::Result<T, &'static str>;

fn explain(error: io::Error) -> &'static str {
    match error.kind() {
        io::ErrorKind::UnexpectedEof => "no messages available, check input and journal access",
        io::ErrorKind::InvalidData => "message exceeds 1 MiB",
        _ => "could not read messages",
    }
}

pub fn read(path: Option<&Path>, previous: bool) -> Result<Scan> {
    if let Some(path) = path {
        if path == Path::new("-") {
            return scan(io::stdin().lock()).map_err(explain);
        }
        let file = File::open(path).map_err(|_| "cannot open input file")?;
        return scan(BufReader::new(file)).map_err(explain);
    }
    let boot = if previous { "-1" } else { "0" };
    let mut child = Command::new("journalctl")
        .args([
            "--quiet",
            "--no-pager",
            "-o",
            "cat",
            "-b",
            boot,
            "_TRANSPORT=kernel",
            "+",
            "_PID=1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "cannot start journalctl, try --input")?;
    let output = child.stdout.take().ok_or("journal pipe unavailable")?;
    let result = scan(BufReader::new(output));
    if let Err(error) = result {
        let _ = child.kill();
        let _ = child.wait();
        return Err(
            if previous && error.kind() == io::ErrorKind::UnexpectedEof {
                "previous boot unavailable, check journalctl --list-boots and permissions"
            } else {
                explain(error)
            },
        );
    }
    if !child
        .wait()
        .map_err(|_| "could not wait for journalctl")?
        .success()
    {
        return Err("journalctl failed, check boot availability and journal permissions");
    }
    result.map_err(explain)
}

fn capture(mut command: Command, message: &'static str) -> Result<Vec<u8>> {
    use std::io::Read;
    const MAX: u64 = 16 * 1024 * 1024;
    let mut child = command
        .env("LC_ALL", "C")
        .env("SYSTEMD_COLORS", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| message)?;
    let mut data = Vec::new();
    let output = child.stdout.take().ok_or(message)?;
    if output.take(MAX + 1).read_to_end(&mut data).is_err() || data.len() as u64 > MAX {
        let _ = child.kill();
        let _ = child.wait();
        return Err(message);
    }
    if !child.wait().map_err(|_| message)?.success() || data.is_empty() {
        return Err(message);
    }
    Ok(data)
}

pub fn timing() -> Result<bootwhy::timing::Timing> {
    let analyze = |args: &[&str]| {
        let mut cmd = Command::new("systemd-analyze");
        cmd.args(args);
        capture(
            cmd,
            "timing unavailable, check systemd-analyze time and blame",
        )
    };
    let time = analyze(&["time", "--no-pager"])?;
    let blame = analyze(&["blame", "--no-pager", "--json=short"])
        .or_else(|_| analyze(&["blame", "--no-pager"]))?;
    let mut timing =
        bootwhy::timing::parse(&time, &blame).ok_or("unsupported systemd-analyze output")?;
    timing.critical_chain = analyze(&["critical-chain", "--no-pager"])
        .ok()
        .and_then(|raw| bootwhy::timing::critical_chain(&raw));
    Ok(timing)
}

pub fn regulatory_db(image: &Path) -> Result<bool> {
    let path = image.canonicalize().map_err(|_| "cannot open initramfs")?;
    if !path.is_file() {
        return Err("expected a regular initramfs file");
    }
    let mut cmd = Command::new("lsinitcpio");
    cmd.args(["--list", "--nocolor"]).arg(path);
    let listing = capture(cmd, "cannot list image, check lsinitcpio and image format")?;
    Ok(bootwhy::has_regulatory_db(&listing))
}
