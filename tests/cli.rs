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

#[test]
fn chain_ranks_durations_and_excludes_legend() -> Result {
    let out = cli().args(["--timing", "--json"]).output()?;
    private(&out);
    let v: Value = serde_json::from_slice(&out.stdout)?;
    let chain = &v["critical_chain"];
    assert_eq!(chain["units"], 3);
    assert_eq!(
        chain["activations"],
        serde_json::json!([
        {"row":3,"duration_ms":61500},{"row":2,"duration_ms":2000}])
    );
    Ok(())
}

#[test]
fn chain_handles_missing_and_invalid_measurements() {
    use bootwhy::timing::critical_chain;
    assert!(critical_chain(b"").is_none());
    assert!(critical_chain(b"mock.service +bad").is_none());
    assert!(critical_chain(b"example.target @10s").is_some_and(|c| c.activations.is_empty()));
}

#[test]
fn initcall_threshold_and_coverage() -> Result {
    let out = pipe(&["kernel","--json"],b"initcall PRIVATE_MARKER returned 0 after 99999 usecs\ninitcall test returned 0 after  100000 usecs\ninitcall other returned 0 after bad usecs")?;
    private(&out);
    let v: Value = serde_json::from_slice(&out.stdout)?;
    assert_eq!(v["initcall_timings"], 2);
    assert_eq!(v["findings"][0]["matches"], 1);
    assert_eq!(v["findings"][0]["confidence"], "high");
    Ok(())
}

#[test]
fn driver_and_power_events_are_scoped() -> Result {
    for (topic, msg, id) in [
        (
            Topic::Drivers,
            "driver: probe failed with error -110",
            "probe_timeout",
        ),
        (Topic::Gpu, "NVRM: Xid (PCI:mock): 43", "nvidia_xid"),
        (
            Topic::Gpu,
            "NVRM: GPU: RmInitAdapter failed!",
            "nvidia_init",
        ),
        (
            Topic::Gpu,
            "amdgpu: Fatal error during GPU init",
            "amd_init",
        ),
        (
            Topic::Gpu,
            "amdgpu: ring gfx timeout, signaled seq=1",
            "amd_timeout",
        ),
        (
            Topic::Sleep,
            "PM: Some devices failed to suspend, or early wake event detected",
            "suspend_failed",
        ),
        (
            Topic::Sleep,
            "PM: failed to resume async: error -5",
            "resume_failed",
        ),
    ] {
        let s = scan(msg.as_bytes())?;
        assert_eq!(s.findings(Some(topic), None)[0].id, id);
        assert!(s.findings(Some(Topic::Memory), None).is_empty());
    }
    let clean = scan(
        &b"PM: suspend entry\nPM: suspend exit\namdgpu: ring gfx ready\nNVRM: loading driver"[..],
    )?;
    assert!(clean.findings(None, None).is_empty());
    Ok(())
}

