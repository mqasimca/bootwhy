//! Fixed diagnostic labels, matching rules and evidence relationships.
use super::Topic;
use serde::Serialize;

pub(super) struct Rule {
    pub id: &'static str,
    pub topics: &'static [Topic],
    pub summary: &'static str,
    pub next: &'static str,
    pub matches: fn(&str) -> bool,
}

pub(super) fn init_time(line: &str) -> Option<u64> {
    let (call, elapsed) = line.split_once(" after ")?;
    if !call.starts_with("initcall ") || !call.contains(" returned ") {
        return None;
    }
    elapsed.strip_suffix(" usecs")?.trim().parse().ok()
}

use Topic::*;
pub(super) const RULES: &[Rule] = &[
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
    Rule {
        id: "slow_initcall",
        topics: &[Kernel, Drivers],
        summary: "Kernel initialization call took at least 100 ms",
        next: "Review initcall timings in the kernel journal. Check the function and driver before attributing a delay.",
        matches: |s| init_time(s).is_some_and(|us| us >= 100_000),
    },
    Rule {
        id: "probe_timeout",
        topics: &[Drivers],
        summary: "Driver probe timed out",
        next: "Check device power, firmware requests and subsequent probe attempts in the kernel journal.",
        matches: |s| {
            s.contains("deferred probe timeout")
                || (s.contains("probe") && s.contains("failed with error -110"))
        },
    },
    Rule {
        id: "nvidia_xid",
        topics: &[Gpu, Drivers],
        summary: "NVIDIA driver reported an Xid event",
        next: "Check the Xid number and nearby PCIe or driver messages in the kernel journal.",
        matches: |s| s.contains("nvrm: xid ") || s.contains("nvrm: xid:"),
    },
    Rule {
        id: "nvidia_init",
        topics: &[Gpu, Drivers],
        summary: "NVIDIA adapter initialization failed",
        next: "Check matching kernel and NVIDIA module versions and earlier firmware errors.",
        matches: |s| {
            s.contains("nvrm:")
                && (s.contains("rminitadapter failed") || s.contains("rm_init_adapter failed"))
        },
    },
    Rule {
        id: "amd_init",
        topics: &[Gpu, Drivers],
        summary: "AMD GPU initialization failed",
        next: "Check amdgpu firmware load results and PCIe errors before the failure.",
        matches: |s| {
            s.contains("amdgpu")
                && (s.contains("fatal error during gpu init")
                    || s.contains("amdgpu_device_ip_init failed"))
        },
    },
    Rule {
        id: "amd_timeout",
        topics: &[Gpu, Drivers],
        summary: "AMD GPU ring timed out",
        next: "Check for GPU recovery or a reset after the timeout.",
        matches: |s| s.contains("amdgpu") && s.contains("ring ") && s.contains(" timeout"),
    },
    Rule {
        id: "suspend_failed",
        topics: &[Sleep],
        summary: "Suspend failed or was interrupted",
        next: "Check for a device suspend failure or early wake event before the interrupted attempt.",
        matches: |s| {
            s.contains("some devices failed to suspend")
                || s.contains("failed to suspend async")
                || s.starts_with("failed to start system suspend")
                || s.contains("pm: suspend failed")
        },
    },
    Rule {
        id: "resume_failed",
        topics: &[Sleep],
        summary: "Device resume failed",
        next: "Check device power management messages around the resume attempt.",
        matches: |s| {
            s.contains("failed to resume async")
                || s.contains("pm: failed to resume")
                || s.contains("pm: resume failed")
        },
    },
    Rule {
        id: "pcie_fatal",
        topics: &[Pcie, Drivers],
        summary: "PCIe reported a fatal uncorrected error",
        next: "Check the first AER entry and whether link recovery succeeded. Identify the affected device locally.",
        matches: |s| {
            s.contains("pcie bus error: severity=uncorrected (fatal)")
                || s.contains("aer: uncorrected (fatal) error received")
        },
    },
    Rule {
        id: "pcie_link",
        topics: &[Pcie, Drivers],
        summary: "PCIe link training or device readiness timed out",
        next: "Check the port and downstream device in the kernel journal for a later successful link.",
        matches: |s| {
            (s.contains("pcie") || s.starts_with("pci "))
                && (s.contains("link training failed")
                    || s.contains("link never came up")
                    || s.contains("data link layer link active not set")
                    || (s.contains("not ready") && s.contains("giving up")))
        },
    },
    Rule {
        id: "nvme_init",
        topics: &[Nvme, Storage, Drivers],
        summary: "NVMe controller initialization failed",
        next: "Check whether the controller recovered and whether its namespaces appeared before filesystem mounts.",
        matches: |s| {
            s.starts_with("nvme ")
                && (s.contains("device not ready; aborting")
                    || s.contains("removing after probe failure")
                    || s.contains("identify controller failed"))
        },
    },
    Rule {
        id: "nvme_timeout",
        topics: &[Nvme, Storage, Drivers],
        summary: "NVMe command timed out",
        next: "Check for controller resets, subsequent I/O errors and whether the drive returned to service.",
        matches: |s| {
            s.starts_with("nvme ")
                && (s.contains("timeout, resetting controller")
                    || s.contains("timeout, aborting")
                    || s.contains("timeout, reset controller"))
        },
    },
    Rule {
        id: "kernel_panic",
        topics: &[Crash, Kernel],
        summary: "Kernel panic recorded",
        next: "Preserve any available crash log. Check the first fault before the panic and compare with a known working kernel.",
        matches: |s| s.starts_with("kernel panic - not syncing:") || s.starts_with("kernel panic:"),
    },
    Rule {
        id: "kernel_oops",
        topics: &[Crash, Kernel],
        summary: "Kernel fault or oops recorded",
        next: "Inspect the first fault and its call trace locally. Check the kernel version and loaded modules.",
        matches: |s| {
            s.starts_with("oops:")
                || s.starts_with("bug: unable to handle")
                || s.starts_with("general protection fault:")
                || s.starts_with("kernel bug at ")
        },
    },
    Rule {
        id: "lockup",
        topics: &[Crash, Kernel],
        summary: "Kernel watchdog detected a CPU lockup",
        next: "Inspect the watchdog trace for the blocked task and compare repeated incidents across boots.",
        matches: |s| {
            s.contains("watchdog: bug: soft lockup")
                || s.contains("watchdog: watchdog detected hard lockup")
                || s.contains("watchdog: hard lockup")
        },
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Critical,
    High,
    Warning,
    Notice,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::High => "high",
            Self::Warning => "warning",
            Self::Notice => "notice",
        }
    }
}

