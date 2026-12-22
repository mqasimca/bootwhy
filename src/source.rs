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
