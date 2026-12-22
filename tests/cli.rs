use bootwhy::{Topic, scan};
use serde_json::Value;
use std::{
    io::{self, Write},
    process::{Command, Output, Stdio},
};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

fn cli() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_bootwhy"));
    c.env("PATH", concat!(env!("CARGO_MANIFEST_DIR"), "/tests/bin"))
        .env_remove("FAKE_STATUS");
    c
}

fn pipe(args: &[&str], data: &[u8]) -> io::Result<Output> {
    let mut child = cli()
        .args(["--input", "-"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or(io::ErrorKind::BrokenPipe)?
        .write_all(data)?;
    child.wait_with_output()
}

fn private(output: &Output) {
    for stream in [&output.stdout, &output.stderr] {
        assert!(!String::from_utf8_lossy(stream).contains("PRIVATE_MARKER"));
    }
}

#[test]
fn detects_supported_messages() -> Result {
    for (topic, message, id) in [
        (
            Topic::Firmware,
            "Direct firmware load for mock.bin failed with error -2",
            "firmware_load",
        ),
        (
            Topic::Services,
            "Failed to start example.service",
            "unit_failed",
        ),
        (
            Topic::Services,
            "Dependency failed for example",
            "dependency_failed",
        ),
        (Topic::Storage, "Failed to mount /example", "mount_failed"),
        (Topic::Storage, "I/O error, dev mock", "io_error"),
        (Topic::Storage, "Buffer I/O error on dev mock", "io_error"),
        (
            Topic::Memory,
            "Memory cgroup out of memory: Killed process 123",
            "oom_kill",
        ),
    ] {
        let findings = scan(message.as_bytes())?.findings(Some(topic), None);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].id, id);
    }
    Ok(())
}

#[test]
fn regulatory_failure_is_specific_and_counted_per_line() -> Result {
    let s = scan(&b"Direct firmware load for regulatory.db failed with error -2\ncfg80211: failed to load regulatory.db\nFailed to start mock"[..])?;
    for topic in [Topic::Wifi, Topic::Firmware] {
        let f = s.findings(Some(topic), None);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].id, "regulatory_db");
        assert_eq!(f[0].matches, 2);
    }
    Ok(())
}

#[test]
fn no_raw_messages() -> Result {
    for args in [&[][..], &["--json"]] {
        let out = pipe(args, b"Failed to start PRIVATE_MARKER\xff")?;
        assert!(out.status.success());
        assert!(!out.stdout.is_empty());
        private(&out);
    }
    Ok(())
}

#[test]
fn compare_includes_previous_only_findings() -> Result {
    let out = cli().args(["--compare", "--json"]).output()?;
    private(&out);
    assert!(out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout)?;
    let f = &v["findings"];
    assert_eq!(f[0]["id"], "unit_failed");
    assert_eq!(f[0]["matches"], 0);
    assert_eq!(f[0]["previous"], 1);
    assert_eq!(f[1]["id"], "mount_failed");
    assert_eq!(f[1]["previous"], 0);
    assert_eq!(f[1]["matches"], 1);
    Ok(())
}

#[test]
fn previous_filtered() -> Result {
    let out = cli().args(["wifi", "--previous"]).output()?;
    assert!(out.status.success());
    assert!(String::from_utf8(out.stdout)?.contains("No known symptoms"));
    Ok(())
}

#[test]
fn rejects_partial_journal() -> Result {
    let out = cli().env("FAKE_STATUS", "1").output()?;
    private(&out);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    Ok(())
}

#[test]
fn input_errors() -> Result {
    let missing = cli()
        .args(["--input", "PRIVATE_MARKER/nonexistent"])
        .output()?;
    private(&missing);
    assert_eq!(missing.status.code(), Some(1));
    assert_eq!(pipe(&[], b" \n")?.status.code(), Some(1));
    assert!(scan(&vec![b'x'; 1024 * 1024 + 1][..]).is_err());
    Ok(())
}

#[test]
fn incompatible_flags() -> Result {
    for args in [
        vec!["--previous", "--compare"],
        vec!["--input", "-", "--previous"],
        vec!["--compare", "--input", "-"],
    ] {
        assert_eq!(cli().args(args).output()?.status.code(), Some(2));
    }
    Ok(())
}

#[test]
fn timing_filters_services_and_hides_names() -> Result {
    let out = cli().args(["--timing", "--json"]).output()?;
    assert!(out.status.success());
    private(&out);
    let v: Value = serde_json::from_slice(&out.stdout)?;
    assert_eq!(v["total_ms"], 62350);
    assert_eq!(v["phases_ms"]["userspace"], 62100);
    assert_eq!(
        v["slow_services"],
        serde_json::json!([{"blame_row":2,"duration_ms":1000}])
    );
    let text = cli().arg("--timing").output()?;
    private(&text);
    assert!(String::from_utf8(text.stdout)?.contains("critical-chain"));
    Ok(())
}

#[test]
fn malformed_timing_is_rejected() {
    for invalid in [
        "",
        "NaNs (kernel) = 1s",
        "1s (unknown) = 1s",
        "1s (kernel) = -1s",
        "1s (kernel) = 1days",
    ] {
        let line = format!("Startup finished in {invalid}");
        assert!(bootwhy::timing::parse(line.as_bytes(), b"[]").is_none());
    }
    assert!(bootwhy::timing::parse(b"Startup finished in 1s (kernel) = 1s", b"bad").is_none());
}

#[test]
fn timing_is_current_only() -> Result {
    for arg in ["--compare", "--previous", "memory"] {
        assert_eq!(
            cli().args(["--timing", arg]).output()?.status.code(),
            Some(2)
        );
    }
    Ok(())
}

#[test]
fn image_evidence_changes_wifi_advice() -> Result {
    for (file, listed, expected) in [
        ("Cargo.toml", true, "signature"),
        ("README.md", false, "driver loaded"),
    ] {
        let out = pipe(
            &["--initramfs", file, "--json"],
            b"cfg80211: failed to load regulatory.db",
        )?;
        assert!(out.status.success());
        private(&out);
        let v: Value = serde_json::from_slice(&out.stdout)?;
        assert_eq!(v["regulatory_db_listed"], listed);
        assert!(
            v["findings"][0]["next"]
                .as_str()
                .is_some_and(|s| s.contains(expected))
        );
    }
    Ok(())
}

#[test]
fn failed_image_inspection_never_claims_absence() -> Result {
    for file in ["Cargo.lock", "PRIVATE_MARKER/missing"] {
        let out = pipe(
            &["--initramfs", file],
            b"cfg80211: failed to load regulatory.db",
        )?;
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        private(&out);
    }
    Ok(())
}

#[test]
fn image_alone_does_not_imply_failure() -> Result {
    let out = pipe(&["--initramfs", "README.md", "--json"], b"Startup complete")?;
    let v: Value = serde_json::from_slice(&out.stdout)?;
    assert_eq!(v["findings"], serde_json::json!([]));
    Ok(())
}