#[test]
fn local_history_is_opt_in_and_private() -> Result {
    use std::{fs, os::unix::fs::PermissionsExt};
    let root = std::env::temp_dir().join(format!(
        "bootwhy-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&root)?;
    let run = |args: &[&str]| cli().env("XDG_STATE_HOME", &root).args(args).output();
    let dir = root.join("bootwhy");
    assert!(run(&["--timing"])?.status.success());
    assert_eq!(run(&["--history"])?.status.code(), Some(1));
    assert!(!dir.exists());
    assert_eq!(run(&["--record"])?.status.code(), Some(2));
    for _ in 0..2 {
        assert!(run(&["--timing", "--record"])?.status.success());
    }
    let first = dir.join("timing-1.json");
    assert_eq!(fs::metadata(&first)?.permissions().mode() & 0o077, 0);
    assert!(!fs::read_to_string(&first)?.contains("PRIVATE_MARKER"));
    let history = run(&["--history", "--json"])?;
    private(&history);
    let samples: Vec<Value> = serde_json::from_slice(&history.stdout)?;
    assert_eq!(samples.len(), 2);
    assert_eq!(samples[0]["longest_chain_activation_ms"], 61500);
    assert!(String::from_utf8(run(&["--history"])?.stdout)?.contains("+0"));
    let html = run(&["--history", "--html"])?;
    private(&html);
    assert!(String::from_utf8(html.stdout)?.contains("Sample 2"));
    fs::write(&first, "PRIVATE_MARKER")?;
    let bad = run(&["--history"])?;
    private(&bad);
    assert_eq!(bad.status.code(), Some(1));
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn manual_and_completions() -> Result {
    let manual = cli().arg("--man").output()?;
    assert!(manual.status.success());
    assert!(String::from_utf8(manual.stdout)?.contains("regression"));
    for name in ["zsh", "bash", "elvish", "fish", "powershell"] {
        let output = cli().args(["--completions", name]).output()?;
        assert!(output.status.success());
        assert!(String::from_utf8(output.stdout)?.contains("bootwhy"));
    }
    Ok(())
}

#[test]
fn tree_preserves_types_without_names() -> Result {
    let out = cli().args(["--timing", "--json"]).output()?;
    private(&out);
    let v: Value = serde_json::from_slice(&out.stdout)?;
    let rows = &v["critical_chain"]["tree"];
    assert_eq!(rows[0]["kind"], "target");
    assert_eq!(rows[1]["kind"], "service");
    assert_eq!(rows[2]["duration_ms"], 61500);
    Ok(())
}

#[test]
fn interactive_mode_requires_a_terminal() -> Result {
    let out = cli().arg("--tui").output()?;
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    for args in [
        ["--hardware", "--timing"],
        ["--regression", "--record"],
        ["--tui", "--json"],
    ] {
        assert_eq!(cli().args(args).output()?.status.code(), Some(2));
    }
    Ok(())
}

#[test]
fn severity_and_storage_links() -> Result {
    let messages=b"Failed to start system suspend\npcieport demo: PCIe Bus Error: severity=Uncorrected (Fatal)\nnvme nvme0: Removing after probe failure status: -5\nFailed to mount test\nDependency failed for example";
    let out = pipe(&["--json"], messages)?;
    let v: Value = serde_json::from_slice(&out.stdout)?;
    let rows = v["findings"].as_array().ok_or("missing rows")?;
    assert_eq!(rows[0]["id"], "pcie_fatal");
    assert_eq!(rows[0]["severity"], "critical");
    for id in ["nvme_init", "mount_failed", "dependency_failed"] {
        assert!(
            rows.iter()
                .any(|f| f["id"] == id && f["correlations"][0].is_string())
        );
    }
    let clean=scan(&b"pcieport mock: PCIe Bus Error: severity=Corrected\nnvme mock: 4/0/0 default/read/poll queues"[..])?;
    assert!(clean.findings(None, None).is_empty());
    Ok(())
}

#[test]
fn correlation_requires_order_and_proximity() -> Result {
    let earlier = "nvme nvme0: I/O 12 QID 1 timeout, resetting controller\n";
    let later = "I/O error, dev mock\n";
    let old = scan(earlier.as_bytes())?;
    for (text, expected) in [
        (format!("{earlier}{}{later}", "x\n".repeat(19)), 1),
        (format!("{earlier}{}{later}", "x\n".repeat(20)), 0),
        (format!("{later}{earlier}"), 0),
        (later.to_owned(), 0),
    ] {
        let findings = scan(text.as_bytes())?.findings(Some(Topic::Storage), Some(&old));
        let io = findings
            .iter()
            .find(|f| f.id == "io_error")
            .ok_or("missing io")?;
        assert_eq!(io.correlations.len(), expected);
    }
    Ok(())
}

#[test]
fn crash_and_link_diagnostics() -> Result {
    let messages=b"pcieport mock: link training failed\nnvme mock: Device not ready; aborting reset\nOops: 0000\nwatchdog: BUG: soft lockup - CPU stuck\nKernel panic - not syncing: fatal exception";
    let s = scan(&messages[..])?;
    let crash = s.findings(Some(Topic::Crash), None);
    assert_eq!(crash.len(), 3);
    assert_eq!(crash[0].id, "kernel_panic");
    assert_eq!(crash[0].correlations.len(), 2);
    assert_eq!(s.findings(Some(Topic::Nvme), None)[0].correlations.len(), 1);
    assert_eq!(s.findings(Some(Topic::Pcie), None).len(), 1);
    Ok(())
}

#[test]
fn offline_html_is_private() -> Result {
    let out = pipe(
        &["--html", "crash"],
        b"Oops: PRIVATE_MARKER\nKernel panic - not syncing: <script>PRIVATE_MARKER</script>",
    )?;
    private(&out);
    let html = String::from_utf8(out.stdout)?;
    assert!(html.contains("Possible link") && html.contains("class=critical"));
    assert!(!html.contains("<script"));
    assert!(html.contains("default-src 'none'"));
    assert!(html.trim_end().ends_with("</html>"));
    let timing = cli().args(["--timing", "--html"]).output()?;
    private(&timing);
    assert!(String::from_utf8(timing.stdout)?.contains("62350 ms"));
    assert_eq!(
        cli().args(["--html", "--json"]).output()?.status.code(),
        Some(2)
    );
    Ok(())
}

#[test]
fn plain_systemd_blame_preserves_row_numbers() -> Result {
    let out = cli()
        .env("TEST_PLAIN_BLAME", "1")
        .args(["--timing", "--json"])
        .output()?;
    assert!(out.status.success());
    private(&out);
    let v: Value = serde_json::from_slice(&out.stdout)?;
    assert_eq!(
        v["slow_services"],
        serde_json::json!([
        {"blame_row":2,"duration_ms":3250},{"blame_row":4,"duration_ms":1850},{"blame_row":5,"duration_ms":1025}])
    );
    Ok(())
}

#[test]
fn fixture_tours() -> Result {
    for (file, expected, links) in [
        (
            "storage",
            vec![
                "pcie_fatal",
                "mount_failed",
                "nvme_init",
                "dependency_failed",
            ],
            3,
        ),
        ("crash", vec!["kernel_panic", "kernel_oops", "lockup"], 2),
        ("recovery", vec!["firmware_load"], 0),
    ] {
        let out = cli()
            .args(["--input", &format!("tests/fixtures/{file}.txt"), "--json"])
            .output()?;
        assert!(out.status.success());
        let v: Value = serde_json::from_slice(&out.stdout)?;
        let rows = v["findings"].as_array().ok_or("missing findings")?;
        assert_eq!(
            rows.iter()
                .filter_map(|f| f["id"].as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            rows.iter()
                .filter_map(|f| f["correlations"].as_array())
                .map(Vec::len)
                .sum::<usize>(),
            links
        );
    }
    Ok(())
}

#[test]
fn simultaneous_records_preserve_all_samples() -> Result {
    use std::fs;
    let root = std::env::temp_dir().join(format!(
        "bootwhy-writers-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&root)?;
    let mut writers = Vec::new();
    for _ in 0..8 {
        writers.push(
            cli()
                .env("XDG_STATE_HOME", &root)
                .args(["--timing", "--record"])
                .stdout(Stdio::null())
                .spawn()?,
        );
    }
    for mut writer in writers {
        assert!(writer.wait()?.success());
    }
    fs::write(root.join("bootwhy/.pending-interrupted"), "{")?;
    let out = cli()
        .env("XDG_STATE_HOME", &root)
        .args(["--history", "--json"])
        .output()?;
    fs::remove_dir_all(root)?;
    assert_eq!(serde_json::from_slice::<Vec<Value>>(&out.stdout)?.len(), 8);
    Ok(())
}