pub(super) fn severity(id: &str) -> Severity {
    match id {
        "kernel_panic" | "pcie_fatal" | "io_error" => Severity::Critical,
        "kernel_oops" | "lockup" | "oom_kill" | "nvme_init" | "nvme_timeout" | "pcie_link"
        | "mount_failed" | "unit_failed" | "nvidia_init" | "amd_init" => Severity::High,
        "slow_initcall" | "firmware_load" => Severity::Notice,
        _ => Severity::Warning,
    }
}

// A short line window is evidence of ordering only. No device identifiers are retained.
pub(super) const LINKS: &[(&str, &str, &str)] = &[
    (
        "pcie_fatal",
        "nvme_init",
        "A fatal PCIe error preceded NVMe initialization failure. Check whether the controller uses the affected port.",
    ),
    (
        "pcie_link",
        "nvme_init",
        "A PCIe link problem preceded NVMe initialization failure. Check the controller's upstream port.",
    ),
    (
        "nvme_timeout",
        "io_error",
        "An NVMe timeout preceded a block error. Check whether both messages concern the same drive.",
    ),
    (
        "nvme_init",
        "mount_failed",
        "NVMe initialization failed before a mount failure. Check whether that mount needs the missing drive.",
    ),
    (
        "mount_failed",
        "dependency_failed",
        "A mount failure preceded the dependency failure. Check whether the unit requires that mount.",
    ),
    (
        "kernel_oops",
        "kernel_panic",
        "A kernel fault preceded the panic. Start with the earlier fault trace.",
    ),
    (
        "lockup",
        "kernel_panic",
        "A watchdog lockup preceded the panic. Inspect the blocked task first.",
    ),
];
